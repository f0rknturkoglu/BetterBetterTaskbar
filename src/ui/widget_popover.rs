//! Small detail cards that open above a dock widget (weather forecast, system history,
//! month calendar, drives). The Direct2D surface is created on first open and released
//! when the card closes, so an unused popover costs no GPU memory.

use crate::config::{AppSettings, Localization, SurfaceKind, TemperatureUnit};
use crate::hardware::quick_settings::{QuickSettingsAction, QuickSettingsService};
use crate::hardware::stats::{HardwareSnapshot, StorageDriveInfo};
use crate::hardware::weather::{WeatherService, WeatherSnapshot};
use crate::hardware::{AiQuotaInfo, WirelessDeviceBattery};
use crate::layout::RectF;
use crate::platform::backdrop::{apply_window_backdrop, BackdropKind, CornerKind};
use crate::platform::monitors::MonitorInfoData;
use crate::productivity::{CalendarEvent, NoteItem};
use crate::render::engine::{d2d_color, RenderContext, TextAlign, TextWeight, WindowTarget};
use crate::render::primitives::{
    draw_button_bg, draw_flyout_surface, draw_glyph, draw_ring_meter, draw_slider,
    slider_thumb_color, GlyphKind,
};
use crate::theme::{ColorRgba, ThemeTokens};
use crate::ui::dock_window::DockAction;
use crate::ui::window_base::{
    anchor_flyout_rect, create_popup_window, draw_text, force_foreground, hide_window,
    register_class, show_window_topmost, window_scale,
};
use chrono::{Datelike, Local, NaiveDate, Timelike, Utc};
use std::sync::mpsc::Sender;
use std::time::Instant;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ValidateRect, PAINTSTRUCT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetWindowLongPtrW, SetWindowLongPtrW, CREATESTRUCTW, GWLP_USERDATA,
    WM_ACTIVATE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT,
};

const POPOVER_CLASS: &str = "BBTaskbar_WidgetPopover";
const PAD: f32 = 16.0;
/// Wireless battery grid (macOS Batteries widget style).
const BATTERY_COLS: usize = 4;
const BATTERY_CELL_H: f32 = 104.0;

#[derive(Clone)]
pub enum PopoverContent {
    Weather {
        snap: Option<WeatherSnapshot>,
        unit: TemperatureUnit,
    },
    System {
        hw: HardwareSnapshot,
    },
    Clock {
        world: Vec<(String, i32)>,
        h24: bool,
    },
    Storage {
        drives: Vec<StorageDriveInfo>,
    },
    Todos {
        items: Vec<crate::productivity::todos::TodoItem>,
    },
    QuickSettings {
        night_light_on: bool,
        dnd_on: bool,
        wifi_on: bool,
        bt_on: bool,
        brightness_pct: u32,
        master_volume: f32,
        master_muted: bool,
        battery_pct: Option<u8>,
        battery_charging: bool,
        /// Battery readings, shown next to paired Bluetooth devices.
        wireless: Vec<crate::hardware::wireless_battery::WirelessDeviceBattery>,
    },
    Notes {
        items: Vec<NoteItem>,
    },
    ScreenTime {
        total_formatted: String,
        top_apps: Vec<(String, u64)>,
    },
    Calendar {
        events: Vec<CalendarEvent>,
    },
    BluetoothBattery {
        devices: Vec<WirelessDeviceBattery>,
    },
    AiLimits {
        quotas: Vec<AiQuotaInfo>,
    },
    PowerToys {
        installed: bool,
    },
    CustomScript {
        label: String,
        command: String,
        interval_secs: u64,
        output: crate::widgets::CustomScriptOutput,
    },
}

const TODO_ROW_H: f32 = 36.0;
const TODO_MAX_ROWS: usize = 10;

impl PopoverContent {
    fn size(&self) -> (f32, f32) {
        match self {
            PopoverContent::Weather { .. } => (340.0, 330.0),
            PopoverContent::System { .. } => (360.0, 330.0),
            PopoverContent::Clock { world, .. } => {
                // Header + weekday row + the month's actual week rows + world clocks +
                // footer, so the clocks never run into the buttons.
                let world_h = if world.is_empty() {
                    0.0
                } else {
                    10.0 + world.len().min(4) as f32 * 26.0
                };
                (320.0, 122.0 + month_rows() as f32 * 32.0 + world_h + 70.0)
            }
            PopoverContent::Storage { drives } => {
                (380.0, 110.0 + drives.len().clamp(1, 6) as f32 * 66.0)
            }
            PopoverContent::Todos { items } => {
                let rows = items.len().clamp(1, TODO_MAX_ROWS) as f32;
                (340.0, 66.0 + rows * TODO_ROW_H + TODO_ROW_H + 70.0)
            }
            PopoverContent::QuickSettings { .. } => (360.0, 356.0),
            PopoverContent::Notes { items } => {
                let rows = items.len().clamp(1, 8) as f32;
                (340.0, 66.0 + rows * TODO_ROW_H + TODO_ROW_H + 64.0)
            }
            PopoverContent::ScreenTime { top_apps, .. } => {
                let rows = top_apps.len().clamp(1, 6) as f32;
                (340.0, 96.0 + rows * 32.0 + 58.0)
            }
            PopoverContent::Calendar { events } => {
                let rows = events.len().clamp(1, 6) as f32;
                (350.0, 86.0 + rows * 44.0 + 58.0)
            }
            PopoverContent::BluetoothBattery { devices } => {
                // Grid of battery rings, up to four per row (two rows max).
                let rows = devices.len().clamp(1, 8).div_ceil(BATTERY_COLS) as f32;
                (340.0, 52.0 + rows * BATTERY_CELL_H + 58.0)
            }
            PopoverContent::AiLimits { quotas } => {
                let rows = quotas
                    .iter()
                    .filter(|q| q.configured)
                    .count()
                    .max(quotas.len().min(6))
                    .clamp(1, 8) as f32;
                (360.0, 86.0 + rows * 42.0 + 58.0)
            }
            PopoverContent::PowerToys { .. } => (340.0, 276.0),
            PopoverContent::CustomScript { .. } => (360.0, 250.0),
        }
    }
}

struct PopoverState {
    hwnd: HWND,
    widget_id: String,
    content: Option<PopoverContent>,
    tokens: ThemeTokens,
    settings: AppSettings,
    loc: Localization,
    target: Option<WindowTarget>,
    ctx: RenderContext,
    visible: bool,
    closed_at: Option<(Instant, String)>,
    hover: Option<(f32, f32)>,
    /// Footer buttons: (label, action) with their rects from the last paint.
    buttons: Vec<(String, String, RectF)>,
    tx: Sender<DockAction>,
    anchor: RectF,
    monitors: Vec<MonitorInfoData>,
    /// Reminder rows from the last paint: (id, row rect, delete rect).
    todo_rows: Vec<(u64, RectF, RectF)>,
    add_rect: RectF,
    /// Text of the reminder being typed ("New reminder" row).
    adding: Option<String>,
    qs_brightness_rect: RectF,
    qs_volume_rect: RectF,
    qs_mute_rect: RectF,
    qs_dragging: Option<u8>,
    /// Quick Settings page: QS_MAIN tiles, QS_WIFI network list, QS_BT device list.
    qs_page: u8,
    qs_wifi: Vec<crate::hardware::wifi::WifiNetwork>,
    qs_bt: Vec<crate::hardware::bluetooth_devices::BtDevice>,
    /// List rows from the last paint (index = position in qs_wifi / qs_bt).
    qs_rows: Vec<RectF>,
    qs_back: RectF,
    /// "Connecting to …" while a background connect / disconnect runs.
    qs_status: Option<String>,
}

const QS_MAIN: u8 = 0;
const QS_WIFI: u8 = 1;
const QS_BT: u8 = 2;
const QS_ROW_H: f32 = 46.0;
const QS_MAX_ROWS: usize = 7;
/// Posted by background Wi-Fi / Bluetooth work when the lists should be re-read.
const WM_APP_QS_REFRESH: u32 = 0x8000 + 120;
const TIMER_QS_RESCAN: usize = 0x51;

/// Window size for the current content (Quick Settings subpages size to their list).
fn popover_size(st: &PopoverState) -> (f32, f32) {
    match (&st.content, st.qs_page) {
        (Some(PopoverContent::QuickSettings { .. }), QS_WIFI) => {
            let rows = st.qs_wifi.len().clamp(1, QS_MAX_ROWS) as f32;
            (360.0, 50.0 + rows * QS_ROW_H + 64.0)
        }
        (Some(PopoverContent::QuickSettings { .. }), QS_BT) => {
            let rows = st.qs_bt.len().clamp(1, QS_MAX_ROWS) as f32;
            (360.0, 50.0 + rows * QS_ROW_H + 64.0)
        }
        (Some(c), _) => c.size(),
        (None, _) => (320.0, 300.0),
    }
}

/// Re-applies the window size / position after the content or page changed.
fn relayout(st: &mut PopoverState) {
    let (w, h) = popover_size(st);
    let rect = anchor_flyout_rect(st.anchor, &st.monitors, st.settings.edge, w, h);
    if let Some(ref mut t) = st.target {
        t.resize(w as u32, h as u32);
    }
    show_window_topmost(st.hwnd, rect, false);
    unsafe {
        let _ = InvalidateRect(st.hwnd, None, false);
    }
}

fn reload_qs_lists(st: &mut PopoverState) {
    match st.qs_page {
        QS_WIFI => st.qs_wifi = crate::hardware::wifi::list(),
        QS_BT => st.qs_bt = crate::hardware::bluetooth_devices::list_paired(),
        _ => {}
    }
}

fn set_qs_page(st: &mut PopoverState, page: u8) {
    st.qs_page = page;
    st.qs_status = None;
    st.hover = None;
    reload_qs_lists(st);
    if page == QS_WIFI {
        // Show the cached list now; a fresh scan lands a couple of seconds later.
        crate::hardware::wifi::scan();
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetTimer(st.hwnd, TIMER_QS_RESCAN, 2500, None);
        }
    }
    relayout(st);
}

