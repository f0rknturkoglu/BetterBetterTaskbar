use crate::config::profiles;
use crate::config::{
    AppFilterMode, AppSettings, AppTheme, AutoHideMode, DockContentAlignment, DockEdge, DockLayout,
    DockPosition, DockSize, FlyoutPosition, HotkeyChoice, Localization, SettingsStore,
    StartButtonAction, SurfaceBackground, TemperatureUnit, TopBarClockPosition, TopBarStartAction,
    TopBarWheelAction,
};
use crate::layout::RectF;
use crate::platform::backdrop::{apply_window_backdrop, BackdropKind, CornerKind};
use crate::platform::monitors::MonitorInfoData;
use crate::platform::shell::open_folder;
use crate::render::engine::{RenderContext, TextWeight, WindowTarget};
use crate::render::primitives::GlyphKind;
use crate::theme::{ThemeManager, ThemeTokens};
use crate::ui::window_base::{
    create_popup_window, force_foreground, hide_window, register_class, show_window_topmost,
};
use std::sync::mpsc::Sender;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ValidateRect, PAINTSTRUCT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetWindowLongPtrW, SendMessageW, SetWindowLongPtrW, CREATESTRUCTW,
    GWLP_USERDATA, HTCAPTION, WM_CHAR, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEWHEEL,
    WM_NCCREATE, WM_NCLBUTTONDOWN, WM_PAINT,
};

const SETTINGS_CLASS: &str = "BBTaskbar_Settings";

mod paint;
mod rows;
use paint::{paint_settings, slider_track, HEADER_H, SCROLL_TIMER_ID, WM_MOUSELEAVE_MSG};
use rows::build_rows_for_state;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Appearance,
    Themes,
    Layout,
    TopBar,
    Widgets,
    DynamicIsland,
    MediaFlyout,
    VolumeMixer,
    LockKeys,
    NextUp,
    TaskbarMedia,
    AppFiltering,
    Profiles,
    Hotkeys,
    About,
}

pub(super) const SECTIONS: &[(SettingsSection, &str)] = &[
    (SettingsSection::General, "NavGeneral"),
    (SettingsSection::Appearance, "NavAppearance"),
    (SettingsSection::Themes, "NavThemes"),
    (SettingsSection::Layout, "NavLayout"),
    (SettingsSection::TopBar, "NavTopBar"),
    (SettingsSection::Widgets, "NavWidgets"),
    (SettingsSection::DynamicIsland, "NavDynamicIsland"),
    (SettingsSection::MediaFlyout, "NavMediaFlyout"),
    (SettingsSection::VolumeMixer, "NavVolumeMixer"),
    (SettingsSection::LockKeys, "NavLockKeys"),
    (SettingsSection::NextUp, "NavNextUp"),
    (SettingsSection::TaskbarMedia, "NavTaskbarMedia"),
    (SettingsSection::AppFiltering, "NavAppFiltering"),
    (SettingsSection::Profiles, "NavProfiles"),
    (SettingsSection::Hotkeys, "NavHotkeys"),
    (SettingsSection::About, "NavAbout"),
];

pub enum SettingsUiAction {
    SettingsUpdated(Box<AppSettings>),
    TestMediaFlyout,
    TestVolumeFlyout,
    RepairNativeTaskbar,
    RestoreAndQuit,
    CheckForUpdates,
    InstallUpdate,
}

#[derive(Clone)]
pub(super) enum RowControl {
    Toggle {
        val: bool,
        id: String,
    },
    Cycle {
        val: String,
        id: String,
    },
    Slider {
        frac: f32,
        val_label: String,
        id: String,
    },
    Action {
        label: String,
        id: String,
    },
    /// Single-line text field (click to edit, Enter to save, Esc to cancel).
    Text {
        val: String,
        placeholder: String,
        id: String,
    },
}

#[derive(Clone)]
pub(super) struct SettingRow {
    pub(super) title: String,
    pub(super) subtitle: String,
    pub(super) control: RowControl,
    /// The control itself (toggle, button, field…) where it was drawn last.
    pub(super) hit_rect: RectF,
    /// Whole row where it was drawn last (empty when scrolled out of view).
    pub(super) row_rect: RectF,
    /// Row top / bottom in unscrolled content coordinates (for scroll-into-view).
    pub(super) content_y: f32,
    pub(super) content_bottom: f32,
    pub(super) section: SettingsSection,
    /// Card heading the row is grouped under ("" = no heading).
    pub(super) group: String,
    pub(super) group_rank: u8,
}

pub(super) fn control_id(c: &RowControl) -> &str {
    match c {
        RowControl::Toggle { id, .. }
        | RowControl::Cycle { id, .. }
        | RowControl::Slider { id, .. }
        | RowControl::Action { id, .. }
        | RowControl::Text { id, .. } => id,
    }
}

/// Card heading (and its order inside the page) for a row id. UI grouping only.
impl SettingRow {
    pub(super) fn text(
        title: impl Into<String>,
        sub: impl Into<String>,
        val: impl Into<String>,
        placeholder: impl Into<String>,
        id: impl Into<String>,
    ) -> Self {
        Self {
            title: title.into(),
            subtitle: sub.into(),
            control: RowControl::Text {
                val: val.into(),
                placeholder: placeholder.into(),
                id: id.into(),
            },
            hit_rect: RectF::default(),
            row_rect: RectF::default(),
            content_y: 0.0,
            content_bottom: 0.0,
            section: SettingsSection::General,
            group: String::new(),
            group_rank: 0,
        }
    }
    pub(super) fn toggle(
        title: impl Into<String>,
        sub: impl Into<String>,
        val: bool,
        id: impl Into<String>,
    ) -> Self {
        Self {
            title: title.into(),
            subtitle: sub.into(),
            control: RowControl::Toggle { val, id: id.into() },
            hit_rect: RectF::default(),
            row_rect: RectF::default(),
            content_y: 0.0,
            content_bottom: 0.0,
            section: SettingsSection::General,
            group: String::new(),
            group_rank: 0,
        }
    }
    pub(super) fn cycle(
        title: impl Into<String>,
        sub: impl Into<String>,
        val: impl Into<String>,
        id: impl Into<String>,
    ) -> Self {
        Self {
            title: title.into(),
            subtitle: sub.into(),
            control: RowControl::Cycle {
                val: val.into(),
                id: id.into(),
            },
            hit_rect: RectF::default(),
            row_rect: RectF::default(),
            content_y: 0.0,
            content_bottom: 0.0,
            section: SettingsSection::General,
            group: String::new(),
            group_rank: 0,
        }
    }
    pub(super) fn slider(
        title: impl Into<String>,
        sub: impl Into<String>,
        frac: f32,
        val_label: impl Into<String>,
        id: impl Into<String>,
    ) -> Self {
        Self {
            title: title.into(),
            subtitle: sub.into(),
            control: RowControl::Slider {
                frac,
                val_label: val_label.into(),
                id: id.into(),
            },
            hit_rect: RectF::default(),
            row_rect: RectF::default(),
            content_y: 0.0,
            content_bottom: 0.0,
            section: SettingsSection::General,
            group: String::new(),
            group_rank: 0,
        }
    }
    pub(super) fn action(
        title: impl Into<String>,
        sub: impl Into<String>,
        label: impl Into<String>,
        id: impl Into<String>,
    ) -> Self {
        Self {
            title: title.into(),
            subtitle: sub.into(),
            control: RowControl::Action {
                label: label.into(),
                id: id.into(),
            },
            hit_rect: RectF::default(),
            row_rect: RectF::default(),
            content_y: 0.0,
            content_bottom: 0.0,
            section: SettingsSection::General,
            group: String::new(),
            group_rank: 0,
        }
    }
}

/// Value behind one entry of a dropdown list.
#[derive(Clone)]
pub(super) enum DropValue {
    /// Full settings snapshot for a cycle row (found by stepping the row's own cycle).
    Settings(Box<AppSettings>),
    /// Interface font family ("" = theme default).
    Font(String),
}

#[derive(Clone)]
pub(super) struct DropItem {
    label: String,
    /// Draw the label in this font (font picker preview).
    font: Option<String>,
    value: DropValue,
}

/// Open dropdown list of a settings row.
pub(super) struct Dropdown {
    id: String,
    items: Vec<DropItem>,
    anchor: RectF,
    current: usize,
    hover: Option<usize>,
    scroll: usize,
    /// Where the list was drawn last (for hit-testing).
    rect: RectF,
}

pub(super) const DROP_ROW_H: f32 = 32.0;
pub(super) const DROP_PAD: f32 = 5.0;
pub(super) const DROP_MAX_ROWS: usize = 11;

/// What the pointer is over (hover / pressed tracking).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hit {
    None,
    Close,
    SearchBox,
    SearchClear,
    Nav(usize),
    /// Row background (index into `row_rects`).
    Row(usize),
    /// The row's control itself.
    Control(usize),
    ScrollThumb,
    ScrollTrack,
}

/// Keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Focus {
    Search,
    Nav,
    Row(usize),
}