/// Runs `work` off the UI thread, then asks the popover to re-read its lists.
fn qs_background(st: &PopoverState, work: impl FnOnce() + Send + 'static) {
    let h = st.hwnd.0 as isize;
    let _ = std::thread::Builder::new()
        .name("bt-qs-connect".into())
        .spawn(move || {
            work();
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    HWND(h as *mut core::ffi::c_void),
                    WM_APP_QS_REFRESH,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
}

/// Click on a network / device row.
fn qs_row_click(st: &mut PopoverState, idx: usize) {
    let loc = st.loc.clone();
    if st.qs_page == QS_WIFI {
        let Some(net) = st.qs_wifi.get(idx).cloned() else {
            return;
        };
        if net.connected {
            st.qs_status = Some(loc.get_or("QsDisconnecting", "Disconnecting…").to_string());
            qs_background(st, move || {
                crate::hardware::wifi::disconnect(&net);
                std::thread::sleep(std::time::Duration::from_millis(1200));
            });
        } else if net.has_profile() {
            st.qs_status = Some(format!(
                "{} {}…",
                loc.get_or("QsConnectingTo", "Connecting to"),
                net.ssid
            ));
            qs_background(st, move || {
                crate::hardware::wifi::connect(&net);
                // Association + DHCP finish asynchronously; re-read once it settled.
                std::thread::sleep(std::time::Duration::from_millis(3500));
            });
        } else {
            // New network: the Windows panel handles the password prompt.
            crate::platform::shell::open_url("ms-availablenetworks:");
            close(st);
            return;
        }
    } else if st.qs_page == QS_BT {
        let Some(dev) = st.qs_bt.get(idx).cloned() else {
            return;
        };
        if dev.is_audio {
            let word = if dev.connected {
                loc.get_or("QsDisconnecting", "Disconnecting…").to_string()
            } else {
                format!(
                    "{} {}…",
                    loc.get_or("QsConnectingTo", "Connecting to"),
                    dev.name
                )
            };
            st.qs_status = Some(word);
            let (addr, connect) = (dev.address, !dev.connected);
            qs_background(st, move || {
                crate::hardware::bluetooth_devices::set_audio_connected(addr, connect);
                std::thread::sleep(std::time::Duration::from_millis(1500));
            });
        } else {
            crate::platform::shell::open_url("ms-settings:bluetooth");
            close(st);
            return;
        }
    }
    unsafe {
        let _ = InvalidateRect(st.hwnd, None, false);
    }
}

pub struct WidgetPopover {
    pub hwnd: HWND,
    state: Box<PopoverState>,
}

impl WidgetPopover {
    pub fn new(
        settings: &AppSettings,
        tokens: &ThemeTokens,
        tx: Sender<DockAction>,
    ) -> Option<Self> {
        register_class(POPOVER_CLASS, Some(wnd_proc));
        let ctx = RenderContext::new().ok()?;
        let mut state = Box::new(PopoverState {
            hwnd: HWND::default(),
            widget_id: String::new(),
            content: None,
            tokens: tokens.clone(),
            settings: settings.clone(),
            loc: Localization::new(&settings.language),
            target: None,
            ctx,
            visible: false,
            closed_at: None,
            hover: None,
            buttons: Vec::new(),
            tx,
            anchor: RectF::default(),
            monitors: Vec::new(),
            todo_rows: Vec::new(),
            add_rect: RectF::default(),
            adding: None,
            qs_brightness_rect: RectF::default(),
            qs_volume_rect: RectF::default(),
            qs_mute_rect: RectF::default(),
            qs_dragging: None,
            qs_page: QS_MAIN,
            qs_wifi: Vec::new(),
            qs_bt: Vec::new(),
            qs_rows: Vec::new(),
            qs_back: RectF::default(),
            qs_status: None,
        });
        let ptr = (&mut *state as *mut PopoverState) as isize;
        let hwnd = create_popup_window(
            POPOVER_CLASS,
            "BBTaskbar Widget",
            RectF::new(-4000.0, -4000.0, 320.0, 300.0),
            false,
            false,
            ptr,
        )?;
        state.hwnd = hwnd;
        state.target = state.ctx.create_hwnd_target(hwnd, 320, 300);
        Some(Self { hwnd, state })
    }

    /// True when open for `id`, or closed a moment ago by the click now toggling it.
    pub fn is_shown_for(&self, id: &str) -> bool {
        (self.state.visible && self.state.widget_id == id)
            || self
                .state
                .closed_at
                .as_ref()
                .is_some_and(|(t, w)| w == id && t.elapsed().as_millis() < 400)
    }

    pub fn open(
        &mut self,
        id: &str,
        content: PopoverContent,
        anchor: RectF,
        monitors: &[MonitorInfoData],
        settings: &AppSettings,
        tokens: &ThemeTokens,
    ) {
        let st = &mut *self.state;
        st.widget_id = id.to_string();
        st.settings = settings.clone();
        st.loc.set_language(&settings.language);
        st.tokens = tokens.clone();
        st.hover = None;
        st.anchor = anchor;
        st.monitors = monitors.to_vec();
        st.adding = None;
        st.qs_page = QS_MAIN;
        st.qs_status = None;
        if matches!(content, PopoverContent::QuickSettings { .. }) {
            // For the tile subtitles (current network, connected device).
            st.qs_wifi = crate::hardware::wifi::list();
            st.qs_bt = crate::hardware::bluetooth_devices::list_paired();
        }
        st.content = Some(content);
        let (w, h) = popover_size(st);
        let rect = anchor_flyout_rect(anchor, monitors, settings.edge, w, h);
        if let Some(ref mut t) = st.target {
            t.resize(w as u32, h as u32);
        }
        apply_window_backdrop(
            self.hwnd,
            BackdropKind::Acrylic,
            tokens.is_dark,
            CornerKind::Round,
        );
        show_window_topmost(self.hwnd, rect, true);
        force_foreground(self.hwnd);
        st.visible = true;
        crate::ui::window_base::light_dismiss_watch(self.hwnd, Some(anchor));
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    /// Refreshes live data (e.g. system stats) while open.
    pub fn update(&mut self, content: PopoverContent) {
        if self.state.visible {
            if self.state.qs_dragging.is_some()
                && matches!(content, PopoverContent::QuickSettings { .. })
            {
                return;
            }
            let old = Some(popover_size(&self.state));
            self.state.content = Some(content);
            let (w, h) = popover_size(&self.state);
            if old != Some((w, h)) {
                let st = &mut *self.state;
                let rect = anchor_flyout_rect(st.anchor, &st.monitors, st.settings.edge, w, h);
                if let Some(ref mut t) = st.target {
                    t.resize(w as u32, h as u32);
                }
                show_window_topmost(self.hwnd, rect, false);
            }
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn open_widget(&self) -> Option<&str> {
        self.state.visible.then_some(self.state.widget_id.as_str())
    }

    pub fn hide(&mut self) {
        close(&mut self.state);
    }
}

fn close(st: &mut PopoverState) {
    if st.visible {
        st.visible = false;
        st.closed_at = Some((Instant::now(), st.widget_id.clone()));
        crate::ui::window_base::light_dismiss_unwatch(st.hwnd);
        hide_window(st.hwnd);
        if let Some(t) = st.target.as_mut() {
            t.release();
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PopoverState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;
    match msg {
        m if (m == WM_ACTIVATE && (wparam.0 & 0xFFFF) == 0)
            || m == crate::ui::window_base::WM_APP_LIGHT_DISMISS =>
        {
            close(st);
            LRESULT(0)
        }
        WM_KEYDOWN if st.adding.is_some() => {
            let ctrl = (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) as u16
                & 0x8000)
                != 0;
            match wparam.0 {
                0x1B => st.adding = None,
                0x0D => {
                    // Enter adds and keeps the row open for the next one (like Reminders).
                    let text = st.adding.replace(String::new()).unwrap_or_default();
                    if !text.trim().is_empty() {
                        let cmd = if matches!(st.content, Some(PopoverContent::Notes { .. })) {
                            "note_add"
                        } else {
                            "todo_add"
                        };
                        let _ = st
                            .tx
                            .send(DockAction::SettingCommand(format!("{cmd}:{}", text.trim())));
                    }
                }
                0x08 => {
                    if let Some(ref mut b) = st.adding {
                        if ctrl {
                            b.clear();
                        } else {
                            b.pop();
                        }
                    }
                }
                0x56 if ctrl => {
                    let clip = crate::platform::shell::read_clipboard_preview(300);
                    if let Some(ref mut b) = st.adding {
                        b.push_str(clip.trim());
                    }
                }
                _ => {}
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == 0x1B => {
            close(st);
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_CHAR => {
            let ch = char::from_u32(wparam.0 as u32).unwrap_or('\0');
            let is_editable = matches!(
                st.content,
                Some(PopoverContent::Todos { .. } | PopoverContent::Notes { .. })
            );
            if is_editable && !ch.is_control() {
                // Typing anywhere on the card starts a new item.
                st.adding.get_or_insert_with(String::new).push(ch);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let sc = window_scale(hwnd);
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            st.hover = Some((px, py));
            if let Some(which) = st.qs_dragging {
                let r = if which == 0 {
                    st.qs_brightness_rect
                } else {
                    st.qs_volume_rect
                };
                let frac = ((px - (r.x + 8.0)) / (r.width - 16.0).max(1.0)).clamp(0.0, 1.0);
                let pct = (frac * 100.0).round() as u32;
                if let Some(PopoverContent::QuickSettings {
                    brightness_pct,
                    master_volume,
                    ..
                }) = st.content.as_mut()
                {
                    if which == 0 {
                        *brightness_pct = pct;
                        let _ = st
                            .tx
                            .send(DockAction::SettingCommand(format!("brightness_set:{pct}")));
                    } else {
                        *master_volume = frac;
                        let _ = st
                            .tx
                            .send(DockAction::SettingCommand(format!("volume_set:{pct}")));
                    }
                }
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let sc = window_scale(hwnd);
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            if matches!(st.content, Some(PopoverContent::QuickSettings { .. })) {
                if st.qs_mute_rect.contains(px, py) {
                    let _ = st.tx.send(DockAction::SettingCommand("volume_mute".into()));
                    return LRESULT(0);
                }
                for (which, r) in [(0u8, st.qs_brightness_rect), (1u8, st.qs_volume_rect)] {
                    if r.contains(px, py) {
                        st.qs_dragging = Some(which);
                        SetCapture(hwnd);
                        let frac = ((px - (r.x + 8.0)) / (r.width - 16.0).max(1.0)).clamp(0.0, 1.0);
                        let pct = (frac * 100.0).round() as u32;
                        if let Some(PopoverContent::QuickSettings {
                            brightness_pct,
                            master_volume,
                            ..
                        }) = st.content.as_mut()
                        {
                            if which == 0 {
                                *brightness_pct = pct;
                                let _ = st.tx.send(DockAction::SettingCommand(format!(
                                    "brightness_set:{pct}"
                                )));
                            } else {
                                *master_volume = frac;
                                let _ = st
                                    .tx
                                    .send(DockAction::SettingCommand(format!("volume_set:{pct}")));
                            }
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                        return LRESULT(0);
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if st.qs_dragging.take().is_some() {
                let _ = ReleaseCapture();
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
            let sc = window_scale(hwnd);
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            if matches!(st.content, Some(PopoverContent::QuickSettings { .. }))
                && st.qs_page != QS_MAIN
            {
                if st.qs_back.contains(px, py) {
                    set_qs_page(st, QS_MAIN);
                    return LRESULT(0);
                }
                if let Some(i) = st.qs_rows.iter().position(|r| r.contains(px, py)) {
                    qs_row_click(st, i);
                    return LRESULT(0);
                }
            }
            let is_todos = matches!(st.content, Some(PopoverContent::Todos { .. }));
            let is_notes = matches!(st.content, Some(PopoverContent::Notes { .. }));
            if is_todos || is_notes {
                if let Some(&(id, _, del)) =
                    st.todo_rows.iter().find(|(_, r, _)| r.contains(px, py))
                {
                    let cmd = if is_notes {
                        if del.contains(px, py) {
                            "note_remove"
                        } else {
                            ""
                        }
                    } else if del.contains(px, py) {
                        "todo_remove"
                    } else {
                        "todo_toggle"
                    };
                    if !cmd.is_empty() {
                        let _ = st
                            .tx
                            .send(DockAction::SettingCommand(format!("{cmd}:{id}")));
                    }
                    return LRESULT(0);
                }
                if st.add_rect.contains(px, py) {
                    st.adding.get_or_insert_with(String::new);
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
                if let Some(text) = st.adding.take() {
                    if !text.trim().is_empty() {
                        let cmd = if is_notes { "note_add" } else { "todo_add" };
                        let _ = st
                            .tx
                            .send(DockAction::SettingCommand(format!("{cmd}:{}", text.trim())));
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            if let Some((_, action, _)) = st
                .buttons
                .iter()
                .find(|(_, _, r)| r.contains(px, py))
                .cloned()
            {
                // Wi-Fi / Bluetooth tiles open their list page (Windows 11 style).
                if action == "qsa_wifi" || action == "qsa_bt" {
                    set_qs_page(st, if action == "qsa_wifi" { QS_WIFI } else { QS_BT });
                    return LRESULT(0);
                }
                if action.starts_with("todo_")
                    || action.starts_with("note_")
                    || action.starts_with("qs_")
                {
                    let _ = st.tx.send(DockAction::SettingCommand(action));
                    return LRESULT(0);
                }
                run_action(st, &action);
            }
            LRESULT(0)
        }
        WM_APP_QS_REFRESH => {
            if st.visible {
                st.qs_status = None;
                reload_qs_lists(st);
                relayout(st);
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_TIMER if wparam.0 == TIMER_QS_RESCAN => {
            let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, TIMER_QS_RESCAN);
            if st.visible && st.qs_page == QS_WIFI {
                reload_qs_lists(st);
                relayout(st);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint(st);
            let _ = EndPaint(hwnd, &ps);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn run_action(st: &mut PopoverState, action: &str) {
    match action {
        "taskmgr" => crate::platform::shell::open_task_manager(),
        "seconds" => {
            let _ = st
                .tx
                .send(DockAction::ToggleWidgetInteraction("Clock".into()));
            return;
        }
        "qsa_wifi" => QuickSettingsService::trigger(QuickSettingsAction::Networks),
        "qsa_bt" => QuickSettingsService::trigger(QuickSettingsAction::Bluetooth),
        "qsa_cast" => QuickSettingsService::trigger(QuickSettingsAction::Cast),
        "qsa_airplane" => QuickSettingsService::trigger(QuickSettingsAction::AirplaneMode),
        "qsa_display" => QuickSettingsService::trigger(QuickSettingsAction::DisplaySettings),
        a if a.starts_with("ms-settings:")
            || a.starts_with("ms-availablenetworks:")
            || a.starts_with("http") =>
        {
            crate::platform::shell::open_url(a)
        }
        a if a.starts_with("settings:") || a.starts_with("pt:") || a.starts_with("cs:") => {
            let _ = st.tx.send(DockAction::SettingCommand(a.to_string()));
        }
        _ => {}
    }
    close(st);
}

/// Number of week rows the current month needs in a Monday-first grid.
fn month_rows() -> u32 {
    let now = Local::now();
    let first = NaiveDate::from_ymd_opt(now.year(), now.month(), 1).unwrap_or_default();
    let next = if now.month() == 12 {
        NaiveDate::from_ymd_opt(now.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(now.year(), now.month() + 1, 1)
    }
    .unwrap_or_default();
    let days = (next - first).num_days() as u32;
    (first.weekday().num_days_from_monday() + days).div_ceil(7)
}

fn temp(t: f32, unit: TemperatureUnit) -> String {
    WeatherService::format_temp_short(t, unit)
}

unsafe fn paint(st: &mut PopoverState) {
    let Some(ref mut target) = st.target else {
        return;
    };
    let Some(rt) = target.rt() else {
        return;
    };
    let sz = rt.GetSize();
    rt.BeginDraw();
    rt.Clear(Some(&d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.0))));
    let (top, bot, border, bt, vis) = st
        .tokens
        .resolve_surface_colors(&st.settings, SurfaceKind::Menu);
    if vis {
        draw_flyout_surface(
            &rt,
            sz.width,
            sz.height,
            top,
            bot,
            border,
            bt,
            Some(st.tokens.sheen_color),
        );
    }
    let font = st.tokens.interface_font.clone();
    let fg = st.tokens.text_primary;
    let fg2 = st.tokens.text_secondary;
    let accent = st.tokens.accent;
    let w = sz.width - PAD * 2.0;
    let loc = st.loc.clone();
    let mut buttons: Vec<(String, String)> = Vec::new();
    st.buttons.clear();

    macro_rules! text {
        ($t:expr, $r:expr, $size:expr, $weight:expr, $align:expr, $col:expr) => {
            draw_text(
                &mut st.ctx,
                &rt,
                $t,
                $r,
                &font,
                $size,
                $weight,
                $align,
                $col,
            )
        };
    }

    match st.content.clone() {
        Some(PopoverContent::Weather { snap, unit }) => {
            match snap {
                Some(s) => {
                    text!(
                        &s.city,
                        RectF::new(PAD, 12.0, w, 22.0),
                        13.0,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        fg2
                    );
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(PAD, 44.0, 44.0, 44.0),
                        GlyphKind::Weather,
                        accent,
                    );
                    text!(
                        &temp(s.temp_c, unit),
                        RectF::new(PAD + 56.0, 36.0, 130.0, 56.0),
                        40.0,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        fg
                    );
                    text!(
                        &s.condition_label,
                        RectF::new(PAD + 180.0, 40.0, w - 180.0, 22.0),
                        13.0,
                        TextWeight::SemiBold,
                        TextAlign::Trailing,
                        fg
                    );
                    text!(
                        &format!("Feels {}", temp(s.apparent_c, unit)),
                        RectF::new(PAD + 180.0, 62.0, w - 180.0, 20.0),
                        11.5,
                        TextWeight::Normal,
                        TextAlign::Trailing,
                        fg2
                    );
                    let rain = s
                        .precip_chance_now
                        .or_else(|| s.forecast.first().and_then(|d| d.precip_chance))
                        .map(|p| format!("   ·   Rain {p}%"))
                        .unwrap_or_default();
                    text!(
                        &format!(
                            "Humidity {}%   ·   Wind {:.0} km/h{rain}",
                            s.humidity, s.wind_kph
                        ),
                        RectF::new(PAD, 100.0, w, 20.0),
                        11.5,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        fg2
                    );
                    // 5-day forecast with min/max range bars.
                    let (lo, hi) = s.forecast.iter().fold((f32::MAX, f32::MIN), |(a, b), d| {
                        (a.min(d.temp_min_c), b.max(d.temp_max_c))
                    });
                    let span = (hi - lo).max(1.0);
                    let mut y = 132.0;
                    for d in s.forecast.iter().take(5) {
                        let day = NaiveDate::parse_from_str(&d.date, "%Y-%m-%d")
                            .map(|nd| nd.format("%a").to_string())
                            .unwrap_or_else(|_| d.date.clone());
                        text!(
                            &day,
                            RectF::new(PAD, y, 44.0, 28.0),
                            12.0,
                            TextWeight::SemiBold,
                            TextAlign::Leading,
                            fg
                        );
                        // Chance of rain (only when it is meaningful).
                        if let Some(p) = d.precip_chance.filter(|p| *p >= 10) {
                            let rain_col = ColorRgba::new(0.30, 0.60, 0.95, 1.0);
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(PAD + 44.0, y + 8.0, 11.0, 11.0),
                                GlyphKind::Drop,
                                rain_col,
                            );
                            text!(
                                &format!("{p}%"),
                                RectF::new(PAD + 57.0, y, 36.0, 28.0),
                                11.0,
                                TextWeight::Normal,
                                TextAlign::Leading,
                                rain_col
                            );
                        }
                        text!(
                            &temp(d.temp_min_c, unit),
                            RectF::new(PAD + 92.0, y, 34.0, 28.0),
                            12.0,
                            TextWeight::Normal,
                            TextAlign::Trailing,
                            fg2
                        );
                        let bx = PAD + 134.0;
                        let bw = w - 134.0 - 48.0;
                        let x0 = bx + (d.temp_min_c - lo) / span * bw;
                        let x1 = bx + (d.temp_max_c - lo) / span * bw;
                        draw_button_bg(
                            &rt,
                            RectF::new(bx, y + 12.0, bw, 4.0),
                            fg2.with_alpha(0.18),
                            true,
                        );
                        draw_button_bg(
                            &rt,
                            RectF::new(x0, y + 12.0, (x1 - x0).max(4.0), 4.0),
                            accent,
                            true,
                        );
                        text!(
                            &temp(d.temp_max_c, unit),
                            RectF::new(bx + bw + 6.0, y, 42.0, 28.0),
                            12.0,
                            TextWeight::SemiBold,
                            TextAlign::Leading,
                            fg
                        );
                        y += 30.0;
                    }
                }
                None => {
                    text!(
                        "Weather is loading or the location was not found.",
                        RectF::new(PAD, 40.0, w, 60.0),
                        12.5,
                        TextWeight::Normal,
                        TextAlign::Center,
                        fg2
                    );
                }
            }
            buttons.push(("Change location…".into(), "settings:Widgets".into()));
        }
        Some(PopoverContent::System { hw }) => {
            text!(
                "System",
                RectF::new(PAD, 12.0, w, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let rows: Vec<(&str, String, f32, Vec<f32>)> = {
                let mut v = vec![
                    (
                        "CPU",
                        format!("{:.0}%", hw.cpu_percent),
                        hw.cpu_percent,
                        hw.cpu_history.clone(),
                    ),
                    (
                        "Memory",
                        format!("{:.1} / {:.0} GB", hw.ram_used_gb, hw.ram_total_gb),
                        hw.ram_percent,
                        hw.ram_history.clone(),
                    ),
                ];
                if let Some(g) = hw.gpu_percent {
                    let t = hw
                        .gpu_temp_c
                        .map(|t| format!(" · {t:.0}°C"))
                        .unwrap_or_default();
                    v.push(("GPU", format!("{g:.0}%{t}"), g, hw.gpu_history.clone()));
                }
                v
            };
            let mut y = 42.0;
            for (label, value, pct, hist) in rows {
                text!(
                    label,
                    RectF::new(PAD, y, 120.0, 20.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    &value,
                    RectF::new(PAD, y, w, 20.0),
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Trailing,
                    fg2
                );
                let graph = RectF::new(PAD, y + 24.0, w, 46.0);
                draw_button_bg(&rt, graph, fg2.with_alpha(0.08), false);
                let col = if pct >= 85.0 {
                    st.tokens.danger
                } else if pct >= 65.0 {
                    st.tokens.warning
                } else {
                    accent
                };
                draw_area_graph(
                    &rt,
                    &st.ctx,
                    RectF::new(
                        graph.x + 4.0,
                        graph.y + 4.0,
                        graph.width - 8.0,
                        graph.height - 8.0,
                    ),
                    &hist,
                    col,
                );
                y += 82.0;
            }
            buttons.push(("Task Manager".into(), "taskmgr".into()));
        }
        Some(PopoverContent::Clock { world, h24 }) => {
            let now = Local::now();
            text!(
                &now.format("%A").to_string(),
                RectF::new(PAD, 12.0, w, 18.0),
                12.0,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2
            );
            text!(
                &now.format(if h24 { "%H:%M" } else { "%I:%M %p" })
                    .to_string(),
                RectF::new(PAD, 28.0, w, 40.0),
                30.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg
            );
            text!(
                &now.format("%d %B %Y").to_string(),
                RectF::new(PAD, 68.0, w, 20.0),
                12.5,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2
            );
            // Month grid, Monday first.
            let first = NaiveDate::from_ymd_opt(now.year(), now.month(), 1).unwrap_or_default();
            let next = if now.month() == 12 {
                NaiveDate::from_ymd_opt(now.year() + 1, 1, 1)
            } else {
                NaiveDate::from_ymd_opt(now.year(), now.month() + 1, 1)
            }
            .unwrap_or_default();
            let days = (next - first).num_days() as u32;
            let offset = first.weekday().num_days_from_monday();
            let cell = w / 7.0;
            let gy = 98.0;
            for (i, d) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
                .iter()
                .enumerate()
            {
                text!(
                    d,
                    RectF::new(PAD + i as f32 * cell, gy, cell, 20.0),
                    10.5,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    fg2
                );
            }
            for day in 1..=days {
                let idx = offset + day - 1;
                let (col, row) = ((idx % 7) as f32, (idx / 7) as f32);
                let r = RectF::new(PAD + col * cell, gy + 24.0 + row * 32.0, cell, 30.0);
                let today = day == now.day();
                if today {
                    let c = RectF::new(r.x + (cell - 28.0) * 0.5, r.y + 1.0, 28.0, 28.0);
                    draw_button_bg(&rt, c, accent, true);
                }
                text!(
                    &day.to_string(),
                    r,
                    12.0,
                    if today {
                        TextWeight::SemiBold
                    } else {
                        TextWeight::Normal
                    },
                    TextAlign::Center,
                    if today {
                        ColorRgba::new(1.0, 1.0, 1.0, 1.0)
                    } else {
                        fg
                    }
                );
            }
            if !world.is_empty() {
                let mut y = gy + 24.0 + month_rows() as f32 * 32.0 + 10.0;
                let utc = Utc::now();
                for (city, off) in world.iter().take(4) {
                    let h = ((utc.hour() as i32 + off).rem_euclid(24)) as u32;
                    text!(
                        city,
                        RectF::new(PAD, y, w - 80.0, 24.0),
                        12.0,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        fg
                    );
                    text!(
                        &format!("{:02}:{:02}", h, utc.minute()),
                        RectF::new(PAD, y, w, 24.0),
                        12.0,
                        TextWeight::SemiBold,
                        TextAlign::Trailing,
                        fg
                    );
                    y += 26.0;
                }
            }
            buttons.push(("Show seconds".into(), "seconds".into()));
            buttons.push((
                "Date & time settings".into(),
                "ms-settings:dateandtime".into(),
            ));
        }
        Some(PopoverContent::Storage { drives }) => {
            text!(
                "Storage",
                RectF::new(PAD, 12.0, w, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let mut y = 44.0;
            if drives.is_empty() {
                text!(
                    "No drives found",
                    RectF::new(PAD, y, w, 24.0),
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Center,
                    fg2
                );
            }
            for d in drives.iter().take(6) {
                let glyph = if d.kind.starts_with("USB")
                    || d.kind.starts_with("Removable")
                    || d.kind == "SD card"
                {
                    GlyphKind::Usb
                } else {
                    GlyphKind::Disk
                };
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(PAD, y + 4.0, 20.0, 20.0),
                    glyph,
                    fg,
                );
                let title = if d.label.is_empty() {
                    format!("{}  Local Disk", d.letter)
                } else {
                    format!("{}  {}", d.letter, d.label)
                };
                text!(
                    &title,
                    RectF::new(PAD + 28.0, y, w - 160.0, 20.0),
                    12.5,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                let size = |gb: f64| {
                    if gb >= 1000.0 {
                        format!("{:.1} TB", gb / 1024.0)
                    } else {
                        format!("{gb:.0} GB")
                    }
                };
                text!(
                    &format!("{} free of {}", size(d.free_gb), size(d.total_gb)),
                    RectF::new(PAD, y, w, 20.0),
                    11.5,
                    TextWeight::Normal,
                    TextAlign::Trailing,
                    fg2
                );
                let mut parts: Vec<&str> = Vec::new();
                if !d.kind.is_empty() {
                    parts.push(&d.kind);
                }
                if !d.model.is_empty() {
                    parts.push(&d.model);
                }
                if !d.fs.is_empty() {
                    parts.push(&d.fs);
                }
                text!(
                    &parts.join("  ·  "),
                    RectF::new(PAD + 28.0, y + 20.0, w - 28.0, 18.0),
                    11.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
                let f = (d.used_percent / 100.0).clamp(0.0, 1.0);
                let col = if f >= 0.9 {
                    st.tokens.danger
                } else if f >= 0.75 {
                    st.tokens.warning
                } else {
                    accent
                };
                draw_button_bg(
                    &rt,
                    RectF::new(PAD + 28.0, y + 44.0, w - 28.0, 6.0),
                    fg2.with_alpha(0.18),
                    true,
                );
                draw_button_bg(
                    &rt,
                    RectF::new(PAD + 28.0, y + 44.0, ((w - 28.0) * f).max(6.0), 6.0),
                    col,
                    true,
                );
                y += 66.0;
            }
            buttons.push(("Storage settings".into(), "ms-settings:storagesense".into()));
        }
        Some(PopoverContent::Todos { items }) => {
            let open = items.iter().filter(|i| !i.done).count();
            let done = items.len() - open;
            // Reminders-style header: list title in the accent colour, open count big.
            text!(
                "Reminders",
                RectF::new(PAD, 12.0, w - 60.0, 28.0),
                20.0,
                TextWeight::Bold,
                TextAlign::Leading,
                accent
            );
            text!(
                &open.to_string(),
                RectF::new(PAD, 12.0, w, 28.0),
                20.0,
                TextWeight::Bold,
                TextAlign::Trailing,
                fg
            );
            let sub = if items.is_empty() {
                "Nothing to do".to_string()
            } else if done > 0 {
                format!("{open} open · {done} completed")
            } else {
                format!("{open} open")
            };
            text!(
                &sub,
                RectF::new(PAD, 40.0, w, 18.0),
                11.0,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2
            );

            let mut ordered: Vec<&crate::productivity::todos::TodoItem> =
                items.iter().filter(|i| !i.done).collect();
            ordered.extend(items.iter().filter(|i| i.done));
            st.todo_rows.clear();
            let mut y = 66.0;
            let hover = st.hover;
            let line = st.tokens.border_rim;
            for it in ordered.iter().take(TODO_MAX_ROWS) {
                let row = RectF::new(PAD - 8.0, y, w + 16.0, TODO_ROW_H);
                let hovered = hover.is_some_and(|(hx, hy)| row.contains(hx, hy));
                if hovered {
                    draw_button_bg(&rt, row, st.tokens.widget_card_hover, false);
                }
                let cx = PAD + 9.0;
                let cy = y + TODO_ROW_H / 2.0;
                let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: 8.5,
                    radiusY: 8.5,
                };
                if it.done {
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(accent), None) {
                        rt.FillEllipse(&ell, &br);
                        br.SetColor(&d2d_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0)));
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: cx - 4.0,
                                y: cy + 0.2,
                            },
                            D2D_POINT_2F {
                                x: cx - 1.2,
                                y: cy + 3.0,
                            },
                            &br,
                            1.8,
                            None,
                        );
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: cx - 1.2,
                                y: cy + 3.0,
                            },
                            D2D_POINT_2F {
                                x: cx + 4.2,
                                y: cy - 3.2,
                            },
                            &br,
                            1.8,
                            None,
                        );
                    }
                } else if let Ok(br) = rt.CreateSolidColorBrush(
                    &d2d_color(if hovered {
                        accent
                    } else {
                        fg2.with_alpha(0.75)
                    }),
                    None,
                ) {
                    rt.DrawEllipse(&ell, &br, 1.5, None);
                }
                let tx_rect = RectF::new(PAD + 28.0, y, w - 28.0 - 28.0, TODO_ROW_H);
                text!(
                    &it.text,
                    tx_rect,
                    13.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    if it.done { fg2 } else { fg }
                );
                if it.done {
                    let tw = st
                        .ctx
                        .measure_text(&it.text, &font, 13.0, TextWeight::Normal)
                        .min(tx_rect.width);
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(fg2.with_alpha(0.8)), None)
                    {
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: tx_rect.x,
                                y: cy + 0.5,
                            },
                            D2D_POINT_2F {
                                x: tx_rect.x + tw,
                                y: cy + 0.5,
                            },
                            &br,
                            1.0,
                            None,
                        );
                    }
                }
                let del = RectF::new(row.right() - 30.0, y + 6.0, 24.0, 24.0);
                if hovered {
                    let dh = hover.is_some_and(|(hx, hy)| del.contains(hx, hy));
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(if dh { st.tokens.danger } else { fg2 }),
                        None,
                    ) {
                        let (dx, dy) = (del.x + 12.0, del.y + 12.0);
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: dx - 4.0,
                                y: dy - 4.0,
                            },
                            D2D_POINT_2F {
                                x: dx + 4.0,
                                y: dy + 4.0,
                            },
                            &br,
                            1.5,
                            None,
                        );
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: dx + 4.0,
                                y: dy - 4.0,
                            },
                            D2D_POINT_2F {
                                x: dx - 4.0,
                                y: dy + 4.0,
                            },
                            &br,
                            1.5,
                            None,
                        );
                    }
                }
                if let Ok(br) =
                    rt.CreateSolidColorBrush(&d2d_color(line.with_alpha(line.a * 0.6)), None)
                {
                    rt.DrawLine(
                        D2D_POINT_2F {
                            x: tx_rect.x,
                            y: y + TODO_ROW_H - 0.5,
                        },
                        D2D_POINT_2F {
                            x: PAD + w,
                            y: y + TODO_ROW_H - 0.5,
                        },
                        &br,
                        1.0,
                        None,
                    );
                }
                st.todo_rows.push((it.id, row, del));
                y += TODO_ROW_H;
            }
            if items.len() > TODO_MAX_ROWS {
                text!(
                    &format!("+{} more", items.len() - TODO_MAX_ROWS),
                    RectF::new(PAD, y - TODO_ROW_H, w, TODO_ROW_H),
                    11.0,
                    TextWeight::Normal,
                    TextAlign::Trailing,
                    fg2
                );
            }
            if items.is_empty() {
                y += TODO_ROW_H;
            }
            // "New Reminder" row: click (or just start typing) to add.
            let add = RectF::new(PAD - 8.0, y, w + 16.0, TODO_ROW_H);
            st.add_rect = add;
            let cy = y + TODO_ROW_H / 2.0;
            match st.adding.clone() {
                Some(buf) => {
                    let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: PAD + 9.0,
                            y: cy,
                        },
                        radiusX: 8.5,
                        radiusY: 8.5,
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(fg2.with_alpha(0.5)), None)
                    {
                        rt.DrawEllipse(&ell, &br, 1.5, None);
                    }
                    let tr = RectF::new(PAD + 28.0, y, w - 28.0, TODO_ROW_H);
                    if buf.is_empty() {
                        text!(
                            "New reminder",
                            tr,
                            13.0,
                            TextWeight::Normal,
                            TextAlign::Leading,
                            fg2.with_alpha(0.7)
                        );
                    } else {
                        text!(&buf, tr, 13.0, TextWeight::Normal, TextAlign::Leading, fg);
                    }
                    let tw = if buf.is_empty() {
                        0.0
                    } else {
                        st.ctx
                            .measure_text(&buf, &font, 13.0, TextWeight::Normal)
                            .min(tr.width)
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(accent), None) {
                        let x = (tr.x + tw + 1.0).round() + 0.5;
                        rt.DrawLine(
                            D2D_POINT_2F { x, y: cy - 8.0 },
                            D2D_POINT_2F { x, y: cy + 8.0 },
                            &br,
                            1.5,
                            None,
                        );
                    }
                }
                None => {
                    let hovered = st.hover.is_some_and(|(hx, hy)| add.contains(hx, hy));
                    if hovered {
                        draw_button_bg(&rt, add, st.tokens.widget_card_hover, false);
                    }
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(accent), None) {
                        let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: PAD + 9.0,
                                y: cy,
                            },
                            radiusX: 9.0,
                            radiusY: 9.0,
                        };
                        rt.FillEllipse(&ell, &br);
                        br.SetColor(&d2d_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0)));
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: PAD + 5.0,
                                y: cy,
                            },
                            D2D_POINT_2F {
                                x: PAD + 13.0,
                                y: cy,
                            },
                            &br,
                            1.8,
                            None,
                        );
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: PAD + 9.0,
                                y: cy - 4.0,
                            },
                            D2D_POINT_2F {
                                x: PAD + 9.0,
                                y: cy + 4.0,
                            },
                            &br,
                            1.8,
                            None,
                        );
                    }
                    text!(
                        "New Reminder",
                        RectF::new(PAD + 28.0, y, w - 28.0, TODO_ROW_H),
                        13.0,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        accent
                    );
                }
            }
            if done > 0 {
                buttons.push(("Clear completed".into(), "todo_clear_done".into()));
            }
        }
        Some(PopoverContent::QuickSettings {
            night_light_on,
            dnd_on,
            wifi_on,
            bt_on,
            brightness_pct,
            master_volume,
            master_muted,
            battery_pct,
            battery_charging,
            wireless,
        }) => {
            if st.qs_page != QS_MAIN {
                let wifi_page = st.qs_page == QS_WIFI;
                // Header: back + title, status on the right while connecting.
                let back = RectF::new(PAD - 8.0, 8.0, 30.0, 30.0);
                st.qs_back = back;
                if st.hover.is_some_and(|(x, y)| back.contains(x, y)) {
                    draw_button_bg(&rt, back, st.tokens.widget_card_hover, true);
                }
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(back.x + 8.0, back.y + 8.0, 14.0, 14.0),
                    GlyphKind::ChevronLeft,
                    fg,
                );
                text!(
                    if wifi_page {
                        loc.get_or("Wifi", "Wi-Fi")
                    } else {
                        loc.get_or("Bluetooth", "Bluetooth")
                    },
                    RectF::new(PAD + 28.0, 10.0, w - 28.0, 26.0),
                    14.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                if let Some(s) = st.qs_status.clone() {
                    text!(
                        &s,
                        RectF::new(PAD + 110.0, 12.0, w - 110.0, 22.0),
                        11.0,
                        TextWeight::Normal,
                        TextAlign::Trailing,
                        accent
                    );
                }
                st.qs_rows.clear();
                let mut y = 48.0;
                // (title, subtitle, glyph, glyph alpha, secured, connected, hover hint)
                let rows: Vec<(String, String, GlyphKind, f32, bool, bool, &str)> = if wifi_page {
                    st.qs_wifi
                        .iter()
                        .take(QS_MAX_ROWS)
                        .map(|n| {
                            let sub = if n.connected {
                                loc.get_or("Connected", "Connected")
                            } else if n.has_profile() {
                                loc.get_or("QsSaved", "Saved")
                            } else if n.secured {
                                loc.get_or("QsSecured", "Secured")
                            } else {
                                loc.get_or("QsOpenNetwork", "Open")
                            };
                            let hint = if n.connected {
                                loc.get_or("QsDisconnect", "Disconnect")
                            } else {
                                loc.get_or("QsConnect", "Connect")
                            };
                            (
                                n.ssid.clone(),
                                format!("{sub} · {}%", n.signal),
                                GlyphKind::Wifi,
                                0.35 + 0.65 * (n.signal as f32 / 100.0),
                                n.secured,
                                n.connected,
                                hint,
                            )
                        })
                        .collect()
                } else {
                    st.qs_bt
                        .iter()
                        .take(QS_MAX_ROWS)
                        .map(|d| {
                            let low = d.name.to_lowercase();
                            let battery = wireless.iter().find(|b| {
                                let bl = b.name.to_lowercase();
                                !bl.is_empty() && (bl.contains(&low) || low.contains(&bl))
                            });
                            let mut sub = if d.connected {
                                loc.get_or("Connected", "Connected").to_string()
                            } else {
                                loc.get_or("QsPaired", "Paired").to_string()
                            };
                            if let Some(b) = battery {
                                sub = format!("{sub} · {}%", b.percent);
                            }
                            let hint = if !d.is_audio {
                                loc.get_or("Settings", "Settings")
                            } else if d.connected {
                                loc.get_or("QsDisconnect", "Disconnect")
                            } else {
                                loc.get_or("QsConnect", "Connect")
                            };
                            (
                                d.name.clone(),
                                sub,
                                crate::widgets::wireless_glyph(d.kind),
                                1.0,
                                false,
                                d.connected,
                                hint,
                            )
                        })
                        .collect()
                };
                if rows.is_empty() {
                    text!(
                        if wifi_page {
                            loc.get_or("QsNoWifi", "No Wi-Fi networks found")
                        } else {
                            loc.get_or("QsNoBt", "No paired Bluetooth devices")
                        },
                        RectF::new(PAD, y + 8.0, w, 24.0),
                        12.0,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        fg2
                    );
                }
                for (title, sub, gk, alpha, secured, connected, hint) in rows {
                    let r = RectF::new(PAD - 6.0, y, w + 12.0, QS_ROW_H - 4.0);
                    let hovered = st.hover.is_some_and(|(x, yy)| r.contains(x, yy));
                    let bg = if connected {
                        accent.with_alpha(if hovered { 0.22 } else { 0.14 })
                    } else if hovered {
                        st.tokens.widget_card_hover
                    } else {
                        ColorRgba::new(0.0, 0.0, 0.0, 0.0)
                    };
                    draw_button_bg(&rt, r, bg, false);
                    let icol = if connected { accent } else { fg };
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(r.x + 10.0, r.y + 11.0, 20.0, 20.0),
                        gk,
                        icol.with_alpha(alpha),
                    );
                    if secured {
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(r.x + 23.0, r.y + 23.0, 11.0, 11.0),
                            GlyphKind::LockClosed,
                            fg2,
                        );
                    }
                    let text_w = r.width - 48.0 - if hovered { 80.0 } else { 10.0 };
                    text!(
                        &title,
                        RectF::new(r.x + 42.0, r.y + 4.0, text_w, 20.0),
                        12.5,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        fg
                    );
                    text!(
                        &sub,
                        RectF::new(r.x + 42.0, r.y + 22.0, text_w, 16.0),
                        10.5,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        if connected { accent } else { fg2 }
                    );
                    if hovered {
                        text!(
                            hint,
                            RectF::new(r.right() - 92.0, r.y, 82.0, r.height),
                            11.0,
                            TextWeight::SemiBold,
                            TextAlign::Trailing,
                            accent
                        );
                    }
                    st.qs_rows.push(r);
                    y += QS_ROW_H;
                }
                if wifi_page {
                    buttons.push((
                        loc.get_or("QsOtherNetworks", "Other networks…").into(),
                        "ms-availablenetworks:".into(),
                    ));
                    buttons.push((
                        loc.get_or("QsWifiSettings", "Wi-Fi settings").into(),
                        "ms-settings:network-wifi".into(),
                    ));
                } else {
                    buttons.push((
                        loc.get_or("QsAddDevice", "Add device").into(),
                        "ms-settings:connecteddevices".into(),
                    ));
                    buttons.push((
                        loc.get_or("BtSettings", "Bluetooth & devices").into(),
                        "ms-settings:bluetooth".into(),
                    ));
                }
            } else {
                text!(
                    loc.get_or("QuickSettings", "Quick Settings"),
                    RectF::new(PAD, 12.0, w - 90.0, 24.0),
                    14.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                if let Some(bp) = battery_pct {
                    let bat_str = if battery_charging {
                        format!("{bp}% ⚡")
                    } else {
                        format!("{bp}%")
                    };
                    text!(
                        &bat_str,
                        RectF::new(PAD, 14.0, w, 20.0),
                        11.5,
                        TextWeight::SemiBold,
                        TextAlign::Trailing,
                        fg2
                    );
                }
                let cols = 2;
                let gap = 10.0;
                let tw = (w - gap) / cols as f32;
                let th = 52.0;
                let wifi_sub: String = st
                    .qs_wifi
                    .iter()
                    .find(|n| n.connected)
                    .map(|n| n.ssid.clone())
                    .unwrap_or_else(|| {
                        if wifi_on {
                            loc.get_or("Connected", "Connected").to_string()
                        } else {
                            loc.get_or("QsNotConnected", "Not connected").to_string()
                        }
                    });
                let bt_sub: String = st
                    .qs_bt
                    .iter()
                    .find(|d| d.connected)
                    .map(|d| {
                        let dlow = d.name.to_lowercase();
                        if let Some(bat) = wireless.iter().find(|b| {
                            let bl = b.name.to_lowercase();
                            !bl.is_empty() && (bl.contains(&dlow) || dlow.contains(&bl))
                        }) {
                            format!("{} · {}%", d.name, bat.percent)
                        } else {
                            d.name.clone()
                        }
                    })
                    .unwrap_or_else(|| {
                        if let Some(first_bat) = wireless.first() {
                            format!("{} · {}%", first_bat.name, first_bat.percent)
                        } else if bt_on {
                            loc.get_or("Ready", "Ready").to_string()
                        } else {
                            loc.get_or("StateOffWord", "Off").to_string()
                        }
                    });
                let tiles: [(&str, &str, bool, GlyphKind, &str); 6] = [
                    (
                        loc.get_or("Wifi", "Wi-Fi"),
                        "qsa_wifi",
                        wifi_on,
                        GlyphKind::Wifi,
                        &wifi_sub,
                    ),
                    (
                        loc.get_or("Bluetooth", "Bluetooth"),
                        "qsa_bt",
                        bt_on,
                        GlyphKind::Bluetooth,
                        &bt_sub,
                    ),
                    (
                        loc.get_or("NightLight", "Night Light"),
                        "qs_nightlight",
                        night_light_on,
                        GlyphKind::NightLight,
                        if night_light_on {
                            loc.get_or("StateOnWord", "On")
                        } else {
                            loc.get_or("StateOffWord", "Off")
                        },
                    ),
                    (
                        loc.get_or("Cast", "Cast"),
                        "qsa_cast",
                        false,
                        GlyphKind::Cast,
                        loc.get_or("Display", "Display"),
                    ),
                    (
                        loc.get_or("DoNotDisturb", "Do Not Disturb"),
                        "qs_dnd",
                        dnd_on,
                        GlyphKind::Bell,
                        if dnd_on {
                            loc.get_or("StateOnWord", "On")
                        } else {
                            loc.get_or("StateOffWord", "Off")
                        },
                    ),
                    (
                        loc.get_or("AirplaneMode", "Airplane Mode"),
                        "qsa_airplane",
                        false,
                        GlyphKind::Airplane,
                        loc.get_or("Settings", "Settings"),
                    ),
                ];
                for (idx, (label, act, active, gk, sub)) in tiles.iter().enumerate() {
                    let col = (idx % cols) as f32;
                    let row = (idx / cols) as f32;
                    let r = RectF::new(PAD + col * (tw + gap), 42.0 + row * (th + 8.0), tw, th);
                    let hovered = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                    let bg = if *active {
                        if hovered {
                            accent.with_alpha(0.92)
                        } else {
                            accent.with_alpha(0.82)
                        }
                    } else if hovered {
                        st.tokens.widget_card_hover
                    } else {
                        st.tokens.widget_card
                    };
                    let tcol = if *active {
                        ColorRgba::new(1.0, 1.0, 1.0, 1.0)
                    } else {
                        fg
                    };
                    let subcol = if *active {
                        ColorRgba::new(1.0, 1.0, 1.0, 0.85)
                    } else {
                        fg2
                    };
                    draw_button_bg(&rt, r, bg, false);
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(r.x + 11.0, r.y + 17.0, 18.0, 18.0),
                        *gk,
                        tcol,
                    );
                    text!(
                        label,
                        RectF::new(r.x + 36.0, r.y + 7.0, r.width - 42.0, 20.0),
                        12.0,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        tcol
                    );
                    let has_page = *act == "qsa_wifi" || *act == "qsa_bt";
                    let text_right = if has_page { 58.0 } else { 42.0 };
                    text!(
                        sub,
                        RectF::new(r.x + 36.0, r.y + 27.0, r.width - text_right, 16.0),
                        10.5,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        subcol
                    );
                    if has_page {
                        // Opens the network / device list.
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(r.right() - 22.0, r.y + 19.0, 14.0, 14.0),
                            GlyphKind::ChevronRight,
                            subcol,
                        );
                    }
                    st.buttons.push((label.to_string(), act.to_string(), r));
                }

                // Brightness & Master Volume sliders
                let thumb = slider_thumb_color(st.tokens.is_dark);
                let track = fg2.with_alpha(0.24);
                let sy0 = 228.0;
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(PAD + 2.0, sy0 + 4.0, 18.0, 18.0),
                    GlyphKind::Weather,
                    fg,
                );
                let b_rect = RectF::new(PAD + 28.0, sy0 + 2.0, w - 72.0, 22.0);
                st.qs_brightness_rect = b_rect;
                draw_slider(
                    &rt,
                    b_rect,
                    (brightness_pct as f32 / 100.0).clamp(0.0, 1.0),
                    track,
                    accent,
                    thumb,
                );
                text!(
                    &format!("{brightness_pct}%"),
                    RectF::new(PAD + w - 40.0, sy0 + 3.0, 40.0, 20.0),
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Trailing,
                    fg2
                );

                let sy1 = 264.0;
                let mute_rect = RectF::new(PAD - 2.0, sy1, 26.0, 26.0);
                st.qs_mute_rect = mute_rect;
                let vol_glyph = if master_muted || master_volume <= 0.01 {
                    GlyphKind::Muted
                } else if master_volume < 0.45 {
                    GlyphKind::SpeakerLow
                } else {
                    GlyphKind::Speaker
                };
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(PAD + 2.0, sy1 + 4.0, 18.0, 18.0),
                    vol_glyph,
                    if master_muted { st.tokens.warning } else { fg },
                );
                let v_rect = RectF::new(PAD + 28.0, sy1 + 2.0, w - 72.0, 22.0);
                st.qs_volume_rect = v_rect;
                draw_slider(
                    &rt,
                    v_rect,
                    master_volume.clamp(0.0, 1.0),
                    track,
                    if master_muted { fg2 } else { accent },
                    thumb,
                );
                text!(
                    &format!("{:.0}%", (master_volume * 100.0).round()),
                    RectF::new(PAD + w - 40.0, sy1 + 3.0, 40.0, 20.0),
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Trailing,
                    fg2
                );

                buttons.push((
                    loc.get_or("Display", "Display").into(),
                    "qsa_display".into(),
                ));
                buttons.push((
                    loc.get_or("AllSettingsBtn", "All Settings").into(),
                    "ms-settings:".into(),
                ));
            }
        }
        Some(PopoverContent::Notes { items }) => {
            text!(
                loc.get_or("QuickNotes", "Quick Notes"),
                RectF::new(PAD, 12.0, w - 50.0, 26.0),
                17.0,
                TextWeight::Bold,
                TextAlign::Leading,
                accent
            );
            text!(
                &items.len().to_string(),
                RectF::new(PAD, 12.0, w, 26.0),
                17.0,
                TextWeight::Bold,
                TextAlign::Trailing,
                fg2
            );
            st.todo_rows.clear();
            let mut y = 50.0;
            let hover = st.hover;
            for n in items.iter().take(8) {
                let row = RectF::new(PAD - 8.0, y, w + 16.0, TODO_ROW_H);
                let hovered = hover.is_some_and(|(hx, hy)| row.contains(hx, hy));
                if hovered {
                    draw_button_bg(&rt, row, st.tokens.widget_card_hover, false);
                }
                text!(
                    &n.text,
                    RectF::new(PAD, y, w - 30.0, TODO_ROW_H),
                    12.5,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg
                );
                let del = RectF::new(row.right() - 30.0, y + 6.0, 24.0, 24.0);
                if hovered {
                    let dh = hover.is_some_and(|(hx, hy)| del.contains(hx, hy));
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(if dh { st.tokens.danger } else { fg2 }),
                        None,
                    ) {
                        let (dx, dy) = (del.x + 12.0, del.y + 12.0);
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: dx - 4.0,
                                y: dy - 4.0,
                            },
                            D2D_POINT_2F {
                                x: dx + 4.0,
                                y: dy + 4.0,
                            },
                            &br,
                            1.5,
                            None,
                        );
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: dx + 4.0,
                                y: dy - 4.0,
                            },
                            D2D_POINT_2F {
                                x: dx - 4.0,
                                y: dy + 4.0,
                            },
                            &br,
                            1.5,
                            None,
                        );
                    }
                }
                st.todo_rows.push((n.id, row, del));
                y += TODO_ROW_H;
            }
            if items.is_empty() {
                text!(
                    loc.get_or("NoNotesYet", "No notes yet"),
                    RectF::new(PAD, y, w, TODO_ROW_H),
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
                y += TODO_ROW_H;
            }
            let add = RectF::new(PAD - 8.0, y, w + 16.0, TODO_ROW_H);
            st.add_rect = add;
            match st.adding.clone() {
                Some(buf) => {
                    let tr = RectF::new(PAD, y, w, TODO_ROW_H);
                    if buf.is_empty() {
                        text!(
                            loc.get_or("NewNotePrompt", "Type note and press Enter…"),
                            tr,
                            12.5,
                            TextWeight::Normal,
                            TextAlign::Leading,
                            fg2.with_alpha(0.75)
                        );
                    } else {
                        text!(&buf, tr, 12.5, TextWeight::Normal, TextAlign::Leading, fg);
                    }
                }
                None => {
                    let hovered = hover.is_some_and(|(hx, hy)| add.contains(hx, hy));
                    if hovered {
                        draw_button_bg(&rt, add, st.tokens.widget_card_hover, false);
                    }
                    text!(
                        loc.get_or("NewNoteBtn", "+ New Note"),
                        RectF::new(PAD, y, w, TODO_ROW_H),
                        12.5,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        accent
                    );
                }
            }
        }
        Some(PopoverContent::ScreenTime {
            total_formatted,
            top_apps,
        }) => {
            text!(
                loc.get_or("ScreenTimeToday", "Screen Time Today"),
                RectF::new(PAD, 12.0, w, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            text!(
                &total_formatted,
                RectF::new(PAD, 34.0, w, 34.0),
                26.0,
                TextWeight::Bold,
                TextAlign::Leading,
                fg
            );
            let max_s = top_apps.first().map(|(_, s)| *s).unwrap_or(1).max(1) as f32;
            let mut y = 78.0;
            if top_apps.is_empty() {
                text!(
                    loc.get_or("TrackingScreenTime", "Tracking foreground app usage…"),
                    RectF::new(PAD, y, w, 24.0),
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
            }
            for (app, secs) in top_apps.iter().take(6) {
                let mins = secs / 60;
                let dur = if mins >= 60 {
                    format!("{}h {}m", mins / 60, mins % 60)
                } else {
                    format!("{mins}m")
                };
                text!(
                    app,
                    RectF::new(PAD, y, w - 70.0, 20.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    &dur,
                    RectF::new(PAD, y, w, 20.0),
                    11.5,
                    TextWeight::Normal,
                    TextAlign::Trailing,
                    fg2
                );
                let frac = (*secs as f32 / max_s).clamp(0.05, 1.0);
                draw_button_bg(
                    &rt,
                    RectF::new(PAD, y + 21.0, w, 4.0),
                    fg2.with_alpha(0.16),
                    true,
                );
                draw_button_bg(
                    &rt,
                    RectF::new(PAD, y + 21.0, (w * frac).max(6.0), 4.0),
                    accent,
                    true,
                );
                y += 32.0;
            }
        }
        Some(PopoverContent::Calendar { events }) => {
            text!(
                loc.get_or("UpcomingSchedule", "Upcoming Schedule"),
                RectF::new(PAD, 12.0, w, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let now_ep = Utc::now().timestamp();
            let upcoming: Vec<&CalendarEvent> = events
                .iter()
                .filter(|e| e.start_epoch >= now_ep - 3600)
                .take(6)
                .collect();
            let mut y = 44.0;
            if upcoming.is_empty() {
                text!(
                    loc.get_or("NoEvents", "No upcoming iCal events configured."),
                    RectF::new(PAD, y, w, 28.0),
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
            }
            for ev in upcoming {
                draw_button_bg(
                    &rt,
                    RectF::new(PAD, y, w, 38.0),
                    st.tokens.widget_card,
                    false,
                );
                text!(
                    &ev.title,
                    RectF::new(PAD + 10.0, y + 3.0, w - 95.0, 20.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                let rem = crate::productivity::calendar::format_time_until(ev.start_epoch, now_ep);
                text!(
                    &rem,
                    RectF::new(PAD, y + 3.0, w - 10.0, 20.0),
                    11.0,
                    TextWeight::Normal,
                    TextAlign::Trailing,
                    accent
                );
                if !ev.source.is_empty() {
                    text!(
                        &ev.source,
                        RectF::new(PAD + 10.0, y + 20.0, w - 20.0, 16.0),
                        10.5,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        fg2
                    );
                }
                y += 44.0;
            }
            buttons.push((
                loc.get_or("CalendarFeeds", "Calendar feeds…").into(),
                "settings:Widgets".into(),
            ));
        }
        Some(PopoverContent::BluetoothBattery { devices }) => {
            text!(
                loc.get_or("WirelessDevices", "Wireless Devices"),
                RectF::new(PAD, 12.0, w, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let y = 44.0;
            if devices.is_empty() {
                text!(
                    loc.get_or("NoWireless", "No wireless battery readings reported."),
                    RectF::new(PAD, y, w, 28.0),
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
            }
            // One ring per device with its kind (headphones, mouse, ...) in the middle,
            // the charge under it and the name below. A row's devices share its full
            // width, so one or two devices get room for their whole name.
            let shown: Vec<_> = devices.iter().take(BATTERY_COLS * 2).collect();
            for (row_i, row) in shown.chunks(BATTERY_COLS).enumerate() {
                let row_y = y + row_i as f32 * BATTERY_CELL_H;
                let cell_w = w / row.len().max(1) as f32;
                for (i, dev) in row.iter().enumerate() {
                    let cx = PAD + cell_w * (i as f32 + 0.5);
                    let cy = row_y + 28.0;
                    let frac = (dev.percent as f32 / 100.0).clamp(0.0, 1.0);
                    draw_ring_meter(
                        &st.ctx.d2d_factory,
                        &rt,
                        cx,
                        cy,
                        25.0,
                        4.5,
                        frac,
                        fg2.with_alpha(0.2),
                        crate::widgets::wireless_ring_color(&st.tokens, dev.percent, dev.is_low),
                    );
                    let gs = 24.0;
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - gs * 0.5, cy - gs * 0.5, gs, gs),
                        crate::widgets::wireless_glyph(dev.kind),
                        fg,
                    );
                    text!(
                        &format!("{}%", dev.percent),
                        RectF::new(cx - cell_w * 0.5, row_y + 58.0, cell_w, 18.0),
                        12.5,
                        TextWeight::SemiBold,
                        TextAlign::Center,
                        if dev.is_low { st.tokens.danger } else { fg }
                    );
                    text!(
                        &dev.name,
                        RectF::new(cx - cell_w * 0.5 + 3.0, row_y + 76.0, cell_w - 6.0, 16.0),
                        10.5,
                        TextWeight::Normal,
                        TextAlign::Center,
                        fg2
                    );
                }
            }
            buttons.push((
                loc.get_or("BtSettings", "Bluetooth & devices").into(),
                "ms-settings:bluetooth".into(),
            ));
        }
        Some(PopoverContent::AiLimits { quotas }) => {
            text!(
                loc.get_or("AiUsageQuotas", "AI Usage & Quotas"),
                RectF::new(PAD, 12.0, w, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let mut list: Vec<&AiQuotaInfo> = quotas.iter().filter(|q| q.configured).collect();
            if list.is_empty() {
                list = quotas.iter().take(6).collect();
            }
            let mut y = 44.0;
            for q in list.into_iter().take(8) {
                let pct = q.ring_percent(st.settings.ai_usage_ring).clamp(0.0, 100.0);
                let title = format!("{} · {}", q.provider.short_name(), q.reset_countdown);
                text!(
                    &title,
                    RectF::new(PAD, y, w - 60.0, 19.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    &format!("{pct:.0}%"),
                    RectF::new(PAD, y, w, 19.0),
                    11.5,
                    TextWeight::SemiBold,
                    TextAlign::Trailing,
                    accent
                );
                draw_button_bg(
                    &rt,
                    RectF::new(PAD, y + 21.0, w, 5.0),
                    fg2.with_alpha(0.16),
                    true,
                );
                draw_button_bg(
                    &rt,
                    RectF::new(PAD, y + 21.0, (w * (pct / 100.0)).max(6.0), 5.0),
                    accent,
                    true,
                );
                y += 42.0;
            }
            buttons.push((
                loc.get_or("AiWidgetSettings", "AI widget settings…").into(),
                "settings:Widgets".into(),
            ));
        }
        Some(PopoverContent::PowerToys { installed }) => {
            text!(
                loc.get_or("PowerToysHub", "PowerToys Hub"),
                RectF::new(PAD, 12.0, w - 120.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            text!(
                if installed {
                    loc.get_or("PowerToysDetected", "Connected")
                } else {
                    loc.get_or("PowerToysMissing", "Not installed")
                },
                RectF::new(PAD + w - 120.0, 12.0, 120.0, 22.0),
                11.0,
                TextWeight::SemiBold,
                TextAlign::Trailing,
                if installed { accent } else { st.tokens.danger }
            );
            let cols = 2usize;
            let gap = 8.0f32;
            let tw = (w - gap) / 2.0;
            let th = 50.0f32;
            let tiles: [(&str, &str, GlyphKind, &str); 6] = [
                (
                    "FancyZones",
                    "pt:fancyzones",
                    GlyphKind::TaskView,
                    "Win+Shift+`",
                ),
                (
                    loc.get_or("ColorPicker", "Color Picker"),
                    "pt:colorpicker",
                    GlyphKind::Eyedropper,
                    "Win+Shift+C",
                ),
                (
                    loc.get_or("PowerToysOcr", "Text Extractor"),
                    "pt:ocr",
                    GlyphKind::Note,
                    "Win+Shift+T",
                ),
                (
                    loc.get_or("PowerToysRuler", "Screen Ruler"),
                    "pt:ruler",
                    GlyphKind::ShowDesktop,
                    "Win+Shift+M",
                ),
                (
                    "Workspaces",
                    "pt:workspaces",
                    GlyphKind::Focus,
                    "Launch / Edit",
                ),
                (
                    loc.get_or("PowerToysApp", "PowerToys Settings"),
                    "pt:settings",
                    GlyphKind::Settings,
                    "Dashboard",
                ),
            ];
            for (idx, (label, act, gk, sub)) in tiles.iter().enumerate() {
                let col = (idx % cols) as f32;
                let row = (idx / cols) as f32;
                let r = RectF::new(PAD + col * (tw + gap), 42.0 + row * (th + 8.0), tw, th);
                let hovered = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                let bg = if hovered {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                };
                draw_button_bg(&rt, r, bg, false);
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(r.x + 11.0, r.y + 16.0, 18.0, 18.0),
                    *gk,
                    if installed { accent } else { fg2 },
                );
                text!(
                    label,
                    RectF::new(r.x + 36.0, r.y + 7.0, r.width - 42.0, 20.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    sub,
                    RectF::new(r.x + 36.0, r.y + 27.0, r.width - 42.0, 16.0),
                    10.5,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
                st.buttons.push((label.to_string(), act.to_string(), r));
            }
            if installed {
                buttons.push((
                    loc.get_or("PowerToysApp", "Open PowerToys").into(),
                    "pt:settings".into(),
                ));
            } else {
                buttons.push((
                    loc.get_or("InstallPowerToys", "Get PowerToys…").into(),
                    "https://aka.ms/installpowertoys".into(),
                ));
            }
        }
        Some(PopoverContent::CustomScript {
            label,
            command,
            interval_secs,
            output,
        }) => {
            let title = if label.trim().is_empty() {
                loc.get_or("WidgetCustomScript", "Custom Script Widget")
                    .to_string()
            } else {
                label.clone()
            };
            text!(
                &title,
                RectF::new(PAD, 12.0, w, 26.0),
                17.0,
                TextWeight::Bold,
                TextAlign::Leading,
                fg
            );
            let summary = if command.trim().is_empty() {
                loc.get_or(
                    "CustomScriptUnset",
                    "No command configured yet. Edit in Widgets settings or paste an AI-generated one-liner.",
                )
                .to_string()
            } else {
                format!(
                    "{}\n{}\nRefresh: {}s · {}",
                    output.primary,
                    if output.secondary.is_empty() {
                        output.tooltip.as_str()
                    } else {
                        output.secondary.as_str()
                    },
                    interval_secs,
                    command
                )
            };
            text!(
                &summary,
                RectF::new(PAD, 48.0, w, sz.height - 104.0),
                12.5,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2
            );
            buttons.push((
                loc.get_or("CustomScriptRunNow", "Run Now").into(),
                "cs:run".into(),
            ));
            buttons.push((
                loc.get_or("CustomScriptCopyPrompt", "Copy AI Prompt")
                    .into(),
                "cs:copy_prompt".into(),
            ));
            buttons.push((
                loc.get_or("CustomScriptEdit", "Configure…").into(),
                "settings:Widgets".into(),
            ));
        }
        None => {}
    }

    // Footer buttons.
    let mut x = PAD;
    let by = sz.height - 44.0;
    if let Ok(sep) = rt.CreateSolidColorBrush(&d2d_color(st.tokens.border_rim), None) {
        rt.DrawLine(
            D2D_POINT_2F {
                x: 0.0,
                y: by - 6.5,
            },
            D2D_POINT_2F {
                x: sz.width,
                y: by - 6.5,
            },
            &sep,
            1.0,
            None,
        );
    }
    for (label, action) in buttons {
        let bw = st.ctx.measure_text(&label, &font, 12.0, TextWeight::Normal) + 24.0;
        let r = RectF::new(x, by, bw, 32.0);
        let hovered = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
        draw_button_bg(
            &rt,
            r,
            if hovered {
                st.tokens.widget_card_hover
            } else {
                st.tokens.widget_card
            },
            false,
        );
        draw_text(
            &mut st.ctx,
            &rt,
            &label,
            r,
            &font,
            12.0,
            TextWeight::Normal,
            TextAlign::Center,
            fg,
        );
        st.buttons.push((label, action, r));
        x += bw + 8.0;
    }

    if rt.EndDraw(None, None).is_err() {
        if let Some(t) = st.target.as_mut() {
            t.release();
        }
    }
}

/// Filled history graph (values 0..100, oldest first).
unsafe fn draw_area_graph(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    ctx: &RenderContext,
    r: RectF,
    values: &[f32],
    color: ColorRgba,
) {
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
        D2D1_FIGURE_END_OPEN,
    };
    if values.len() < 2 {
        return;
    }
    let n = values.len();
    let step = r.width / (n - 1) as f32;
    let pt = |i: usize| D2D_POINT_2F {
        x: r.x + i as f32 * step,
        y: r.bottom() - (values[i] / 100.0).clamp(0.0, 1.0) * r.height,
    };
    let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(color.with_alpha(0.18)), None) else {
        return;
    };
    if let Ok(geo) = ctx.d2d_factory.CreatePathGeometry() {
        if let Ok(sink) = geo.Open() {
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: r.x,
                    y: r.bottom(),
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            for i in 0..n {
                sink.AddLine(pt(i));
            }
            sink.AddLine(D2D_POINT_2F {
                x: r.right(),
                y: r.bottom(),
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() {
                rt.FillGeometry(&geo, &br, None);
            }
        }
    }
    br.SetColor(&d2d_color(color));
    if let Ok(geo) = ctx.d2d_factory.CreatePathGeometry() {
        if let Ok(sink) = geo.Open() {
            sink.BeginFigure(pt(0), D2D1_FIGURE_BEGIN_HOLLOW);
            for i in 1..n {
                sink.AddLine(pt(i));
            }
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            if sink.Close().is_ok() {
                rt.DrawGeometry(&geo, &br, 1.6, None);
            }
        }
    }
}