pub(super) struct SettingsState {
    hwnd: HWND,
    section: SettingsSection,
    search: String,
    /// Drawn scroll offset; eases toward `scroll_target` while the scroll timer runs.
    scroll_y: f32,
    scroll_target: f32,
    max_scroll: f32,
    /// Content viewport (below the header) from the last paint.
    view_rect: RectF,
    scroll_timer: bool,
    scroll_tick: std::time::Instant,
    scroll_track: RectF,
    scroll_thumb: RectF,
    /// Grab offset inside the scrollbar thumb while it is dragged.
    thumb_drag: Option<f32>,
    hover: Hit,
    pressed: Hit,
    tracking_mouse: bool,
    focus: Focus,
    /// Draw the focus ring (keyboard navigation in progress).
    focus_visible: bool,
    /// The WM_CHAR following a key we already handled (Space) is ignored.
    swallow_char: bool,
    /// Slider being dragged: (row id, track rect).
    slider_drag: Option<(String, RectF)>,
    search_rect: RectF,
    /// Text field editing: caret (char index), selection anchor, horizontal scroll and
    /// the inner text rect of the field being edited.
    caret: usize,
    sel_anchor: Option<usize>,
    text_scroll: f32,
    edit_inner: RectF,
    text_drag: bool,
    last_click: (i32, f32, f32),
    settings: AppSettings,
    tokens: ThemeTokens,
    loc: Localization,
    target: Option<WindowTarget>,
    ctx: RenderContext,
    tx: Sender<SettingsUiAction>,
    visible: bool,
    nav_rects: Vec<(SettingsSection, RectF)>,
    row_rects: Vec<SettingRow>,
    close_rect: RectF,
    /// Text field being edited: (setting id, buffer).
    editing: Option<(String, String)>,
    /// Result of the last weather lookup ("✓ Found Ankara · 5°C").
    weather_status: String,
    /// Status feedback for update checks and custom script AI prompt copy.
    update_status: String,
    /// The newer release found by the last check, if any; turns the update row into "Update now".
    update_available: Option<String>,
    update_installing: bool,
    script_status: String,
    search_clear_rect: RectF,
    dropdown: Option<Dropdown>,
    /// Set while stepping a cycle row to discover its values (no save, no send).
    dry_run: bool,
    font_cache: Option<Vec<String>>,
}

pub fn clamp_settings_rect_to_work_area(wa: RectF, desired_w: f32, desired_h: f32) -> RectF {
    let max_w = (wa.width - 16.0).max(320.0);
    let max_h = (wa.height - 16.0).max(240.0);
    let w = desired_w.min(max_w);
    let h = desired_h.min(max_h);
    let cx = wa.x + (wa.width - w) * 0.5;
    let cy = wa.y + (wa.height - h) * 0.5;
    let x = cx.clamp(wa.x + 8.0, (wa.right() - w - 8.0).max(wa.x + 8.0));
    let y = cy.clamp(wa.y + 8.0, (wa.bottom() - h - 8.0).max(wa.y + 8.0));
    RectF::new(x, y, w, h)
}

pub struct SettingsWindow {
    pub hwnd: HWND,
    state: Box<SettingsState>,
}

impl SettingsWindow {
    pub fn new(
        settings: &AppSettings,
        tokens: &ThemeTokens,
        tx: Sender<SettingsUiAction>,
    ) -> Option<Self> {
        register_class(SETTINGS_CLASS, Some(wnd_proc));
        let ctx = RenderContext::new().ok()?;
        let loc = Localization::new(&settings.language);
        let mut state = Box::new(SettingsState {
            hwnd: HWND::default(),
            section: SettingsSection::General,
            search: String::new(),
            scroll_y: 0.0,
            scroll_target: 0.0,
            max_scroll: 0.0,
            view_rect: RectF::default(),
            scroll_timer: false,
            scroll_tick: std::time::Instant::now(),
            scroll_track: RectF::default(),
            scroll_thumb: RectF::default(),
            thumb_drag: None,
            hover: Hit::None,
            pressed: Hit::None,
            tracking_mouse: false,
            focus: Focus::Search,
            focus_visible: false,
            swallow_char: false,
            slider_drag: None,
            search_rect: RectF::default(),
            caret: 0,
            sel_anchor: None,
            text_scroll: 0.0,
            edit_inner: RectF::default(),
            text_drag: false,
            last_click: (0, 0.0, 0.0),
            settings: settings.clone(),
            tokens: tokens.clone(),
            loc,
            target: None,
            ctx,
            tx,
            visible: false,
            nav_rects: Vec::new(),
            editing: None,
            weather_status: String::new(),
            update_status: String::new(),
            update_available: None,
            update_installing: false,
            script_status: String::new(),
            search_clear_rect: RectF::default(),
            dropdown: None,
            dry_run: false,
            font_cache: None,
            row_rects: Vec::new(),
            close_rect: RectF::default(),
        });
        let ptr = (&mut *state as *mut SettingsState) as isize;
        let hwnd = create_popup_window(
            SETTINGS_CLASS,
            "BBTaskbar Settings",
            RectF::new(-4000.0, -4000.0, 920.0, 640.0),
            false,
            false,
            ptr,
        )?;
        state.hwnd = hwnd;
        state.target = state.ctx.create_hwnd_target(hwnd, 920, 640);
        Some(Self { hwnd, state })
    }

    /// Opens the window on a given section (matched by its enum name, e.g. "Widgets").
    pub fn open_section(
        &mut self,
        mon: &MonitorInfoData,
        settings: &AppSettings,
        tokens: &ThemeTokens,
        section: &str,
    ) {
        if let Some(&(sec, _)) = SECTIONS
            .iter()
            .find(|(sec, _)| format!("{sec:?}").eq_ignore_ascii_case(section))
        {
            self.state.section = sec;
            self.state.search.clear();
            self.state.scroll_y = 0.0;
            self.state.scroll_target = 0.0;
        }
        self.open(mon, settings, tokens);
    }

    pub fn open(&mut self, mon: &MonitorInfoData, settings: &AppSettings, tokens: &ThemeTokens) {
        let st = &mut self.state;
        st.focus = Focus::Search;
        st.focus_visible = false;
        st.hover = Hit::None;
        st.pressed = Hit::None;
        st.tracking_mouse = false;
        self.state.settings = settings.clone();
        self.state.tokens = tokens.clone();
        self.state.loc.set_language(&settings.language);
        self.state.visible = true;
        let sc = mon.scale_factor();
        let wa = if mon.work_area.width > 100.0 && mon.work_area.height > 100.0 {
            mon.work_area
        } else {
            mon.bounds
        };
        let rect = clamp_settings_rect_to_work_area(wa, 920.0 * sc, 640.0 * sc);
        if let Some(ref mut t) = self.state.target {
            t.resize(
                (rect.width / sc).round().max(320.0) as u32,
                (rect.height / sc).round().max(240.0) as u32,
            );
        }
        apply_window_backdrop(
            self.hwnd,
            BackdropKind::Mica,
            tokens.is_dark,
            CornerKind::Round,
        );
        show_window_topmost(self.hwnd, rect, true);
        force_foreground(self.hwnd);
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn set_weather_status(&mut self, status: &str) {
        self.state.weather_status = status.to_string();
        if self.state.visible {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn set_update_available(&mut self, version: Option<&str>) {
        self.state.update_available = version.map(str::to_string);
        if self.state.visible {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn set_update_status(&mut self, status: &str) {
        // Any final word from the app (failure, restart) ends the install in progress.
        self.state.update_installing = false;
        self.state.update_status = status.to_string();
        if self.state.visible {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    /// Called from the app's refresh loop (at least once a second): only repaint when
    /// something actually changed, and never revert a slider that is being dragged
    /// (its live value is local until the button is released).
    pub fn sync_external(&mut self, settings: &AppSettings, tokens: &ThemeTokens) {
        let st = &mut self.state;
        let dragging = st.slider_drag.is_some();
        let settings_changed = !dragging && st.settings != *settings;
        let tokens_changed = format!("{:?}", st.tokens) != format!("{tokens:?}");
        if !settings_changed && !tokens_changed {
            return;
        }
        if settings_changed {
            st.settings = settings.clone();
            st.loc.set_language(&settings.language);
        }
        st.tokens = tokens.clone();
        if self.state.visible {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }
}

fn format_world_clocks(list: &[(String, i32)]) -> String {
    list.iter()
        .map(|(c, o)| format!("{c} {}{o}", if *o >= 0 { "+" } else { "" }))
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_world_clocks(text: &str) -> Vec<(String, i32)> {
    text.split(',')
        .filter_map(|part| {
            let part = part.trim();
            let (name, off) = part.rsplit_once(' ')?;
            let off: i32 = off.trim().trim_start_matches('+').parse().ok()?;
            let name = name.trim();
            (!name.is_empty() && (-12..=14).contains(&off)).then(|| (name.to_string(), off))
        })
        .collect()
}

/// Applies a committed text field to the settings, then saves and broadcasts.
fn apply_text(st: &mut SettingsState, id: &str, text: &str) {
    let s = &mut st.settings;
    let t = text.trim();
    match id {
        "txt_weather_city" => {
            s.weather_city = t.to_string();
            st.weather_status = "Searching…".into();
        }
        "txt_world_clocks" => {
            let parsed = parse_world_clocks(t);
            if !parsed.is_empty() || t.is_empty() {
                s.world_clock_cities = parsed;
            }
        }
        "txt_sun_coords" => {
            let nums: Vec<f64> = t
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter_map(|v| v.trim().parse().ok())
                .collect();
            if let [lat, lon] = nums[..] {
                if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
                    s.sunrise_lat = lat;
                    s.sunrise_lon = lon;
                }
            }
        }
        "txt_crypto" => {
            s.crypto_pairs = t
                .split(|c: char| c == ',' || c.is_whitespace())
                .map(|p| p.trim().to_ascii_uppercase())
                .filter(|p| !p.is_empty())
                .collect();
        }
        "txt_currency" => {
            let parts: Vec<&str> = t.split_whitespace().collect();
            match parts[..] {
                [amount, from, to] => {
                    if let Ok(a) = amount.replace(',', ".").parse::<f64>() {
                        s.currency_amount = a;
                    }
                    s.currency_from = from.to_ascii_uppercase();
                    s.currency_to = to.to_ascii_uppercase();
                }
                [from, to] => {
                    s.currency_from = from.to_ascii_uppercase();
                    s.currency_to = to.to_ascii_uppercase();
                }
                _ => {}
            }
        }
        "txt_github" => s.github_username = t.trim_start_matches('@').to_string(),
        "txt_ical" => {
            s.ical_urls = t
                .split(|c: char| c == ',' || c.is_whitespace())
                .map(|u| u.trim().to_string())
                .filter(|u| u.starts_with("http") || u.starts_with("webcal"))
                .collect();
        }
        "txt_custom_script_label" => {
            s.custom_script_label = if t.is_empty() {
                "Script".into()
            } else {
                t.to_string()
            };
        }
        "txt_custom_script_cmd" => {
            s.custom_script_command = t.to_string();
            st.script_status = if t.is_empty() {
                String::new()
            } else {
                "Saved command — runs automatically".into()
            };
        }
        "txt_app_surface_rules" => {
            s.app_surface_rules = crate::config::parse_app_surface_rules(t);
        }
        _ => return,
    }
    s.validate();
    let _ = SettingsStore::save(s);
    let _ = st
        .tx
        .send(SettingsUiAction::SettingsUpdated(Box::new(s.clone())));
}

pub(super) fn section_glyph(sec: SettingsSection) -> GlyphKind {
    match sec {
        SettingsSection::General => GlyphKind::Settings,
        SettingsSection::Appearance => GlyphKind::Picture,
        SettingsSection::Themes => GlyphKind::Palette,
        SettingsSection::Layout => GlyphKind::TaskView,
        SettingsSection::TopBar => GlyphKind::ShowDesktop,
        SettingsSection::Widgets => GlyphKind::Chart,
        SettingsSection::DynamicIsland => GlyphKind::Focus,
        SettingsSection::MediaFlyout => GlyphKind::Music,
        SettingsSection::VolumeMixer => GlyphKind::Speaker,
        SettingsSection::LockKeys => GlyphKind::LockClosed,
        SettingsSection::NextUp => GlyphKind::Next,
        SettingsSection::TaskbarMedia => GlyphKind::Play,
        SettingsSection::AppFiltering => GlyphKind::Check,
        SettingsSection::Profiles => GlyphKind::Document,
        SettingsSection::Hotkeys => GlyphKind::Keyboard,
        SettingsSection::About => GlyphKind::Note,
    }
}

/// Interface fonts offered in settings (empty = theme default).
const UI_FONTS: &[(&str, &str)] = &[
    ("", "Theme default"),
    ("Segoe UI Variable Text", "Segoe UI Variable"),
    ("Segoe UI", "Segoe UI (classic)"),
    ("Segoe UI Variable Display", "Segoe UI Display"),
    ("Bahnschrift", "Bahnschrift"),
    ("Calibri", "Calibri"),
];

pub(super) fn font_label(f: &str) -> String {
    UI_FONTS
        .iter()
        .find(|(v, _)| v.eq_ignore_ascii_case(f))
        .map(|(_, l)| l.to_string())
        .unwrap_or_else(|| f.to_string())
}

fn apply_row_click(st: &mut SettingsState, id: &str, click_frac: Option<f32>) {
    let s = &mut st.settings;
    match id {
        "ui_font" => {
            let i = UI_FONTS
                .iter()
                .position(|(v, _)| v.eq_ignore_ascii_case(&s.ui_font))
                .unwrap_or(0);
            s.ui_font = UI_FONTS[(i + 1) % UI_FONTS.len()].0.to_string();
        }
        "icon_highlight" => s.icon_highlight = !s.icon_highlight,
        "replace_native" => s.replace_native_taskbar = !s.replace_native_taskbar,
        "self_heal" => s.self_healing_auto_restart = !s.self_healing_auto_restart,
        "sched_task" => s.scheduled_task_autostart = !s.scheduled_task_autostart,
        "repair_tb" => {
            let _ = st.tx.send(SettingsUiAction::RepairNativeTaskbar);
            return;
        }
        "startup" => s.start_with_windows = !s.start_with_windows,
        "language" => {
            s.language = match s.language.as_str() {
                "system" => "en-US",
                "en-US" => "tr-TR",
                "tr-TR" => "de-DE",
                _ => "system",
            }
            .to_string();
            st.loc.set_language(&s.language);
        }
        "focus_mode" => s.focus_mode_enabled = !s.focus_mode_enabled,
        "win_reveal" => s.reveal_dock_on_win_key = !s.reveal_dock_on_win_key,
        "previews" => s.previews_enabled = !s.previews_enabled,
        "keep_rec" => s.keep_in_recordings = !s.keep_in_recordings,
        "group_wins" => s.group_app_windows = !s.group_app_windows,
        "dbl_empty" => {
            s.empty_space_double_click = match s.empty_space_double_click {
                crate::config::EmptySpaceDoubleClickAction::Off => {
                    crate::config::EmptySpaceDoubleClickAction::ShowDesktop
                }
                crate::config::EmptySpaceDoubleClickAction::ShowDesktop => {
                    crate::config::EmptySpaceDoubleClickAction::LockPc
                }
                crate::config::EmptySpaceDoubleClickAction::LockPc => {
                    crate::config::EmptySpaceDoubleClickAction::ToggleLauncher
                }
                crate::config::EmptySpaceDoubleClickAction::ToggleLauncher => {
                    crate::config::EmptySpaceDoubleClickAction::Sleep
                }
                crate::config::EmptySpaceDoubleClickAction::Sleep => {
                    crate::config::EmptySpaceDoubleClickAction::Off
                }
            };
        }
        "mid_new" => s.middle_click_new_instance = !s.middle_click_new_instance,
        "wheel_win" => s.wheel_switch_app_windows = !s.wheel_switch_app_windows,
        "auto_meeting" => {
            s.automations.pause_media_on_meeting = !s.automations.pause_media_on_meeting
        }
        "auto_pomo" => s.automations.focus_mode_on_pomodoro = !s.automations.focus_mode_on_pomodoro,
        "auto_battery" => {
            s.automations.save_battery_on_energy_saver = !s.automations.save_battery_on_energy_saver
        }
        "app_theme" => {
            s.theme = match s.theme {
                AppTheme::System => AppTheme::Dark,
                AppTheme::Dark => AppTheme::Light,
                AppTheme::Light => AppTheme::System,
            };
        }
        "dock_bg" => {
            s.dock_surface.background = match s.dock_surface.background {
                SurfaceBackground::Glass => SurfaceBackground::Solid,
                SurfaceBackground::Solid => SurfaceBackground::None,
                SurfaceBackground::None => SurfaceBackground::LiquidGlass,
                SurfaceBackground::LiquidGlass => SurfaceBackground::Glass,
            };
        }
        "dock_opacity" => {
            if let Some(f) = click_frac {
                s.dock_surface.opacity = f as f64;
            }
        }
        "lg_refraction" => {
            if let Some(f) = click_frac {
                s.liquid_glass_refraction = f.clamp(0.0, 1.0);
            }
        }
        "lg_dispersion" => {
            if let Some(f) = click_frac {
                s.liquid_glass_dispersion = f.clamp(0.0, 1.0);
            }
        }
        "lg_frost" => {
            if let Some(f) = click_frac {
                s.liquid_glass_frost = f.clamp(0.0, 1.0);
            }
        }
        "clear_hint_op" => {
            if let Some(f) = click_frac {
                s.clear_window_hint_opacity = (f as f64) * 0.60;
            }
        }
        "menu_bg" => {
            s.menu_surface.background = match s.menu_surface.background {
                SurfaceBackground::Glass => SurfaceBackground::Solid,
                SurfaceBackground::Solid => SurfaceBackground::None,
                SurfaceBackground::None | SurfaceBackground::LiquidGlass => {
                    SurfaceBackground::Glass
                }
            };
        }
        "magnify" => s.magnification_enabled = !s.magnification_enabled,
        "mag_speed" => {
            s.magnification_speed = match s.magnification_speed {
                crate::config::MagnificationSpeed::Slow => {
                    crate::config::MagnificationSpeed::Normal
                }
                crate::config::MagnificationSpeed::Normal => {
                    crate::config::MagnificationSpeed::Fast
                }
                crate::config::MagnificationSpeed::Fast => crate::config::MagnificationSpeed::Slow,
            };
        }
        "ind_style" => {
            s.open_indicator_style = match s.open_indicator_style {
                crate::config::OpenIndicatorStyle::Dot => {
                    crate::config::OpenIndicatorStyle::LargeDot
                }
                crate::config::OpenIndicatorStyle::LargeDot => {
                    crate::config::OpenIndicatorStyle::Line
                }
                crate::config::OpenIndicatorStyle::Line => crate::config::OpenIndicatorStyle::Dot,
            };
        }
        "clock_style" => {
            s.clock_style = match s.clock_style {
                crate::config::ClockStyle::Standard => crate::config::ClockStyle::Flip,
                crate::config::ClockStyle::Flip => crate::config::ClockStyle::AnalogMinimal,
                crate::config::ClockStyle::AnalogMinimal => crate::config::ClockStyle::Standard,
            };
        }
        "dyn_surface" => s.dynamic_surface_enabled = !s.dynamic_surface_enabled,
        "spotlight" => s.hover_spotlight_enabled = !s.hover_spotlight_enabled,
        "accent_source" => {
            s.accent_source = match s.accent_source {
                crate::config::AccentColorSource::ThemeDefault => {
                    crate::config::AccentColorSource::WindowsDwm
                }
                crate::config::AccentColorSource::WindowsDwm => {
                    crate::config::AccentColorSource::WallpaperDominant
                }
                crate::config::AccentColorSource::WallpaperDominant => {
                    crate::config::AccentColorSource::ThemeDefault
                }
            };
        }
        "genie_minimize" => s.genie_minimize_enabled = !s.genie_minimize_enabled,
        "state_fs_hide" => {
            let on = !(s.surface_state_matrix.fullscreen_game.enabled
                && s.surface_state_matrix.fullscreen_game.auto_hide_override == Some(true));
            s.surface_state_matrix.fullscreen_game.enabled = on;
            s.surface_state_matrix.fullscreen_game.background =
                crate::config::SurfaceBackground::None;
            s.surface_state_matrix.fullscreen_game.auto_hide_override = Some(on);
        }
        "theme_icons" => s.theme_application_icons = !s.theme_application_icons,
        "edge" => {
            s.edge = match s.edge {
                DockEdge::Bottom => DockEdge::Top,
                DockEdge::Top => DockEdge::Left,
                DockEdge::Left => DockEdge::Right,
                DockEdge::Right => DockEdge::Bottom,
            };
        }
        "layout" => {
            s.layout = match s.layout {
                DockLayout::Floating => DockLayout::Split,
                DockLayout::Split => DockLayout::FullWidth,
                DockLayout::FullWidth => DockLayout::Floating,
            };
        }
        "position" => {
            s.position = match s.position {
                DockPosition::Left => DockPosition::Center,
                DockPosition::Center => DockPosition::Right,
                DockPosition::Right => DockPosition::Left,
            };
            s.content_alignment = match s.position {
                DockPosition::Left => DockContentAlignment::Left,
                DockPosition::Center => DockContentAlignment::Center,
                DockPosition::Right => DockContentAlignment::Right,
            };
        }
        "size" => {
            s.size = match s.size {
                DockSize::Compact => DockSize::Medium,
                DockSize::Medium => DockSize::Large,
                DockSize::Large => DockSize::Compact,
            };
        }
        "dock_scale" => {
            if let Some(f) = click_frac {
                s.dock_scale = 0.75 + f as f64 * 0.75;
            }
        }
        "autohide" => {
            s.auto_hide = match s.auto_hide {
                AutoHideMode::Disabled => AutoHideMode::Smart,
                AutoHideMode::Smart => AutoHideMode::Always,
                AutoHideMode::Always => AutoHideMode::Disabled,
            };
        }
        "all_monitors" => s.show_on_all_monitors = !s.show_on_all_monitors,
        "hc_mode" => {
            use crate::config::HotCornersMode;
            s.hot_corners_mode = match s.hot_corners_mode {
                HotCornersMode::Off => HotCornersMode::FullTaskbarOnly,
                HotCornersMode::FullTaskbarOnly => HotCornersMode::Always,
                HotCornersMode::Always => HotCornersMode::Off,
            };
        }
        "hc_tl" => s.hot_corner_top_left = s.hot_corner_top_left.next(),
        "hc_tr" => s.hot_corner_top_right = s.hot_corner_top_right.next(),
        "hc_bl" => s.hot_corner_bottom_left = s.hot_corner_bottom_left.next(),
        "hc_br" => s.hot_corner_bottom_right = s.hot_corner_bottom_right.next(),
        "cur_desktop" => s.current_desktop_only = !s.current_desktop_only,
        "top_bar_enabled" => s.top_bar.enabled = !s.top_bar.enabled,
        "top_bar_layout" => {
            s.top_bar.layout = match s.top_bar.layout {
                DockLayout::FullWidth => DockLayout::Floating,
                DockLayout::Floating | DockLayout::Split => DockLayout::FullWidth,
            };
        }
        "top_bar_height" => {
            if let Some(f) = click_frac {
                s.top_bar.height_px = (26.0 + f * 18.0).clamp(26.0, 44.0).round();
            }
        }
        "top_bar_hide_bottom_widgets" => {
            s.top_bar.hide_widgets_on_bottom_dock = !s.top_bar.hide_widgets_on_bottom_dock;
        }
        "top_bar_start_action" => {
            s.top_bar.start_action = match s.top_bar.start_action {
                TopBarStartAction::SystemMenu => TopBarStartAction::WindowsStart,
                TopBarStartAction::WindowsStart => TopBarStartAction::SystemMenu,
            };
        }
        "top_bar_clock_position" => {
            s.top_bar.clock_position = match s.top_bar.clock_position {
                TopBarClockPosition::Right => TopBarClockPosition::Center,
                TopBarClockPosition::Center => TopBarClockPosition::Right,
            };
            s.top_bar.widget_zones.remove("Clock");
        }
        "top_bar_show_app_menus" => s.top_bar.show_app_menus = !s.top_bar.show_app_menus,
        "top_bar_show_app_icon" => s.top_bar.show_app_icon = !s.top_bar.show_app_icon,
        "top_bar_show_search" => s.top_bar.show_search = !s.top_bar.show_search,
        "top_bar_show_tray" => s.top_bar.show_tray = !s.top_bar.show_tray,
        "top_bar_show_quick_settings" => {
            s.top_bar.show_quick_settings = !s.top_bar.show_quick_settings
        }
        "top_bar_bg" => {
            s.top_bar.surface.background = match s.top_bar.surface.background {
                SurfaceBackground::Glass => SurfaceBackground::Solid,
                SurfaceBackground::Solid => SurfaceBackground::None,
                SurfaceBackground::None => SurfaceBackground::LiquidGlass,
                SurfaceBackground::LiquidGlass => SurfaceBackground::Glass,
            };
        }
        "top_bar_opacity" => {
            if let Some(f) = click_frac {
                s.top_bar.surface.opacity = f as f64;
            }
        }
        "top_bar_adaptive_surface" => s.top_bar.adaptive_surface = !s.top_bar.adaptive_surface,
        "top_bar_fs_reveal" => s.top_bar.fullscreen_reveal = !s.top_bar.fullscreen_reveal,
        "top_bar_notch_merge" => s.top_bar.notch_merge_island = !s.top_bar.notch_merge_island,
        "top_bar_collapsible_tray" => s.top_bar.collapsible_tray = !s.top_bar.collapsible_tray,
        "top_bar_status_indicators" => {
            s.top_bar.show_status_indicators = !s.top_bar.show_status_indicators
        }
        "top_bar_dbl_max" => s.top_bar.double_click_maximize = !s.top_bar.double_click_maximize,
        "top_bar_wheel_action" => {
            s.top_bar.wheel_action = match s.top_bar.wheel_action {
                TopBarWheelAction::Volume => TopBarWheelAction::VirtualDesktop,
                TopBarWheelAction::VirtualDesktop => TopBarWheelAction::Brightness,
                TopBarWheelAction::Brightness => TopBarWheelAction::Off,
                TopBarWheelAction::Off => TopBarWheelAction::Volume,
            };
        }
        "weather_unit" => {
            s.weather_unit = match s.weather_unit {
                TemperatureUnit::Celsius => TemperatureUnit::Fahrenheit,
                TemperatureUnit::Fahrenheit => TemperatureUnit::Celsius,
            };
        }
        "di_enabled" => s.dynamic_island_enabled = !s.dynamic_island_enabled,
        "di_fs" => s.dynamic_island_hide_in_fullscreen = !s.dynamic_island_hide_in_fullscreen,
        "mf_enabled" => s.media_flyout_enabled = !s.media_flyout_enabled,
        "mf_compact" => s.compact_layout = !s.compact_layout,
        "mf_pos" => {
            s.flyout_position = FlyoutPosition::from_index((s.flyout_position as i32 + 1) % 6);
        }
        "mf_seekbar" => s.seekbar_enabled = !s.seekbar_enabled,
        "mf_shuf_rep" => {
            let next = !(s.shuffle_enabled && s.repeat_enabled);
            s.shuffle_enabled = next;
            s.repeat_enabled = next;
        }
        "mf_album_accent" => s.use_album_art_as_accent_color = !s.use_album_art_as_accent_color,
        "mf_always" => s.media_flyout_always_display = !s.media_flyout_always_display,
        "test_mf" => {
            let _ = st.tx.send(SettingsUiAction::TestMediaFlyout);
            return;
        }
        "vol_enabled" => s.volume_control_enabled = !s.volume_control_enabled,
        "vol_mixer" => s.volume_mixer_enabled = !s.volume_mixer_enabled,
        "vol_highlight" => {
            s.volume_mixer_highlight_active_apps = !s.volume_mixer_highlight_active_apps
        }
        "vol_above" => s.volume_control_above_media_flyout = !s.volume_control_above_media_flyout,
        "test_vol" => {
            let _ = st.tx.send(SettingsUiAction::TestVolumeFlyout);
            return;
        }
        "lk_enabled" => s.lock_keys_enabled = !s.lock_keys_enabled,
        "lk_caps" => s.lock_keys_caps_enabled = !s.lock_keys_caps_enabled,
        "lk_num" => s.lock_keys_num_enabled = !s.lock_keys_num_enabled,
        "lk_scroll" => {
            let next = !s.lock_keys_scroll_enabled;
            s.lock_keys_scroll_enabled = next;
            s.lock_keys_insert_enabled = next;
        }
        "lk_anim" => {
            s.lock_keys_animated = !s.lock_keys_animated;
            s.lock_keys_bold_ui = s.lock_keys_animated;
        }
        "nu_enabled" => s.next_up_enabled = !s.next_up_enabled,
        "nu_acrylic" => s.next_up_acrylic_enabled = !s.next_up_acrylic_enabled,
        "tm_enabled" => s.taskbar_widget_enabled = !s.taskbar_widget_enabled,
        "tm_ctrls" => s.taskbar_widget_controls_enabled = !s.taskbar_widget_controls_enabled,
        "tm_fixed" => s.taskbar_widget_fixed_width = !s.taskbar_widget_fixed_width,
        "tm_hide_idle" => s.taskbar_widget_hide_when_paused = !s.taskbar_widget_hide_when_paused,
        "prefer_playing_media" => s.prefer_playing_media_session = !s.prefer_playing_media_session,
        "tv_enabled" => s.taskbar_visualizer_enabled = !s.taskbar_visualizer_enabled,
        "tv_bars" => {
            if let Some(f) = click_frac {
                s.taskbar_visualizer_bar_count = (4.0 + f * 28.0).round() as usize;
            }
        }
        "tv_centered" => s.taskbar_visualizer_centered_bars = !s.taskbar_visualizer_centered_bars,
        "af_enabled" => s.app_filtering_enabled = !s.app_filtering_enabled,
        "af_mode" => {
            s.app_filtering_mode = match s.app_filtering_mode {
                AppFilterMode::Whitelist => AppFilterMode::Blacklist,
                AppFilterMode::Blacklist => AppFilterMode::Whitelist,
            };
        }
        "prof_save_work" => profiles::save_current_as_profile(s, "Work", Vec::new()),
        "backup_export" => {
            if let Ok(up) = std::env::var("USERPROFILE") {
                let dest = std::path::PathBuf::from(up).join("Desktop/BetterTaskbar-Backup.zip");
                let _ = SettingsStore::export_backup_archive(&dest);
            }
            return;
        }
        "hk_launcher_enabled" => {
            s.launcher_hotkey = if s.launcher_hotkey == HotkeyChoice::Disabled {
                HotkeyChoice::AltSpace
            } else {
                HotkeyChoice::Disabled
            };
        }
        "hk_launcher" => {
            s.launcher_hotkey = match s.launcher_hotkey {
                HotkeyChoice::AltSpace => HotkeyChoice::CtrlSpace,
                HotkeyChoice::CtrlSpace => HotkeyChoice::CtrlAltSpace,
                HotkeyChoice::CtrlAltSpace => HotkeyChoice::Disabled,
                _ => HotkeyChoice::AltSpace,
            };
        }
        "hk_dock" => {
            s.dock_hotkey = match s.dock_hotkey {
                HotkeyChoice::CtrlAltD => HotkeyChoice::WinAltD,
                HotkeyChoice::WinAltD => HotkeyChoice::Disabled,
                _ => HotkeyChoice::CtrlAltD,
            };
        }
        "start_action" => {
            s.start_action = match s.start_action {
                StartButtonAction::WindowsStart => StartButtonAction::Launcher,
                StartButtonAction::Launcher => StartButtonAction::WindowsStart,
            };
        }
        "show_bin" => s.show_recycle_bin = !s.show_recycle_bin,
        "win_nums" => s.win_number_shortcuts = !s.win_number_shortcuts,
        "todo_hk" => s.todo_hotkey_enabled = !s.todo_hotkey_enabled,
        "open_data" => {
            open_folder(&crate::log::app_data_dir().to_string_lossy());
            return;
        }
        "custom_script_interval" => {
            s.custom_script_interval_secs = match s.custom_script_interval_secs {
                5 => 10,
                10 => 30,
                30 => 60,
                60 => 300,
                _ => 5,
            };
        }
        "copy_ai_widget_prompt" => {
            let tr = st.loc.active_code().starts_with("tr");
            let prompt = crate::widgets::ai_widget_prompt(tr);
            let ok = crate::platform::shell::write_clipboard_text(prompt);
            st.script_status = if ok {
                st.loc
                    .get_or("CustomScriptPromptCopied", "Copied AI prompt to clipboard")
                    .to_string()
            } else {
                "Clipboard unavailable".into()
            };
            return;
        }
        "add_sample_custom_widget" => {
            let id = "custom:ping".to_string();
            if !s.custom_widgets.iter().any(|c| c.id == id) {
                s.custom_widgets.push(crate::config::CustomWidgetConfig {
                    id: id.clone(),
                    title: "Ping".into(),
                    command: "$p=Test-Connection 1.1.1.1 -Count 1 -EA SilentlyContinue; @{primary=\"$($p.ResponseTime)ms\";secondary=\"1.1.1.1\";state=\"ok\"} | ConvertTo-Json -Compress".into(),
                    interval_secs: 15,
                    ..Default::default()
                });
            }
            if !s.widgets.iter().any(|w| w == &id) {
                s.widgets.push(id);
            }
            st.script_status = st
                .loc
                .get_or("CustomWidgetAdded", "Added custom:ping widget")
                .to_string();
        }
        "auto_check_updates" => s.auto_check_updates = !s.auto_check_updates,
        "install_update" => {
            if st.update_installing {
                return;
            }
            st.update_installing = true;
            st.update_status = st
                .loc
                .get_or("DownloadingUpdate", "Downloading and verifying the update…")
                .to_string();
            let _ = st.tx.send(SettingsUiAction::InstallUpdate);
            return;
        }
        "check_update" => {
            if st.update_installing {
                return;
            }
            st.update_status = st
                .loc
                .get_or("CheckingUpdates", "Checking GitHub Releases…")
                .to_string();
            let _ = st.tx.send(SettingsUiAction::CheckForUpdates);
            return;
        }
        "quit_app" => {
            let _ = st.tx.send(SettingsUiAction::RestoreAndQuit);
            return;
        }
        other => {
            if let Some(tid) = other.strip_prefix("themepack:") {
                if s.theme_pack.as_deref() == Some(tid) {
                    s.theme_pack = None;
                } else {
                    s.theme_pack = Some(tid.to_string());
                }
            } else if let Some(wid) = other.strip_prefix("widget_toggle:") {
                if let Some(pos) = s.widgets.iter().position(|w| w == wid) {
                    s.widgets.remove(pos);
                } else {
                    s.widgets.push(wid.to_string());
                }
            } else if let Some(wid) = other.strip_prefix("tb_widget:") {
                s.top_bar.cycle_widget_zone(wid);
            } else if let Some(wid) = other.strip_prefix("di_assign:") {
                if s.dynamic_island_placements.contains_key(wid) {
                    s.dynamic_island_placements.remove(wid);
                } else {
                    s.dynamic_island_placements.insert(
                        wid.to_string(),
                        AppSettings::DYNAMIC_ISLAND_ALL_DISPLAYS.to_string(),
                    );
                }
            } else if let Some(pname) = other.strip_prefix("prof_apply:") {
                let _ = profiles::apply_profile(s, pname);
            }
        }
    }

    if st.dry_run {
        return;
    }
    commit_settings(st);
}

/// Validates, saves and broadcasts the current settings.
fn commit_settings(st: &mut SettingsState) {
    let s = &mut st.settings;
    s.validate();
    st.tokens = ThemeManager::tokens_for(s);
    let _ = SettingsStore::save(s);
    let _ = st
        .tx
        .send(SettingsUiAction::SettingsUpdated(Box::new(s.clone())));
    unsafe {
        let _ = InvalidateRect(st.hwnd, None, false);
    }
}

/// Installed font families (DirectWrite system collection), sorted, cached.
fn installed_fonts(st: &mut SettingsState) -> Vec<String> {
    if let Some(ref f) = st.font_cache {
        return f.clone();
    }
    let mut out: Vec<String> = Vec::new();
    unsafe {
        use windows::Win32::Foundation::BOOL;
        use windows::Win32::Graphics::DirectWrite::IDWriteFontCollection;
        let mut coll: Option<IDWriteFontCollection> = None;
        if st
            .ctx
            .dwrite_factory
            .GetSystemFontCollection(&mut coll, false)
            .is_ok()
        {
            if let Some(coll) = coll {
                for i in 0..coll.GetFontFamilyCount() {
                    let Ok(fam) = coll.GetFontFamily(i) else {
                        continue;
                    };
                    let Ok(names) = fam.GetFamilyNames() else {
                        continue;
                    };
                    let mut idx = 0u32;
                    let mut exists = BOOL(0);
                    let _ = names.FindLocaleName(windows::core::w!("en-us"), &mut idx, &mut exists);
                    if !exists.as_bool() {
                        idx = 0;
                    }
                    let Ok(len) = names.GetStringLength(idx) else {
                        continue;
                    };
                    let mut buf = vec![0u16; len as usize + 1];
                    if names.GetString(idx, &mut buf).is_ok() {
                        let n = String::from_utf16_lossy(&buf[..len as usize]);
                        if !n.is_empty() && !n.starts_with('@') {
                            out.push(n);
                        }
                    }
                }
            }
        }
    }
    out.sort_by_key(|a| a.to_lowercase());
    out.dedup();
    st.font_cache = Some(out.clone());
    out
}

/// Label a cycle row currently shows.
fn cycle_label(st: &SettingsState, id: &str) -> Option<String> {
    build_rows_for_state(st)
        .into_iter()
        .find_map(|r| match r.control {
            RowControl::Cycle { val, id: rid } if rid == id => Some(val),
            _ => None,
        })
}

/// Builds the dropdown for a cycle row: the font picker lists installed fonts; every
/// other row lists the values its cycle steps through.
fn open_dropdown(st: &mut SettingsState, id: &str, anchor: RectF) {
    let mut items: Vec<DropItem> = Vec::new();
    let mut current = 0;
    if id == "ui_font" {
        for (v, l) in UI_FONTS {
            items.push(DropItem {
                label: l.to_string(),
                font: if v.is_empty() {
                    None
                } else {
                    Some(v.to_string())
                },
                value: DropValue::Font(v.to_string()),
            });
        }
        for f in installed_fonts(st) {
            if UI_FONTS.iter().any(|(v, _)| v.eq_ignore_ascii_case(&f)) {
                continue;
            }
            items.push(DropItem {
                label: f.clone(),
                font: Some(f.clone()),
                value: DropValue::Font(f),
            });
        }
        current = items
            .iter()
            .position(|i| matches!(&i.value, DropValue::Font(v) if v.eq_ignore_ascii_case(&st.settings.ui_font)))
            .unwrap_or(0);
    } else {
        let orig = st.settings.clone();
        let Some(first) = cycle_label(st, id) else {
            return;
        };
        st.dry_run = true;
        items.push(DropItem {
            label: first.clone(),
            font: None,
            value: DropValue::Settings(Box::new(orig.clone())),
        });
        for _ in 0..40 {
            apply_row_click(st, id, None);
            let Some(l) = cycle_label(st, id) else { break };
            if items.iter().any(|i| i.label == l) {
                break;
            }
            items.push(DropItem {
                label: l,
                font: None,
                value: DropValue::Settings(Box::new(st.settings.clone())),
            });
        }
        st.dry_run = false;
        st.settings = orig;
        if items.len() < 2 {
            apply_row_click(st, id, None);
            return;
        }
    }
    let scroll = current
        .saturating_sub(DROP_MAX_ROWS / 2)
        .min(items.len().saturating_sub(DROP_MAX_ROWS));
    st.dropdown = Some(Dropdown {
        id: id.to_string(),
        items,
        anchor,
        current,
        hover: Some(current),
        scroll,
        rect: RectF::default(),
    });
}

fn pick_dropdown(st: &mut SettingsState, idx: usize) {
    let Some(dd) = st.dropdown.take() else { return };
    let Some(item) = dd.items.get(idx).cloned() else {
        return;
    };
    match item.value {
        DropValue::Font(f) => st.settings.ui_font = f,
        DropValue::Settings(snap) => st.settings = *snap,
    }
    commit_settings(st);
}

pub(super) fn dropdown_hit(st: &SettingsState, px: f32, py: f32) -> Option<usize> {
    let dd = st.dropdown.as_ref()?;
    if !dd.rect.contains(px, py) {
        return None;
    }
    let i = dd.scroll + ((py - dd.rect.y - DROP_PAD) / DROP_ROW_H).max(0.0) as usize;
    (i < dd.items.len().min(dd.scroll + DROP_MAX_ROWS)).then_some(i)
}

fn byte_idx(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(s.len())
}

fn is_word_sep(c: char) -> bool {
    c.is_whitespace() || ",/.-:;@+".contains(c)
}

fn word_left(s: &str, ci: usize) -> usize {
    let v: Vec<char> = s.chars().collect();
    let mut i = ci.min(v.len());
    while i > 0 && is_word_sep(v[i - 1]) {
        i -= 1;
    }
    while i > 0 && !is_word_sep(v[i - 1]) {
        i -= 1;
    }
    i
}

fn word_right(s: &str, ci: usize) -> usize {
    let v: Vec<char> = s.chars().collect();
    let mut i = ci.min(v.len());
    while i < v.len() && !is_word_sep(v[i]) {
        i += 1;
    }
    while i < v.len() && is_word_sep(v[i]) {
        i += 1;
    }
    i
}

pub(super) fn edit_buf(st: &SettingsState) -> &str {
    st.editing.as_ref().map(|(_, b)| b.as_str()).unwrap_or("")
}

pub(super) fn sel_range(st: &SettingsState) -> Option<(usize, usize)> {
    let a = st.sel_anchor?;
    (a != st.caret).then(|| (a.min(st.caret), a.max(st.caret)))
}

fn delete_range(st: &mut SettingsState, a: usize, b: usize) {
    if let Some((_, buf)) = st.editing.as_mut() {
        let (ba, bb) = (byte_idx(buf, a), byte_idx(buf, b));
        if ba < bb {
            buf.replace_range(ba..bb, "");
        }
    }
    st.caret = a;
    st.sel_anchor = None;
}

fn insert_text(st: &mut SettingsState, s: &str) {
    if let Some((a, b)) = sel_range(st) {
        delete_range(st, a, b);
    }
    st.sel_anchor = None;
    if let Some((_, buf)) = st.editing.as_mut() {
        let bi = byte_idx(buf, st.caret);
        buf.insert_str(bi, s);
        st.caret += s.chars().count();
    }
}

/// Caret index nearest to window x inside the field being edited.
fn caret_from_x(st: &mut SettingsState, px: f32) -> usize {
    let font = st.tokens.interface_font.clone();
    let text = edit_buf(st).to_string();
    let rel = px - st.edit_inner.x + st.text_scroll;
    if rel <= 0.0 {
        return 0;
    }
    let mut prev_w = 0.0;
    for (n, (b, ch)) in text.char_indices().enumerate() {
        let w = st
            .ctx
            .measure_text(&text[..b + ch.len_utf8()], &font, 12.5, TextWeight::Normal);
        if rel < (prev_w + w) * 0.5 {
            return n;
        }
        prev_w = w;
    }
    text.chars().count()
}

fn commit_edit(st: &mut SettingsState) {
    if let Some((id, buf)) = st.editing.take() {
        apply_text(st, &id, &buf);
    }
    st.sel_anchor = None;
    st.text_drag = false;
}

/// Starts editing the text row `idx` (keeps an edit already running on it).
fn begin_edit(st: &mut SettingsState, idx: usize) {
    let Some(row) = st.row_rects.get(idx).cloned() else {
        return;
    };
    let RowControl::Text { id, val, .. } = row.control else {
        return;
    };
    if st.editing.as_ref().is_some_and(|(e, _)| *e != id) {
        commit_edit(st);
    }
    if st.editing.is_none() {
        st.caret = val.chars().count();
        st.editing = Some((id, val));
        st.sel_anchor = None;
        st.text_scroll = 0.0;
    }
    let f = row.hit_rect;
    st.edit_inner = RectF::new(f.x + 10.0, f.y, f.width - 20.0, f.height);
    st.focus = Focus::Row(idx);
}

// ───────────────────────────── state transitions ─────────────────────────────

fn invalidate(st: &SettingsState) {
    unsafe {
        let _ = InvalidateRect(st.hwnd, None, false);
    }
}

fn scroll_to(st: &mut SettingsState, target: f32) {
    use windows::Win32::UI::WindowsAndMessaging::SetTimer;
    st.scroll_target = target.clamp(0.0, st.max_scroll.max(0.0));
    if (st.scroll_target - st.scroll_y).abs() < 0.5 {
        return;
    }
    if !st.scroll_timer {
        st.scroll_timer = true;
        st.scroll_tick = std::time::Instant::now();
        unsafe {
            SetTimer(st.hwnd, SCROLL_TIMER_ID, 10, None);
        }
    }
    invalidate(st);
}

fn stop_scroll_anim(st: &mut SettingsState) {
    use windows::Win32::UI::WindowsAndMessaging::KillTimer;
    if st.scroll_timer {
        st.scroll_timer = false;
        unsafe {
            let _ = KillTimer(st.hwnd, SCROLL_TIMER_ID);
        }
    }
}

fn jump_scroll(st: &mut SettingsState, y: f32) {
    stop_scroll_anim(st);
    st.scroll_y = y.max(0.0);
    st.scroll_target = st.scroll_y;
}

/// Scrolls so row `i` (and its card heading, for the first row of a card) is in view.
fn ensure_row_visible(st: &mut SettingsState, i: usize) {
    let Some(r) = st.row_rects.get(i) else { return };
    let vh = st.view_rect.height;
    let first_in_card = i == 0 || st.row_rects[i - 1].group != r.group;
    let top = r.content_y - if first_in_card { 40.0 } else { 12.0 };
    let bottom = r.content_bottom + 14.0;
    let mut tgt = st.scroll_target;
    if i == 0 {
        tgt = 0.0;
    } else if top < tgt {
        tgt = top;
    } else if bottom > tgt + vh {
        tgt = bottom - vh;
    }
    scroll_to(st, tgt);
}

fn set_focus(st: &mut SettingsState, f: Focus) {
    st.focus = f;
    st.focus_visible = true;
    if let Focus::Row(i) = f {
        ensure_row_visible(st, i);
    }
    invalidate(st);
}

fn select_section(st: &mut SettingsState, sec: SettingsSection) {
    commit_edit(st);
    st.dropdown = None;
    st.section = sec;
    st.search.clear();
    st.hover = Hit::None;
    jump_scroll(st, 0.0);
    invalidate(st);
}

fn search_changed(st: &mut SettingsState) {
    st.focus = Focus::Search;
    st.hover = Hit::None;
    jump_scroll(st, 0.0);
    invalidate(st);
}

fn hide_settings(st: &mut SettingsState) {
    stop_scroll_anim(st);
    st.scroll_y = st.scroll_target;
    st.editing = None;
    st.dropdown = None;
    st.slider_drag = None;
    st.thumb_drag = None;
    st.text_drag = false;
    st.hover = Hit::None;
    st.pressed = Hit::None;
    st.visible = false;
    hide_window(st.hwnd);
    if let Some(t) = st.target.as_mut() {
        t.release(); // big, rarely shown: free its D3D device while hidden
    }
}

/// Click / Enter / Space on a row.
fn activate_row(st: &mut SettingsState, i: usize, from_keyboard: bool) {
    let Some(row) = st.row_rects.get(i).cloned() else {
        return;
    };
    st.focus = Focus::Row(i);
    match row.control {
        RowControl::Toggle { id, .. } | RowControl::Action { id, .. } => {
            commit_edit(st);
            apply_row_click(st, &id, None);
        }
        RowControl::Cycle { id, .. } => {
            commit_edit(st);
            open_dropdown(st, &id, row.hit_rect);
        }
        RowControl::Text { .. } => {
            begin_edit(st, i);
            if from_keyboard {
                // Keyboard entry selects the value so typing replaces it.
                st.sel_anchor = Some(0);
                st.caret = edit_buf(st).chars().count();
            }
        }
        RowControl::Slider { .. } => {}
    }
    invalidate(st);
}

fn slider_step(st: &mut SettingsState, i: usize, dir: f32) {
    let Some(row) = st.row_rects.get(i).cloned() else {
        return;
    };
    if let RowControl::Slider { frac, id, .. } = row.control {
        let step = if id == "tv_bars" { 1.0 / 28.0 } else { 0.05 };
        let f = (((frac + dir * step) / step).round() * step).clamp(0.0, 1.0);
        apply_row_click(st, &id, Some(f));
    }
}

fn hit_test(st: &SettingsState, px: f32, py: f32) -> Hit {
    if st.close_rect.contains(px, py) {
        return Hit::Close;
    }
    if st.search_clear_rect.width > 0.0 && st.search_clear_rect.contains(px, py) {
        return Hit::SearchClear;
    }
    if st.search_rect.contains(px, py) {
        return Hit::SearchBox;
    }
    for (i, &(_, rc)) in st.nav_rects.iter().enumerate() {
        if rc.contains(px, py) {
            return Hit::Nav(i);
        }
    }
    if st.scroll_track.width > 0.0 && st.scroll_track.contains(px, py) {
        return if st.scroll_thumb.contains(px, py) {
            Hit::ScrollThumb
        } else {
            Hit::ScrollTrack
        };
    }
    if py >= st.view_rect.y {
        for (i, r) in st.row_rects.iter().enumerate() {
            if r.hit_rect.width > 0.0 && r.hit_rect.contains(px, py) {
                return Hit::Control(i);
            }
            if r.row_rect.width > 0.0 && r.row_rect.contains(px, py) {
                return Hit::Row(i);
            }
        }
    }
    Hit::None
}

fn row_is_text(st: &SettingsState, i: usize) -> bool {
    st.row_rects
        .get(i)
        .is_some_and(|r| matches!(r.control, RowControl::Text { .. }))
}

fn editing_row(st: &SettingsState, i: usize) -> bool {
    match (st.editing.as_ref(), st.row_rects.get(i)) {
        (Some((eid, _)), Some(r)) => control_id(&r.control) == eid,
        _ => false,
    }
}

fn key_down(vk: u16) -> bool {
    unsafe {
        (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(vk as i32) as u16 & 0x8000) != 0
    }
}

fn mouse_pt(hwnd: HWND, lparam: LPARAM) -> (f32, f32) {
    let s = crate::ui::window_base::window_scale(hwnd);
    (
        (lparam.0 & 0xFFFF) as i16 as f32 / s,
        ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / s,
    )
}

/// Keys while a text field is being edited. Returns false to let Tab fall through.
fn edit_key(st: &mut SettingsState, vk: u16, ctrl: bool, shift: bool) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DELETE, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB,
    };
    let text = edit_buf(st).to_string();
    let len = text.chars().count();
    let move_to = |st: &mut SettingsState, to: usize| {
        if shift {
            if st.sel_anchor.is_none() {
                st.sel_anchor = Some(st.caret);
            }
        } else {
            st.sel_anchor = None;
        }
        st.caret = to.min(len);
    };
    match vk {
        v if v == VK_RETURN.0 => commit_edit(st),
        v if v == VK_ESCAPE.0 => {
            st.editing = None;
            st.sel_anchor = None;
        }
        v if v == VK_TAB.0 => {
            commit_edit(st);
            return false;
        }
        v if v == VK_LEFT.0 => match sel_range(st) {
            Some((a, _)) if !shift => {
                st.caret = a;
                st.sel_anchor = None;
            }
            _ => {
                let to = if ctrl {
                    word_left(&text, st.caret)
                } else {
                    st.caret.saturating_sub(1)
                };
                move_to(st, to);
            }
        },
        v if v == VK_RIGHT.0 => match sel_range(st) {
            Some((_, b)) if !shift => {
                st.caret = b;
                st.sel_anchor = None;
            }
            _ => {
                let to = if ctrl {
                    word_right(&text, st.caret)
                } else {
                    st.caret + 1
                };
                move_to(st, to);
            }
        },
        v if v == VK_HOME.0 => move_to(st, 0),
        v if v == VK_END.0 => move_to(st, len),
        v if v == VK_BACK.0 => {
            if let Some((a, b)) = sel_range(st) {
                delete_range(st, a, b);
            } else if ctrl {
                let a = word_left(&text, st.caret);
                delete_range(st, a, st.caret);
            } else if st.caret > 0 {
                delete_range(st, st.caret - 1, st.caret);
            }
        }
        v if v == VK_DELETE.0 => {
            if let Some((a, b)) = sel_range(st) {
                delete_range(st, a, b);
            } else if ctrl {
                let b = word_right(&text, st.caret);
                delete_range(st, st.caret, b);
            } else if st.caret < len {
                delete_range(st, st.caret, st.caret + 1);
            }
        }
        v if ctrl && v == b'A' as u16 => {
            st.sel_anchor = Some(0);
            st.caret = len;
        }
        v if ctrl && (v == b'C' as u16 || v == b'X' as u16) => {
            // With no selection, copy / cut acts on the whole value.
            let (a, b) = sel_range(st).unwrap_or((0, len));
            let part: String = text.chars().skip(a).take(b - a).collect();
            if !part.is_empty() {
                let _ = crate::platform::shell::write_clipboard_text(&part);
                if v == b'X' as u16 {
                    delete_range(st, a, b);
                }
            }
        }
        v if ctrl && v == b'V' as u16 => {
            let clip = crate::platform::shell::read_clipboard_preview(4096);
            let clean: String = clip
                .trim()
                .chars()
                .map(|c| {
                    if c == '\r' || c == '\n' || c == '\t' {
                        ' '
                    } else {
                        c
                    }
                })
                .collect();
            insert_text(st, &clean);
        }
        _ => {}
    }
    true
}

/// Keys when no field is being edited and no dropdown is open.
fn main_key(st: &mut SettingsState, vk: u16, ctrl: bool, shift: bool) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN,
        VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
    };
    let n = st.row_rects.len();
    let sec_idx = SECTIONS
        .iter()
        .position(|(s, _)| *s == st.section)
        .unwrap_or(0);
    let is_slider = |st: &SettingsState, i: usize| {
        st.row_rects
            .get(i)
            .is_some_and(|r| matches!(r.control, RowControl::Slider { .. }))
    };
    match vk {
        v if v == VK_ESCAPE.0 => {
            if st.search.is_empty() {
                hide_settings(st);
            } else {
                st.search.clear();
                search_changed(st);
            }
        }
        v if v == VK_TAB.0 => {
            // Tab order: search → page list → each row → search.
            let next = if !shift {
                match st.focus {
                    Focus::Search => Focus::Nav,
                    Focus::Nav if n > 0 => Focus::Row(0),
                    Focus::Nav => Focus::Search,
                    Focus::Row(i) if i + 1 < n => Focus::Row(i + 1),
                    Focus::Row(_) => Focus::Search,
                }
            } else {
                match st.focus {
                    Focus::Search if n > 0 => Focus::Row(n - 1),
                    Focus::Search => Focus::Nav,
                    Focus::Nav => Focus::Search,
                    Focus::Row(0) => Focus::Nav,
                    Focus::Row(i) => Focus::Row(i - 1),
                }
            };
            set_focus(st, next);
        }
        v if v == VK_DOWN.0 || v == VK_UP.0 => {
            let down = v == VK_DOWN.0;
            match st.focus {
                Focus::Search if down && n > 0 => set_focus(st, Focus::Row(0)),
                Focus::Search => {}
                Focus::Nav => {
                    let j = if down {
                        (sec_idx + 1).min(SECTIONS.len() - 1)
                    } else {
                        sec_idx.saturating_sub(1)
                    };
                    select_section(st, SECTIONS[j].0);
                    set_focus(st, Focus::Nav);
                }
                Focus::Row(i) if down => {
                    set_focus(st, Focus::Row((i + 1).min(n.saturating_sub(1))))
                }
                Focus::Row(0) => set_focus(st, Focus::Search),
                Focus::Row(i) => set_focus(st, Focus::Row(i - 1)),
            }
        }
        v if v == VK_LEFT.0 || v == VK_RIGHT.0 => {
            let right = v == VK_RIGHT.0;
            match st.focus {
                Focus::Row(i) if is_slider(st, i) => {
                    slider_step(st, i, if right { 1.0 } else { -1.0 });
                    st.focus_visible = true;
                }
                Focus::Row(_) if !right => set_focus(st, Focus::Nav),
                Focus::Nav if right && n > 0 => set_focus(st, Focus::Row(0)),
                _ => {}
            }
        }
        v if v == VK_HOME.0 || v == VK_END.0 => {
            let home = v == VK_HOME.0;
            match st.focus {
                Focus::Row(_) if n > 0 => set_focus(st, Focus::Row(if home { 0 } else { n - 1 })),
                Focus::Nav => {
                    select_section(st, SECTIONS[if home { 0 } else { SECTIONS.len() - 1 }].0);
                    set_focus(st, Focus::Nav);
                }
                _ => {}
            }
        }
        v if v == VK_PRIOR.0 || v == VK_NEXT.0 => {
            let page = st.view_rect.height * 0.85;
            let t = st.scroll_target + if v == VK_NEXT.0 { page } else { -page };
            scroll_to(st, t);
        }
        v if v == VK_RETURN.0 => match st.focus {
            Focus::Row(i) => {
                st.focus_visible = true;
                activate_row(st, i, true);
            }
            _ if n > 0 => set_focus(st, Focus::Row(0)),
            _ => {}
        },
        v if v == VK_SPACE.0 && st.focus != Focus::Search => {
            st.swallow_char = true;
            match st.focus {
                Focus::Row(i) => {
                    st.focus_visible = true;
                    activate_row(st, i, true);
                }
                _ if n > 0 => set_focus(st, Focus::Row(0)),
                _ => {}
            }
        }
        v if v == VK_BACK.0 => {
            if ctrl {
                st.search.clear();
            } else {
                st.search.pop();
            }
            search_changed(st);
        }
        v if ctrl && v == b'V' as u16 => {
            st.search
                .push_str(crate::platform::shell::read_clipboard_preview(200).trim());
            search_changed(st);
        }
        v if ctrl && v == b'F' as u16 => {
            st.focus = Focus::Search;
            st.focus_visible = false;
            invalidate(st);
        }
        _ => {}
    }
}

// ───────────────────────────── dropdown ─────────────────────────────

// ───────────────────────────── window procedure ─────────────────────────────

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_DOWN, VK_END,
        VK_ESCAPE, VK_HOME, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetMessageTime, LoadCursorW, SetCursor, IDC_IBEAM, WM_CAPTURECHANGED, WM_MOUSEMOVE,
        WM_SETCURSOR, WM_TIMER,
    };
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_LBUTTONDOWN => {
            let (px, py) = mouse_pt(hwnd, lparam);
            if st.dropdown.is_some() {
                return LRESULT(0); // picked / dismissed on button-up
            }
            let hit = hit_test(st, px, py);
            st.focus_visible = false;
            // Clicking anywhere but the field being edited saves it.
            let on_edit = matches!(hit, Hit::Control(i) | Hit::Row(i) if editing_row(st, i));
            if st.editing.is_some() && !on_edit {
                commit_edit(st);
            }
            match hit {
                Hit::None if py < HEADER_H => {
                    // Drag the window by its header.
                    let _ = ReleaseCapture();
                    let _ = SendMessageW(
                        hwnd,
                        WM_NCLBUTTONDOWN,
                        WPARAM(HTCAPTION as usize),
                        LPARAM(0),
                    );
                    return LRESULT(0);
                }
                Hit::Control(i) | Hit::Row(i) if row_is_text(st, i) => {
                    let was_editing = editing_row(st, i);
                    begin_edit(st, i);
                    if matches!(hit, Hit::Control(_)) || was_editing {
                        let now = GetMessageTime();
                        let dbl = windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime()
                            as i32;
                        let (t0, x0, y0) = st.last_click;
                        st.last_click = (now, px, py);
                        st.caret = caret_from_x(st, px);
                        if was_editing
                            && now.wrapping_sub(t0) <= dbl
                            && (px - x0).abs() < 5.0
                            && (py - y0).abs() < 5.0
                        {
                            // Double-click selects the word under the pointer.
                            let text = edit_buf(st).to_string();
                            let v: Vec<char> = text.chars().collect();
                            let (mut a, mut b) = (st.caret.min(v.len()), st.caret.min(v.len()));
                            while a > 0 && !is_word_sep(v[a - 1]) {
                                a -= 1;
                            }
                            while b < v.len() && !is_word_sep(v[b]) {
                                b += 1;
                            }
                            st.sel_anchor = Some(a);
                            st.caret = b;
                        } else {
                            st.sel_anchor = Some(st.caret);
                            st.text_drag = true;
                            SetCapture(hwnd);
                        }
                    }
                }
                Hit::Control(i)
                    if st
                        .row_rects
                        .get(i)
                        .is_some_and(|r| matches!(r.control, RowControl::Slider { .. })) =>
                {
                    let r = st.row_rects[i].clone();
                    let track = slider_track(r.hit_rect);
                    let id = control_id(&r.control).to_string();
                    let f = ((px - track.x) / track.width.max(1.0)).clamp(0.0, 1.0);
                    st.dry_run = true; // live preview while dragging; saved on release
                    apply_row_click(st, &id, Some(f));
                    st.dry_run = false;
                    st.slider_drag = Some((id, track));
                    st.focus = Focus::Row(i);
                    st.pressed = hit;
                    SetCapture(hwnd);
                }
                Hit::ScrollThumb => {
                    st.thumb_drag = Some(py - st.scroll_thumb.y);
                    stop_scroll_anim(st);
                    st.scroll_target = st.scroll_y;
                    SetCapture(hwnd);
                }
                Hit::ScrollTrack => {
                    let page = st.view_rect.height * 0.85;
                    let t = if py < st.scroll_thumb.y {
                        st.scroll_target - page
                    } else {
                        st.scroll_target + page
                    };
                    scroll_to(st, t);
                }
                Hit::SearchBox | Hit::SearchClear => {
                    st.focus = Focus::Search;
                    st.pressed = hit;
                }
                _ => st.pressed = hit,
            }
            invalidate(st);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (px, py) = mouse_pt(hwnd, lparam);

            if st.dropdown.is_some() {
                // A click inside picks; anywhere else just closes the list.
                if let Some(i) = dropdown_hit(st, px, py) {
                    pick_dropdown(st, i);
                } else {
                    st.dropdown = None;
                }
                st.pressed = Hit::None;
                invalidate(st);
                return LRESULT(0);
            }
            if st.slider_drag.take().is_some() {
                let _ = ReleaseCapture();
                st.pressed = Hit::None;
                commit_settings(st);
                return LRESULT(0);
            }
            if st.thumb_drag.take().is_some() {
                let _ = ReleaseCapture();
                st.hover = hit_test(st, px, py);
                invalidate(st);
                return LRESULT(0);
            }
            if st.text_drag {
                st.text_drag = false;
                let _ = ReleaseCapture();
                if st.sel_anchor == Some(st.caret) {
                    st.sel_anchor = None;
                }
                invalidate(st);
                return LRESULT(0);
            }

            let hit = hit_test(st, px, py);
            let pressed = std::mem::replace(&mut st.pressed, Hit::None);
            if hit != pressed {
                invalidate(st); // released somewhere else: cancel
                return LRESULT(0);
            }
            match hit {
                Hit::Close => {
                    hide_settings(st);
                    return LRESULT(0);
                }
                Hit::SearchClear => {
                    st.search.clear();
                    search_changed(st);
                }
                Hit::Nav(i) => {
                    if let Some(&(sec, _)) = SECTIONS.get(i) {
                        select_section(st, sec);
                        st.focus = Focus::Nav;
                    }
                }
                Hit::Row(i) | Hit::Control(i) => {
                    let whole_row = st.row_rects.get(i).is_some_and(|r| {
                        matches!(
                            r.control,
                            RowControl::Toggle { .. } | RowControl::Cycle { .. }
                        )
                    });
                    if whole_row || matches!(hit, Hit::Control(_)) {
                        activate_row(st, i, false);
                    }
                }
                _ => {}
            }
            invalidate(st);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            // Capture lost mid-drag (Alt+Tab, another window): finish cleanly.
            if HWND(lparam.0 as _) != hwnd {
                if st.slider_drag.take().is_some() {
                    commit_settings(st);
                }
                st.thumb_drag = None;
                st.text_drag = false;
                st.pressed = Hit::None;
                invalidate(st);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (px, py) = mouse_pt(hwnd, lparam);
            if !st.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                st.tracking_mouse = true;
            }
            if st.dropdown.is_some() {
                let h = dropdown_hit(st, px, py);
                if let Some(ref mut dd) = st.dropdown {
                    if h.is_some() && dd.hover != h {
                        dd.hover = h;
                        invalidate(st);
                    }
                }
                return LRESULT(0);
            }
            if let Some((id, track)) = st.slider_drag.clone() {
                let f = ((px - track.x) / track.width.max(1.0)).clamp(0.0, 1.0);
                st.dry_run = true;
                apply_row_click(st, &id, Some(f));
                st.dry_run = false;
                invalidate(st);
                return LRESULT(0);
            }
            if let Some(off) = st.thumb_drag {
                let tr = st.scroll_track;
                let travel = (tr.height - st.scroll_thumb.height).max(1.0);
                let f = ((py - off - tr.y) / travel).clamp(0.0, 1.0);
                jump_scroll(st, f * st.max_scroll);
                invalidate(st);
                return LRESULT(0);
            }
            if st.text_drag {
                let c = caret_from_x(st, px);
                if c != st.caret {
                    st.caret = c;
                    invalidate(st);
                }
                return LRESULT(0);
            }
            let h = hit_test(st, px, py);
            if h != st.hover {
                st.hover = h;
                invalidate(st);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            st.tracking_mouse = false;
            if st.hover != Hit::None {
                st.hover = Hit::None;
                invalidate(st);
            }
            LRESULT(0)
        }
        WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == 1 => {
            // HTCLIENT: I-beam over text inputs.
            let text = st.text_drag
                || matches!(st.hover, Hit::SearchBox)
                || matches!(st.hover, Hit::Control(i) if row_is_text(st, i));
            if text && st.dropdown.is_none() {
                if let Ok(c) = LoadCursorW(None, IDC_IBEAM) {
                    SetCursor(c);
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TIMER if wparam.0 == SCROLL_TIMER_ID => {
            let now = std::time::Instant::now();
            let dt = (now - st.scroll_tick).as_secs_f32().clamp(0.001, 0.05);
            st.scroll_tick = now;
            let d = st.scroll_target - st.scroll_y;
            if d.abs() < 0.5 {
                st.scroll_y = st.scroll_target;
                stop_scroll_anim(st);
            } else {
                st.scroll_y += d * (1.0 - (-dt * 16.0).exp());
            }
            invalidate(st);
            LRESULT(0)
        }
        WM_MOUSEWHEEL if st.dropdown.is_some() => {
            let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
            if let Some(ref mut dd) = st.dropdown {
                let max = dd.items.len().saturating_sub(DROP_MAX_ROWS) as i32;
                let steps = (delta * 3.0).round() as i32;
                dd.scroll = (dd.scroll as i32 - steps).clamp(0, max) as usize;
            }
            invalidate(st);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
            if st.max_scroll > 0.0 {
                st.hover = Hit::None;
                scroll_to(st, st.scroll_target - delta * 80.0);
            }
            LRESULT(0)
        }
        WM_KEYDOWN if st.dropdown.is_some() => {
            let vk = wparam.0 as u16;
            st.swallow_char = false;
            if vk == VK_ESCAPE.0 || vk == VK_TAB.0 {
                st.dropdown = None;
            } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                st.swallow_char = vk == VK_SPACE.0;
                let h = st.dropdown.as_ref().and_then(|d| d.hover);
                if let Some(i) = h {
                    pick_dropdown(st, i);
                }
            } else if let Some(ref mut dd) = st.dropdown {
                let n = dd.items.len();
                let cur = dd.hover.unwrap_or(dd.current);
                let next = if vk == VK_DOWN.0 {
                    Some((cur + 1).min(n - 1))
                } else if vk == VK_UP.0 {
                    Some(cur.saturating_sub(1))
                } else if vk == VK_HOME.0 {
                    Some(0)
                } else if vk == VK_END.0 {
                    Some(n - 1)
                } else {
                    None
                };
                if let Some(next) = next {
                    dd.hover = Some(next);
                    if next < dd.scroll {
                        dd.scroll = next;
                    } else if next >= dd.scroll + DROP_MAX_ROWS {
                        dd.scroll = next + 1 - DROP_MAX_ROWS;
                    }
                }
            }
            invalidate(st);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl = key_down(VK_CONTROL.0);
            let shift = key_down(VK_SHIFT.0);
            st.swallow_char = false;
            if st.editing.is_some() {
                let handled = edit_key(st, vk, ctrl, shift);
                st.focus_visible = vk == VK_TAB.0 || vk == VK_RETURN.0 || vk == VK_ESCAPE.0;
                invalidate(st);
                if handled {
                    return LRESULT(0);
                }
            }
            main_key(st, vk, ctrl, shift);
            LRESULT(0)
        }
        WM_CHAR => {
            if std::mem::take(&mut st.swallow_char) {
                return LRESULT(0);
            }
            let ch = char::from_u32(wparam.0 as u32).unwrap_or('\0');
            if st.dropdown.is_some() {
                // Type-to-jump in long lists (fonts).
                let ch = ch.to_ascii_lowercase();
                if ch.is_alphanumeric() {
                    if let Some(ref mut dd) = st.dropdown {
                        if let Some(i) = dd
                            .items
                            .iter()
                            .position(|it| it.label.to_lowercase().starts_with(ch))
                        {
                            dd.hover = Some(i);
                            dd.scroll = i.min(dd.items.len().saturating_sub(DROP_MAX_ROWS));
                        }
                    }
                    invalidate(st);
                }
                return LRESULT(0);
            }
            if ch.is_control() {
                return LRESULT(0);
            }
            if st.editing.is_some() {
                let mut b = [0u8; 4];
                insert_text(st, ch.encode_utf8(&mut b));
                invalidate(st);
                return LRESULT(0);
            }
            // Typing anywhere searches.
            st.search.push(ch);
            st.focus_visible = false;
            search_changed(st);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint_settings(st);
            let _ = EndPaint(hwnd, &ps);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
