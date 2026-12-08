use crate::config::{
    AppSettings, DockEdge, DockLayout, DynamicSurfaceState, ScrollVolumeMode, StartButtonAction,
    StartButtonPlacement, TopBarStartAction, TopBarWheelAction, TopBarZone,
};
use crate::layout::{DockGeometry, DockMetrics, FisheyeLayout, RectF};
use crate::media::MediaCommand;
use crate::platform::backdrop::{apply_window_backdrop, strip_dwm_frame, BackdropKind, CornerKind};
use crate::platform::jumplist::resolve_shortcut;
use crate::platform::monitors::MonitorInfoData;
use crate::platform::shell::{
    copy_file_to_desktop, launch_app_with_arg, open_task_view, open_windows_search,
    open_windows_start, query_recycle_bin_items, send_file_to_recycle_bin, toggle_show_desktop,
};
use crate::platform::windows::{
    activate_or_toggle_window, cycle_app_window, launch_app, RunningAppGroup,
};
use crate::render::animation::SpringScalar;
use crate::render::engine::{IconCache, RenderContext, TextWeight, WindowTarget};
use crate::render::primitives::GlyphKind;
use crate::theme::{IconMatcher, ThemeTokens};
use crate::ui::window_base::{
    create_popup_window, hide_window, register_class, show_window_topmost,
};
use crate::widgets::{format_widget_tile, widget_columns, WidgetColumn, WidgetDataContext};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::Sender;
use std::time::Instant;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ValidateRect, PAINTSTRUCT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongPtrW, LoadCursorW, PostMessageW,
    SetCursor, SetWindowDisplayAffinity, SetWindowLongPtrW, CREATESTRUCTW, GWLP_USERDATA,
    IDC_SIZENS, IDC_SIZEWE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_DROPFILES, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCCREATE, WM_PAINT, WM_RBUTTONUP,
};

const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const WM_CAPTURECHANGED_MSG: u32 = 0x0215;
const WM_SETCURSOR_MSG: u32 = 0x0020;
const WM_DPICHANGED_MSG: u32 = 0x02E0;

const DOCK_CLASS: &str = "BBTaskbar_Dock";

mod menu;
mod paint;

use menu::handle_right_click;
pub use paint::adaptive_top_bar_alphas;
use paint::{
    ai_refresh_rect, audio_mute_rect, measure_widget_compact, measure_widget_width,
    media_control_rects, paint_dock, sticky_width, timer_control_rects, vertical_widget_len,
    widget_card_rect, widget_glyph,
};
/// Posted by the vsync pump once per DWM composition while an animation runs.
const WM_APP_VSYNC: u32 = 0x8000 + 40;

/// Drives dock animations at exactly one step per display refresh.
///
/// A helper thread blocks in `DwmFlush` (returns once per DWM composition) and posts
/// `WM_APP_VSYNC` to the dock. Compared with a `SetTimer` loop this gives frames that
/// are aligned to the compositor instead of beating against it, and the UI thread is
/// never blocked waiting for vblank inside `EndDraw`. Idle cost is zero: the thread
/// parks on a channel while nothing animates.
pub(super) struct VsyncPump {
    running: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pending: std::sync::Arc<std::sync::atomic::AtomicBool>,
    wake: std::sync::mpsc::Sender<()>,
}

impl VsyncPump {
    fn spawn(hwnd: HWND) -> Self {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        let running = Arc::new(AtomicBool::new(false));
        let pending = Arc::new(AtomicBool::new(false));
        let (wake, rx) = std::sync::mpsc::channel::<()>();
        let (run_c, pend_c) = (Arc::clone(&running), Arc::clone(&pending));
        let hwnd_raw = hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("bt-dock-vsync".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    while run_c.load(Ordering::Acquire) {
                        if unsafe { windows::Win32::Graphics::Dwm::DwmFlush() }.is_err() {
                            std::thread::sleep(std::time::Duration::from_millis(16));
                        }
                        // Coalesce: never queue a second tick while one is unhandled.
                        if !pend_c.swap(true, Ordering::AcqRel) {
                            let h = HWND(hwnd_raw as *mut core::ffi::c_void);
                            if unsafe { PostMessageW(h, WM_APP_VSYNC, WPARAM(0), LPARAM(0)) }
                                .is_err()
                            {
                                return; // window destroyed
                            }
                        }
                    }
                }
            });
        Self {
            running,
            pending,
            wake,
        }
    }

    fn start(&self) {
        use std::sync::atomic::Ordering;
        if !self.running.swap(true, Ordering::AcqRel) {
            let _ = self.wake.send(());
        }
    }

    fn stop(&self) {
        self.running
            .store(false, std::sync::atomic::Ordering::Release);
    }

    fn ack(&self) {
        self.pending
            .store(false, std::sync::atomic::Ordering::Release);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TopBarActiveApp {
    pub hwnd_raw: usize,
    pub pid: u32,
    pub exe_path: String,
    pub app_name: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TopBarMenuKind {
    Window,
    View,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarRole {
    PrimaryDock,
    TopStatusBar,
}

#[derive(Debug, Clone)]
pub enum DockAction {
    OpenSettings,
    ToggleLauncher,
    ToggleTrayPopup(RectF),
    ToggleStackPopup {
        folder: String,
        anchor: RectF,
        edge: crate::config::DockEdge,
    },
    OpenMediaFlyout(Option<RectF>),
    OpenVolumeFlyout(Option<RectF>),
    Media(MediaCommand),
    AdjustMasterVolume(f32),
    AdjustBrightness(i32),
    ToggleWidgetInteraction(String),
    PinApp(String),
    UnpinApp(String),
    AddStackFolder(String),
    RemoveStackFolder(String),
    ImportWindowsPins,
    SetDockWidthPixels(i32),
    HoverApp {
        windows: Vec<crate::platform::windows::TrackedWindow>,
        anchor_rect: RectF,
        monitor_index: usize,
        icon_size: f32,
    },
    ClearHoverApp,
    /// Hide the window preview right away (e.g. a drag started).
    DismissPreview,
    /// A settings change chosen from the dock's context menu (e.g. "edge:Top").
    SettingCommand(String),
    /// Bring the window of the app that is playing media to the front.
    ActivateMediaApp,
    /// Toggle the detail card of a widget (anchor in physical screen pixels).
    OpenWidgetPopover {
        id: String,
        anchor: RectF,
    },
    EmptySpaceDoubleClick,
    /// New order of the pinned apps (exe paths), from a drag & drop in the dock.
    SetPinOrder(Vec<String>),
    /// New order of every app in the dock, pinned or just running (exe paths).
    SetAppOrder(Vec<String>),
    /// New order of the widgets shown on this dock (widget ids).
    SetWidgetOrder(Vec<String>),
    SetTopBarWidgetOrder(Vec<String>),
    /// Dock size from dragging the app/widget divider; `commit` on mouse release.
    SetDockScale {
        scale: f64,
        commit: bool,
    },
    ReorderPinnedApp {
        from_exe: String,
        to_exe: String,
    },
    CycleVirtualDesktop(bool),
    ToggleTrayPin(String),
    ToggleWindowTopmost(usize),
    SnapWindowHalf {
        hwnd_raw: usize,
        left: bool,
    },
    MoveWindowNextMonitor(usize),
    AdjustAppVolume {
        pid: u32,
        delta: f32,
    },
    ToggleAppMute(u32),
    RestoreAndQuit,
}

#[derive(Debug, Clone)]
pub(super) enum WidgetVisual {
    None,
    SunriseSunset {
        arc_progress: f32,
        is_daytime: bool,
        next_time: String,
        tooltip: String,
    },
    DayProgress {
        day_frac: f32,
        pct_label: String,
        left_short: String,
        tooltip: String,
    },
    Stopwatch {
        running: bool,
        elapsed_sec: u32,
        sweep_frac: f32,
        short_time: String,
        tooltip: String,
    },
    Countdown {
        running: bool,
        finished: bool,
        remaining_sec: u32,
        total_sec: u32,
        remaining_frac: f32,
        short_time: String,
        tooltip: String,
    },
    SystemStats {
        cpu_pct: f32,
        ram_pct: f32,
        tooltip: String,
    },
    TopCpu {
        pct: f32,
        tooltip: String,
    },
    TopRam {
        frac: f32,
        compact_val: String,
        tooltip: String,
    },
    Brightness {
        pct: u32,
        tooltip: String,
    },
    NetSpeed {
        down_compact: String,
        up_compact: String,
        down_active: bool,
        up_active: bool,
        tooltip: String,
    },
    Battery {
        pct: Option<u8>,
        charging: bool,
        energy_saver: bool,
        tooltip: String,
    },
    BluetoothBattery {
        pct: Option<u8>,
        is_low: bool,
        kind_glyph: GlyphKind,
        count: usize,
        tooltip: String,
    },
    Storage {
        used_frac: f32,
        free_compact: String,
        tooltip: String,
    },
    UsbEject {
        count: usize,
        first_letter: String,
        tooltip: String,
    },
    OnScreenKeyboard {
        open: bool,
        tooltip: String,
    },
    Notifications {
        dnd_on: bool,
        tooltip: String,
    },
    VirtualDesktops {
        index: u32,
        count: u32,
        tooltip: String,
    },
    PowerMenu {
        tooltip: String,
    },
    AiLimits {
        peak_pct: f32,
        active_count: usize,
        /// Badge code of the busiest provider, for its logo.
        peak_code: Option<&'static str>,
        top_bars: Vec<(crate::theme::ColorRgba, f32)>,
        tooltip: String,
    },
    AiQuota {
        code: &'static str,
        brand: crate::theme::ColorRgba,
        /// Only one quota window / pool: draw one full-width bar.
        single_bar: bool,
        configured: bool,
        pct: f32,
        session_pct: f32,
        weekly_pct: f32,
        tooltip: String,
    },
    Media {
        active: bool,
        playing: bool,
        progress: Option<f32>,
        tooltip: String,
    },
    Audio {
        volume: f32,
        muted: bool,
        mic_muted: bool,
        bt_is_low: bool,
        /// Headphones / earbuds / speaker glyph when a wireless audio device is
        /// the output, so the tile says *where* the sound goes at a glance.
        device_glyph: Option<GlyphKind>,
        tooltip: String,
    },
    Microphone {
        muted: bool,
        tooltip: String,
    },
    QuickSettings {
        night_light_on: bool,
        dnd_on: bool,
        master_muted: bool,
        tooltip: String,
    },
    NightLight {
        enabled: bool,
        tooltip: String,
    },
    DoNotDisturb {
        enabled: bool,
        tooltip: String,
    },
    KeyboardLayout {
        code: String,
        tooltip: String,
    },
    Focus {
        running: bool,
        is_break: bool,
        progress: f32,
        short_time: String,
        session_index: u32,
        total_sessions: u32,
        tooltip: String,
    },
    ScreenTime {
        daily_frac: f32,
        compact_total: String,
        tooltip: String,
    },
    Todos {
        open: usize,
        total: usize,
        frac: f32,
        tooltip: String,
    },
    Notes {
        count: usize,
        tooltip: String,
    },
    Calendar {
        has_event: bool,
        happening_now: bool,
        soon: bool,
        day_num: u32,
        tooltip: String,
    },
    RecentFiles {
        tooltip: String,
    },
    ActiveWindow {
        monogram: String,
        is_desktop: bool,
        tooltip: String,
    },
    ClipboardQuick {
        has_text: bool,
        tooltip: String,
    },
    Screenshot {
        tooltip: String,
    },
    PowerToys {
        installed: bool,
        awake_on: bool,
        tooltip: String,
    },
    Crypto {
        sym: String,
        price_short: String,
        change_pct: f64,
        has_data: bool,
        tooltip: String,
    },
    Currency {
        from: String,
        converted_short: String,
        has_rate: bool,
        tooltip: String,
    },
    GitHubActivity {
        connected: bool,
        push_count: usize,
        tooltip: String,
    },
    ColorPicker {
        swatch: Option<crate::theme::ColorRgba>,
        tooltip: String,
    },
    CustomScript {
        accent: Option<crate::theme::ColorRgba>,
        has_error: bool,
        progress: Option<f32>,
        tooltip: String,
    },
}

#[derive(Debug, Clone)]
pub(super) enum SlotKind {
    Start,
    Search,
    TaskView,
    Tray,
    QuickSettingsCluster {
        wifi_on: bool,
        master_volume: f32,
        master_muted: bool,
        battery_pct: Option<u8>,
        battery_charging: bool,
        energy_saver: bool,
        night_light_on: bool,
    },
    TrayPin {
        item: crate::platform::tray::TrayAppItem,
    },
    ShowDesktop,
    RecycleBin {
        count: u64,
    },
    App {
        exe_path: String,
        aumid: Option<String>,
        title: String,
        running: Option<RunningAppGroup>,
        is_pinned: bool,
        audio_pid: Option<u32>,
        audio_playing: bool,
        audio_muted: bool,
    },
    Stack {
        folder: String,
        label: String,
    },
    Widget {
        id: String,
        primary: String,
        secondary: String,
        progress: Option<f32>,
        glyph: Option<GlyphKind>,
        columns: Vec<WidgetColumn>,
        media_active: bool,
        media_playing: bool,
        viz_active: bool,
        visual: WidgetVisual,
    },
    /// Top status bar only: the foreground app's name, menu-bar style.
    AppTitle {
        title: String,
        exe_path: String,
    },
    /// Top status bar dropdown menus ("Window", "View").
    TopBarMenu {
        kind: TopBarMenuKind,
        label: String,
    },
    /// Bartender / Ice style collapsible tray toggle on TopStatusBar.
    TopTrayToggle {
        expanded: bool,
    },
    /// Live status indicator pills (DND / Night Light / Mic Muted) on TopStatusBar.
    TopBarStatus {
        dnd_on: bool,
        night_light_on: bool,
        mic_muted: bool,
    },
}

#[derive(Debug, Clone)]
pub(super) struct DockSlot {
    pub(super) key: String,
    pub(super) kind: SlotKind,
    pub(super) base_len: f32,
    pub(super) rect: RectF,
    pub(super) scale: f64,
}

pub(super) struct DockState {
    pub(super) hwnd: HWND,
    pub(super) monitor_index: usize,
    pub(super) monitor: MonitorInfoData,
    pub(super) is_primary: bool,
    pub(super) role: BarRole,
    pub(super) settings: AppSettings,
    pub(super) tokens: ThemeTokens,
    pub(super) loc: crate::config::Localization,
    pub(super) matcher: IconMatcher,
    pub(super) icon_cache: IconCache,
    pub(super) target: Option<WindowTarget>,
    pub(super) ctx: RenderContext,
    pub(super) action_tx: Sender<DockAction>,

    pub(super) slots: Vec<DockSlot>,
    pub(super) springs: HashMap<String, SpringScalar>,
    pub(super) bounce_y: HashMap<String, f32>,
    pub(super) geometry: DockGeometry,
    pub(super) scroll_offset: f32,
    pub(super) content_length: f32,
    pub(super) pointer_pos: Option<(f32, f32)>,
    pub(super) last_anim_tick: Instant,
    pub(super) animating: bool,
    pub(super) hidden_by_autohide: bool,
    /// Smooth slide progress (`0.0` = visible on edge, `1.0` = slid completely off edge).
    pub(super) hide_progress: f32,
    pub(super) hide_target: f32,

    // Border resize & middle-pan drag state
    pub(super) resizing_edge: Option<(bool, f32, f32)>, // (is_left_edge, start_screen_x, start_width)
    pub(super) panning_start: Option<(f32, f32)>,       // (start_x, start_scroll)
    pub(super) hovered_slot_key: Option<String>,
    pub(super) last_hover_preview_key: Option<String>,
    pub(super) recycle_count: u64,
    pub(super) media_thumb_rgba: Option<(u32, u32, Vec<u8>)>,
    pub(super) visualizer_bars: Vec<f32>,
    pub(super) marquee_offset: f32,
    pub(super) marquee_last_title: String,
    pub(super) last_keep_in_recordings: bool,
    pub(super) dynamic_state: DynamicSurfaceState,
    /// Left press on a draggable item that has not moved far enough to become a drag.
    pub(super) press: Option<PressState>,
    /// Live drag & drop of a pinned app or widget.
    pub(super) drag: Option<DragState>,
    /// In-progress (or just committed, not yet persisted) order of the dragged group.
    pub(super) drag_order: Option<(DragGroup, Vec<String>, Instant)>,
    /// FLIP offsets: slots that just moved keep their old visual position and glide.
    pub(super) reorder_offsets: HashMap<String, f32>,
    /// Slot under the cursor at left-button-down: a click only counts when it is released
    /// on the same slot without real movement.
    pub(super) click_origin: Option<(String, f32, f32)>,
    /// Width being dragged from the dock edge (applied locally, saved on release).
    pub(super) live_width: Option<i32>,
    /// Divider drag resizing the dock: (start cursor screen pos, start dock_scale).
    pub(super) divider_drag: Option<(f32, f64)>,
    /// Start of the little "gulp" animation after something is dropped on the bin.
    pub(super) bin_anim: Option<Instant>,
    /// Set while we release mouse capture ourselves, so the resulting
    /// WM_CAPTURECHANGED is not mistaken for an aborted drag.
    pub(super) releasing_capture: bool,
    /// Edge press that becomes a width resize only after real movement.
    pub(super) resize_pending: Option<(bool, f32, f32)>,
    pub(super) middle_press_slot: Option<(String, f32)>,
    /// Throttle for the (slow) SHQueryRecycleBin call.
    pub(super) last_recycle_query: Option<Instant>,
    /// Last rect handed to SetWindowPos, so unchanged updates skip the call.
    pub(super) last_shown_rect: Option<RectF>,
    pub(super) last_topmost_enforce: Instant,
    /// Memoised theme-pack icon overrides (the lookup stats files on disk).
    pub(super) icon_override_cache: HashMap<String, Option<std::path::PathBuf>>,
    /// Identity of the current album art so the RGBA buffer is only copied on change.
    pub(super) media_art_key: String,
    pub(super) vsync: Option<VsyncPump>,
    /// Animation frame telemetry (only collected when BETTERTASKBAR_FRAME_STATS is set).
    pub(super) frame_stats: FrameStats,
    /// Per-widget width floor: widgets may grow instantly but only shrink after they
    /// have needed less space for a while, so live values (net speed, CPU %, ...) never
    /// make the whole dock twitch from one second to the next.
    pub(super) width_floor: HashMap<String, (f32, Instant)>,
    /// Monitor DPI scale. Geometry and slots live in DIPs; only window placement,
    /// cursor positions and rects handed to other windows are physical pixels.
    pub(super) scale: f32,
    pub(super) pinned_tray_items: Vec<crate::platform::tray::TrayAppItem>,
    /// Slots that just appeared (an app started, the media widget came back): they
    /// grow / fade in while their neighbours glide apart (FLIP offsets).
    pub(super) appear: HashMap<String, Instant>,
    /// Slots that just went away, drawn shrinking / fading at their last position.
    pub(super) leaving: Vec<LeavingSlot>,
    /// Last time media was playing (the media widget hides after a short grace).
    pub(super) media_last_playing: Option<Instant>,
    /// Spectrum is producing data (bars are drawn only then; their space stays).
    pub(super) viz_live: bool,
    /// Album-art colour (already made readable on this theme) used for the media
    /// tile's spectrum, progress and play button; `None` = theme accent.
    pub(super) media_tint: Option<crate::theme::ColorRgba>,
    /// PowerToys.exe for the Hub widget's logo (looked up once).
    pub(super) powertoys_exe: Option<Option<String>>,
    /// Executable name of the current foreground window (for per-app surface rules).
    pub(super) active_exe_name: String,
    pub(super) active_window_title: String,
    /// Detailed active foreground window for the Top Status Bar's App/System/Window menus.
    pub(super) active_app: Option<TopBarActiveApp>,
    /// Bartender / Ice style collapsible tray expansion state on TopStatusBar.
    pub(super) top_tray_expanded: bool,
    /// Top bar slots drawn in their tight form because the bar ran out of room.
    pub(super) top_tight: std::collections::HashSet<String>,
    /// Top bar slots left out entirely because even tight forms did not fit.
    pub(super) top_hidden: std::collections::HashSet<String>,
    /// Optional opt-in D3D11/HLSL Refractive Liquid Glass engine (None unless LiquidGlass is selected).
    pub(super) liquid_glass: Option<crate::render::liquid_glass::LiquidGlassEngine>,
    /// A real window sits behind the bar, so the wallpaper-based refraction would be
    /// wrong: paint the Direct2D glass instead until it moves away.
    pub(super) liquid_glass_occluded: bool,
    /// Last rendered glass per pill: (inputs, wallpaper generation, image).
    pub(super) liquid_glass_cache: Vec<LiquidGlassCacheEntry>,
}

pub(super) struct LiquidGlassCacheEntry {
    pub(super) params: crate::render::liquid_glass::GlassParams,
    pub(super) generation: u64,
    pub(super) image: crate::render::liquid_glass::GlassImage,
    pub(super) uploaded: bool,
}

/// A slot that left the dock and is still animating out.
pub(super) struct LeavingSlot {
    pub(super) slot: DockSlot,
    /// Start of the slot along the dock axis, in screen DIPs (survives window moves).
    pub(super) axis_pos: f32,
    pub(super) start: Instant,
}

pub(super) const APPEAR_MS: f32 = 240.0;
pub(super) const LEAVE_MS: f32 = 190.0;
/// Grace period before an idle media widget hides (pauses between tracks, seeking).
/// How long a paused track keeps its tile. Long enough that pausing to answer
/// someone does not collapse the dock under the pointer and re-grow it on play.
const MEDIA_IDLE_HIDE_MS: u128 = 15_000;

/// Makes an album-art colour usable as an accent on the dock: too-grey covers fall
/// back to the theme accent, and lightness is pulled into a band that keeps
/// contrast on a dark or light card.
pub(super) fn readable_tint(
    c: crate::theme::ColorRgba,
    is_dark: bool,
) -> Option<crate::theme::ColorRgba> {
    let max = c.r.max(c.g).max(c.b);
    let min = c.r.min(c.g).min(c.b);
    if max - min < 0.14 {
        return None;
    }
    let lum = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let (lo, hi) = if is_dark { (0.38, 0.80) } else { (0.16, 0.48) };
    let mix = |t: f32, to: f32| {
        crate::theme::ColorRgba::new(
            c.r + (to - c.r) * t,
            c.g + (to - c.g) * t,
            c.b + (to - c.b) * t,
            1.0,
        )
    };
    Some(if lum < lo {
        mix(((lo - lum) / (1.0 - lum).max(0.01)).clamp(0.0, 1.0), 1.0)
    } else if lum > hi {
        mix(((lum - hi) / lum.max(0.01)).clamp(0.0, 1.0), 0.0)
    } else {
        crate::theme::ColorRgba::new(c.r, c.g, c.b, 1.0)
    })
}

/// Visibility of a slot mid open/close transition: Some(0..1), None when settled.
pub(super) fn transition_factor(st: &DockState, key: &str) -> Option<f32> {
    if let Some(k) = key.strip_prefix("leave:") {
        let l = st.leaving.iter().find(|l| l.slot.key == k)?;
        let p = (l.start.elapsed().as_secs_f32() * 1000.0 / LEAVE_MS).clamp(0.0, 1.0);
        return Some(1.0 - p * p); // ease-in: lingers a moment, then goes
    }
    let t = st.appear.get(key)?;
    let p = (t.elapsed().as_secs_f32() * 1000.0 / APPEAR_MS).clamp(0.0, 1.0);
    (p < 1.0).then(|| 1.0 - (1.0 - p).powi(3)) // ease-out cubic
}

/// Per-animation frame pacing statistics, logged when an animation settles.
/// Enabled with the `BETTERTASKBAR_FRAME_STATS=1` environment variable.
#[derive(Default)]
pub(super) struct FrameStats {
    pub(super) intervals_ms: Vec<f32>,
    pub(super) paint_ms: Vec<f32>,
}

pub(super) fn frame_stats_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("BETTERTASKBAR_FRAME_STATS").is_some())
}

impl FrameStats {
    fn flush(&mut self) {
        if self.intervals_ms.len() < 5 {
            self.intervals_ms.clear();
            self.paint_ms.clear();
            return;
        }
        let mut iv = self.intervals_ms.clone();
        iv.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let pct = |v: &[f32], p: f32| v[((v.len() - 1) as f32 * p).round() as usize];
        let avg = iv.iter().sum::<f32>() / iv.len() as f32;
        let over_25 = iv.iter().filter(|&&x| x > 25.0).count();
        let mut pm = self.paint_ms.clone();
        pm.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let (pavg, p95, pmax) = if pm.is_empty() {
            (0.0, 0.0, 0.0)
        } else {
            (
                pm.iter().sum::<f32>() / pm.len() as f32,
                pct(&pm, 0.95),
                *pm.last().unwrap_or(&0.0),
            )
        };
        crate::log::info(format!(
            "FRAME_STATS frames={} interval_avg={:.1}ms p50={:.1} p95={:.1} max={:.1} hitches(>25ms)={} | paint_avg={:.2}ms p95={:.2} max={:.2}",
            iv.len(),
            avg,
            pct(&iv, 0.5),
            pct(&iv, 0.95),
            iv.last().copied().unwrap_or(0.0),
            over_25,
            pavg,
            p95,
            pmax
        ));
        self.intervals_ms.clear();
        self.paint_ms.clear();
    }
}

pub struct DockWindow {
    pub hwnd: HWND,
    state: Box<DockState>,
}

/// Pure evaluation for top status bar fullscreen auto-hide and top-edge dwell reveal.
pub fn evaluate_top_bar_fullscreen_hidden(
    fs_active: bool,
    reveal_enabled: bool,
    at_top_edge: bool,
    over_bar_or_popup: bool,
    dwell_ms: u128,
    leave_ms: u128,
    currently_revealed: bool,
) -> bool {
    if !fs_active {
        return false;
    }
    if !reveal_enabled {
        return true;
    }
    if currently_revealed {
        !(at_top_edge || over_bar_or_popup || leave_ms < 300)
    } else {
        !(at_top_edge && dwell_ms >= 180)
    }
}

/// Font size of the foreground-app title in the top status bar.
pub(super) const TOP_TITLE_SIZE: f32 = 12.5;
pub(super) const TOP_MENU_SIZE: f32 = 12.0;

/// "Code.exe" -> "VS Code", "msedge.exe" -> "Edge", "explorer.exe" / "" -> "Desktop".
pub fn top_bar_app_title(app: &str) -> String {
    let base = app.trim();
    let stem = base
        .strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(base);
    if stem.is_empty() || stem.eq_ignore_ascii_case("explorer") {
        return "Desktop".to_string();
    }
    crate::productivity::screentime::friendly_app_name(base)
}

/// The screen area a bar lays itself out in: the monitor, less the top status bar's
/// strip for a dock on the left or right edge (so it does not run under the top bar).
pub(super) fn dock_area(settings: &AppSettings, role: BarRole, monitor: RectF) -> RectF {
    if role != BarRole::PrimaryDock
        || !settings.top_bar.enabled
        || !matches!(settings.edge, DockEdge::Left | DockEdge::Right)
    {
        return monitor;
    }
    let tb = DockMetrics::compute_geometry(&effective_top_bar_settings(settings), monitor, 500.0);
    let inset = (tb.bar_rect.bottom() - monitor.y).clamp(0.0, monitor.height * 0.25);
    RectF::new(
        monitor.x,
        monitor.y + inset,
        monitor.width,
        monitor.height - inset,
    )
}

fn effective_top_bar_settings(settings: &AppSettings) -> AppSettings {
    let mut s = settings.clone();
    s.edge = DockEdge::Top;
    s.layout = settings.top_bar.layout;
    s.dock_height_mode = crate::config::DockHeightMode::Pixels;
    s.dock_height_pixels = settings.top_bar.height_px.round() as i32;
    s.dock_surface = settings.top_bar.surface.clone();
    s.widgets = settings.top_bar.widgets.clone();
    s.show_tray_button = settings.top_bar.show_tray;
    s.show_quick_settings_button = settings.top_bar.show_quick_settings;
    s.show_recycle_bin = false;
    s.show_desktop_button = false;
    s.show_search_button = settings.top_bar.show_search;
    s.show_task_view_button = false;
    s.start_placement = StartButtonPlacement::Start;
    s.magnification_enabled = false;
    s
}

impl DockWindow {
    pub fn new(
        monitor: MonitorInfoData,
        is_primary: bool,
        settings: &AppSettings,
        tokens: &ThemeTokens,
        action_tx: Sender<DockAction>,
    ) -> Option<Self> {
        Self::new_with_role(
            monitor,
            is_primary,
            settings,
            tokens,
            action_tx,
            BarRole::PrimaryDock,
        )
    }

    pub fn new_with_role(
        monitor: MonitorInfoData,
        is_primary: bool,
        settings: &AppSettings,
        tokens: &ThemeTokens,
        action_tx: Sender<DockAction>,
        role: BarRole,
    ) -> Option<Self> {
        register_class(DOCK_CLASS, Some(wnd_proc));
        let ctx = RenderContext::new().ok()?;
        let eff_settings;
        let init_settings = if role == BarRole::TopStatusBar {
            eff_settings = effective_top_bar_settings(settings);
            &eff_settings
        } else {
            settings
        };
        let geom = DockMetrics::compute_geometry(
            init_settings,
            dock_area(init_settings, role, monitor.dip_bounds()),
            500.0,
        );
        let phys = geom.window_rect.scaled(monitor.scale_factor());
        let matcher = IconMatcher::load(
            init_settings.theme_pack.as_deref(),
            init_settings.theme_application_icons,
        );

        let mut state = Box::new(DockState {
            hwnd: HWND::default(),
            monitor_index: monitor.index,
            monitor: monitor.clone(),
            is_primary,
            role,
            settings: init_settings.clone(),
            tokens: tokens.clone(),
            loc: crate::config::Localization::new(&init_settings.language),
            matcher,
            icon_cache: IconCache::new(160),
            target: None,
            ctx,
            action_tx,
            slots: Vec::new(),
            springs: HashMap::new(),
            bounce_y: HashMap::new(),
            geometry: geom.clone(),
            scroll_offset: 0.0,
            content_length: 500.0,
            pointer_pos: None,
            last_anim_tick: Instant::now(),
            animating: false,
            hidden_by_autohide: false,
            hide_progress: 0.0,
            hide_target: 0.0,
            resizing_edge: None,
            panning_start: None,
            hovered_slot_key: None,
            last_hover_preview_key: None,
            recycle_count: 0,
            media_thumb_rgba: None,
            visualizer_bars: Vec::new(),
            marquee_offset: 0.0,
            marquee_last_title: String::new(),
            last_keep_in_recordings: settings.keep_in_recordings,
            dynamic_state: DynamicSurfaceState::NormalWindow,
            press: None,
            drag: None,
            drag_order: None,
            reorder_offsets: HashMap::new(),
            divider_drag: None,
            click_origin: None,
            live_width: None,
            resize_pending: None,
            releasing_capture: false,
            bin_anim: None,
            middle_press_slot: None,
            last_recycle_query: None,
            last_shown_rect: None,
            last_topmost_enforce: Instant::now(),
            icon_override_cache: HashMap::new(),
            media_art_key: String::new(),
            vsync: None,
            frame_stats: FrameStats::default(),
            width_floor: HashMap::new(),
            scale: monitor.scale_factor(),
            pinned_tray_items: Vec::new(),
            appear: HashMap::new(),
            leaving: Vec::new(),
            media_last_playing: None,
            viz_live: false,
            media_tint: None,
            powertoys_exe: None,
            active_exe_name: String::new(),
            active_window_title: String::new(),
            active_app: None,
            top_tray_expanded: false,
            top_tight: Default::default(),
            top_hidden: Default::default(),
            liquid_glass: None,
            liquid_glass_occluded: false,
            liquid_glass_cache: Vec::new(),
        });
        let ptr = (&mut *state as *mut DockState) as isize;
        let hwnd = create_popup_window(DOCK_CLASS, "BBTaskbar Dock", phys, true, true, ptr)?;
        state.hwnd = hwnd;
        state.vsync = Some(VsyncPump::spawn(hwnd));
        state.target = state.ctx.create_hwnd_target(
            hwnd,
            geom.window_rect.width as u32,
            geom.window_rect.height as u32,
        );
        unsafe {
            let aff = if settings.keep_in_recordings {
                WDA_NONE
            } else {
                WDA_EXCLUDEFROMCAPTURE
            };
            let _ = SetWindowDisplayAffinity(hwnd, aff);
        }
        apply_window_backdrop(hwnd, BackdropKind::None, tokens.is_dark, CornerKind::Square);
        strip_dwm_frame(hwnd);
        show_window_topmost(hwnd, phys, false);
        Some(Self { hwnd, state })
    }

    pub fn set_pinned_tray_items(&mut self, items: Vec<crate::platform::tray::TrayAppItem>) {
        self.state.pinned_tray_items = items;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_state(
        &mut self,
        monitor: MonitorInfoData,
        settings: &AppSettings,
        tokens: &ThemeTokens,
        running_apps: &[RunningAppGroup],
        data: &WidgetDataContext<'_>,
        autohide_hidden: bool,
        dynamic_state: DynamicSurfaceState,
    ) {
        self.state.dynamic_state = dynamic_state;
        let top_eff_owned;
        let settings = if self.state.role == BarRole::TopStatusBar {
            top_eff_owned = effective_top_bar_settings(settings);
            &top_eff_owned
        } else {
            settings
        };
        if self.state.last_keep_in_recordings != settings.keep_in_recordings {
            self.state.last_keep_in_recordings = settings.keep_in_recordings;
            unsafe {
                let aff = if settings.keep_in_recordings {
                    WDA_NONE
                } else {
                    WDA_EXCLUDEFROMCAPTURE
                };
                let _ = SetWindowDisplayAffinity(self.hwnd, aff);
            }
        }
        let pack_changed = self.state.settings.theme_pack != settings.theme_pack
            || self.state.settings.theme_application_icons != settings.theme_application_icons;
        if pack_changed {
            self.state.matcher = IconMatcher::load(
                settings.theme_pack.as_deref(),
                settings.theme_application_icons,
            );
            self.state.icon_cache = IconCache::new(160);
            self.state.icon_override_cache.clear();
        }

        self.state.monitor = monitor;
        if self.state.settings.language != settings.language {
            self.state.loc.set_language(&settings.language);
        }
        self.state.settings = settings.clone();
        if let Some(w) = self.state.live_width {
            self.state.settings.dock_width_mode = crate::config::DockWidthMode::Pixels;
            self.state.settings.dock_width_pixels = w;
        }
        self.state.tokens = tokens.clone();
        self.state.hidden_by_autohide = autohide_hidden;
        self.state.visualizer_bars.clone_from(&data.visualizer.bars);
        self.state.active_exe_name = data.active_window_app.to_string();
        self.state.active_window_title = data.active_window_title.to_string();

        if settings.dock_surface.background == crate::config::SurfaceBackground::LiquidGlass {
            if self.state.liquid_glass.is_none() && !self.hwnd.0.is_null() {
                self.state.liquid_glass =
                    crate::render::liquid_glass::LiquidGlassEngine::try_new(self.hwnd);
            }
            if self.state.liquid_glass.as_ref().is_some_and(|lg| lg.lost) {
                // Device removed (driver update, GPU reset): rebuild on the next update.
                self.state.liquid_glass = None;
                self.state.liquid_glass_cache.clear();
            }
            if let Some(ref mut lg) = self.state.liquid_glass {
                lg.set_paused(
                    dynamic_state == DynamicSurfaceState::BatterySaver || autohide_hidden,
                );
                let s = self.state.monitor.scale_factor();
                let mb = self.state.monitor.bounds;
                let wr = self.state.geometry.window_rect.scaled(s);
                lg.request_backdrop(
                    (
                        mb.x.round() as i32,
                        mb.y.round() as i32,
                        mb.right().round() as i32,
                        mb.bottom().round() as i32,
                    ),
                    (
                        wr.x.round() as i32,
                        wr.y.round() as i32,
                        wr.right().round() as i32,
                        wr.bottom().round() as i32,
                    ),
                    self.state.geometry.is_vertical,
                    s,
                );
            }
        } else {
            self.state.liquid_glass = None;
            self.state.liquid_glass_cache.clear();
        }

        // This runs up to ~30x/s while music plays (visualizer wake-ups), so keep it
        // cheap: copy the cover art only when the track/art actually changes.
        let art_key = data
            .media
            .active()
            .map(|a| {
                let (w, h) = a
                    .thumbnail_rgba
                    .as_ref()
                    .map(|t| (t.0, t.1))
                    .unwrap_or((0, 0));
                format!("{}|{}|{}|{w}x{h}", a.id, a.title, a.artist)
            })
            .unwrap_or_default();
        if art_key != self.state.media_art_key {
            self.state.media_art_key = art_key;
            self.state.media_thumb_rgba =
                data.media.active().and_then(|a| a.thumbnail_rgba.clone());
            self.state.marquee_last_title = data
                .media
                .active()
                .map(|a| a.title.clone())
                .unwrap_or_default();
            self.state.marquee_offset = 0.0;
            if let Some(ref mut t) = self.state.target {
                t.invalidate_bitmap("dock_media_art");
            }
        }

        if settings.show_recycle_bin
            && self
                .state
                .last_recycle_query
                .is_none_or(|t| t.elapsed().as_millis() >= 2000)
        {
            let (cnt, _) = query_recycle_bin_items();
            self.state.recycle_count = cnt;
            self.state.last_recycle_query = Some(Instant::now());
        }

        // Where every slot is on screen right now (DIPs along the dock axis), so slots
        // that move because something appeared / went away can glide (FLIP).
        // (rebuild_slots replaces the list wholesale, so the old one is moved, not cloned.)
        let before: Vec<(DockSlot, f32)> = {
            let st = &mut self.state;
            let g = st.geometry.clone();
            let offsets = &st.reorder_offsets;
            std::mem::take(&mut st.slots)
                .into_iter()
                .map(|s| {
                    let off = offsets.get(&s.key).copied().unwrap_or(0.0);
                    let pos = if g.is_vertical {
                        g.window_rect.y + s.rect.y
                    } else {
                        g.window_rect.x + s.rect.x
                    } + off;
                    (s, pos)
                })
                .collect()
        };
        let was_vertical = self.state.geometry.is_vertical;

        rebuild_slots(&mut self.state, running_apps, data);

        self.state.hide_target = if autohide_hidden { 1.0 } else { 0.0 };
        if !settings.animations_enabled {
            self.state.hide_progress = self.state.hide_target;
        }
        if autohide_hidden && self.state.hide_progress >= 0.995 {
            hide_window(self.hwnd);
            self.state.last_shown_rect = None;
            return;
        }

        let old_w = self.state.geometry.window_rect.width;
        let old_h = self.state.geometry.window_rect.height;
        self.state.scale = self.state.monitor.scale_factor();
        self.state.geometry = DockMetrics::compute_geometry(
            settings,
            dock_area(settings, self.state.role, self.state.monitor.dip_bounds()),
            self.state.content_length,
        );
        layout_slots(&mut self.state);
        begin_slot_transitions(&mut self.state, &before, was_vertical);

        if (self.state.hide_progress - self.state.hide_target).abs() > 0.005 {
            start_anim_timer(self.hwnd, &mut self.state);
        }

        let unslid = self.state.geometry.window_rect;
        if (unslid.width - old_w).abs() > 0.5 || (unslid.height - old_h).abs() > 0.5 {
            if let Some(ref mut t) = self.state.target {
                t.resize(unslid.width.max(1.0) as u32, unslid.height.max(1.0) as u32);
            }
        }
        let wr = autohide_slid_rect(
            &self.state.geometry,
            settings.edge,
            self.state.hide_progress,
        );
        // SetWindowPos (with a z-order change) is comparatively expensive for DWM; only
        // issue it when the rect moved, the window was hidden, or once a second to keep
        // the dock above other topmost windows.
        let moved = self.state.last_shown_rect != Some(wr);
        if moved || self.state.last_topmost_enforce.elapsed().as_millis() >= 1000 {
            show_window_topmost(self.hwnd, wr.scaled(self.state.scale), false);
            self.state.last_shown_rect = Some(wr);
            self.state.last_topmost_enforce = Instant::now();
        }
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    /// Bar rect in physical screen pixels.
    /// Fast path for spectrum frames (~30/s while music plays): swap the bars and
    /// repaint, without rebuilding slots or re-measuring anything.
    pub fn set_visualizer_bars(&mut self, bars: &[f32]) {
        if self.state.hidden_by_autohide {
            return;
        }
        self.state.visualizer_bars.clear();
        self.state.visualizer_bars.extend_from_slice(bars);
        // Only the media card changes: invalidate just that region (physical pixels).
        let card = self
            .state
            .slots
            .iter()
            .find(|sl| sl.key == "widget:Media")
            .map(|sl| widget_card_rect(sl.rect).scaled(self.state.scale));
        unsafe {
            match card {
                Some(c) => {
                    let r = windows::Win32::Foundation::RECT {
                        left: c.x.floor() as i32 - 1,
                        top: c.y.floor() as i32 - 1,
                        right: c.right().ceil() as i32 + 1,
                        bottom: c.bottom().ceil() as i32 + 1,
                    };
                    let _ = InvalidateRect(self.hwnd, Some(&r), false);
                }
                None => {
                    let _ = InvalidateRect(self.hwnd, None, false);
                }
            }
        }
    }

    /// Updates the foreground app metadata shown in the top status bar menus.
    pub fn set_active_app(&mut self, app: Option<TopBarActiveApp>) {
        self.state.active_app = app;
    }

    /// Whether a window currently sits behind the bar (Liquid Glass falls back to the
    /// Direct2D glass while it does).
    pub fn set_backdrop_occluded(&mut self, occluded: bool) {
        if self.state.liquid_glass_occluded != occluded {
            self.state.liquid_glass_occluded = occluded;
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    /// Window handle and client-area centre (physical px) of the slot with `key`;
    /// used by `--click-slot` to drive the real click path for automation.
    pub fn slot_click_target(&self, key: &str) -> Option<(HWND, i32, i32)> {
        let s = self.state.slots.iter().find(|s| s.key == key)?;
        let k = self.state.scale;
        Some((
            self.hwnd,
            ((s.rect.x + s.rect.width * 0.5) * k).round() as i32,
            ((s.rect.y + s.rect.height * 0.5) * k).round() as i32,
        ))
    }

    /// Keys of all slots currently on the bar.
    pub fn slot_keys(&self) -> Vec<String> {
        self.state.slots.iter().map(|s| s.key.clone()).collect()
    }

    pub fn bar_screen_rect(&self) -> RectF {
        self.state.geometry.bar_rect.scaled(self.state.scale)
    }

    /// Bounds of the dock's monitor in physical screen pixels.
    pub fn monitor_bounds(&self) -> RectF {
        self.state.monitor.bounds
    }

    /// Screen rect of a slot (e.g. "widget:Media"), spanning the full bar thickness so
    /// anchored flyouts clear the dock surface rather than just the slot.
    /// Apps in the order the dock shows them (for Win+1..0).
    pub fn app_exe_order(&self) -> Vec<String> {
        self.state
            .slots
            .iter()
            .filter_map(|s| match &s.kind {
                SlotKind::App { exe_path, .. } => Some(exe_path.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn slot_anchor(&self, key: &str) -> Option<RectF> {
        if self.state.hidden_by_autohide {
            return None;
        }
        let g = &self.state.geometry;
        let slot = self.state.slots.iter().find(|s| s.key == key)?;
        let x = g.window_rect.x + slot.rect.x;
        let y = g.window_rect.y + slot.rect.y;
        let r = if g.is_vertical {
            RectF::new(g.bar_rect.x, y, g.bar_rect.width, slot.rect.height)
        } else {
            RectF::new(x, g.bar_rect.y, slot.rect.width, g.bar_rect.height)
        };
        Some(r.scaled(self.state.scale))
    }

    pub fn hide(&mut self) {
        hide_window(self.hwnd);
        self.state.last_shown_rect = None;
    }
}

impl Drop for DockWindow {
    fn drop(&mut self) {
        if let Some(ref p) = self.state.vsync {
            p.stop();
        }
        if !self.hwnd.0.is_null() {
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

pub(super) fn rebuild_slots(
    st: &mut DockState,
    running_apps: &[RunningAppGroup],
    data: &WidgetDataContext<'_>,
) {
    let mut slots = Vec::new();
    let icon_slot =
        DockMetrics::icon_size_for(&st.settings) + 12.0 + st.settings.dock_icon_padding as f32;

    if st.settings.start_placement == StartButtonPlacement::Start {
        slots.push(DockSlot {
            key: "start".into(),
            kind: SlotKind::Start,
            base_len: icon_slot,
            rect: RectF::default(),
            scale: 1.0,
        });
    }
    if st.role == BarRole::TopStatusBar {
        let exe_path = st
            .active_app
            .as_ref()
            .map(|a| a.exe_path.clone())
            .unwrap_or_default();
        let raw_name = st
            .active_app
            .as_ref()
            .map(|a| a.app_name.as_str())
            .unwrap_or(data.active_window_app);
        let title = if raw_name.trim().is_empty()
            || raw_name.trim().eq_ignore_ascii_case("explorer")
            || raw_name.trim().eq_ignore_ascii_case("explorer.exe")
        {
            st.loc.get_or("TopMenu_Desktop", "Desktop").to_string()
        } else {
            top_bar_app_title(raw_name)
        };
        let font = st.tokens.interface_font.clone();
        let has_icon = st.settings.top_bar.show_app_icon && !exe_path.is_empty();
        let icon_extra = if has_icon { 18.0 } else { 0.0 };
        let w = st
            .ctx
            .measure_text(&title, &font, TOP_TITLE_SIZE, TextWeight::Bold)
            .min(220.0);
        slots.push(DockSlot {
            key: "apptitle".into(),
            kind: SlotKind::AppTitle { title, exe_path },
            base_len: (w + 16.0 + icon_extra).ceil(),
            rect: RectF::default(),
            scale: 1.0,
        });
        if st.settings.top_bar.show_app_menus {
            for (key, kind, fallback) in [
                ("topmenu:window", TopBarMenuKind::Window, "TopMenu_Window"),
                ("topmenu:view", TopBarMenuKind::View, "TopMenu_View"),
            ] {
                let default_lbl = if kind == TopBarMenuKind::Window {
                    "Window"
                } else {
                    "View"
                };
                let label = st.loc.get_or(fallback, default_lbl).to_string();
                let mw = st
                    .ctx
                    .measure_text(&label, &font, TOP_MENU_SIZE, TextWeight::Normal)
                    .max(24.0);
                slots.push(DockSlot {
                    key: key.into(),
                    kind: SlotKind::TopBarMenu { kind, label },
                    base_len: (mw + 16.0).ceil(),
                    rect: RectF::default(),
                    scale: 1.0,
                });
            }
        }
    }
    if st.role != BarRole::TopStatusBar && st.settings.show_search_button {
        slots.push(DockSlot {
            key: "search".into(),
            kind: SlotKind::Search,
            base_len: icon_slot,
            rect: RectF::default(),
            scale: 1.0,
        });
    }
    if st.settings.show_task_view_button {
        slots.push(DockSlot {
            key: "taskview".into(),
            kind: SlotKind::TaskView,
            base_len: icon_slot,
            rect: RectF::default(),
            scale: 1.0,
        });
    }

    // Pinned + Running apps (skipped on TopStatusBar which renders widgets & system area only)
    let include_apps = st.role == BarRole::PrimaryDock;
    let match_audio = |grp: Option<&RunningAppGroup>, exe: &str| -> (Option<u32>, bool, bool) {
        for s in data.audio_sessions {
            let pid_hit = grp.is_some_and(|g| g.windows.iter().any(|w| w.pid == s.pid));
            let exe_hit = !s.exe_path.is_empty() && s.exe_path.eq_ignore_ascii_case(exe);
            if pid_hit || exe_hit {
                return (Some(s.pid), s.peak > 0.01 && !s.muted, s.muted);
            }
        }
        (None, false, false)
    };
    let mut seen_keys = std::collections::HashSet::new();
    for pin in st.settings.pin_order.iter().filter(|_| include_apps) {
        let low = pin.to_ascii_lowercase();
        let running = running_apps
            .iter()
            .find(|r| r.exe_path.eq_ignore_ascii_case(pin) && !seen_keys.contains(&r.key))
            .cloned();
        if let Some(ref grp) = running {
            seen_keys.insert(grp.key.clone());
        }
        let title = Path::new(pin)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App")
            .to_string();
        let (audio_pid, audio_playing, audio_muted) = match_audio(running.as_ref(), pin);
        slots.push(DockSlot {
            key: format!("app:{low}"),
            kind: SlotKind::App {
                exe_path: pin.clone(),
                aumid: running.as_ref().and_then(|r| r.aumid.clone()),
                title,
                running,
                is_pinned: true,
                audio_pid,
                audio_playing,
                audio_muted,
            },
            base_len: icon_slot,
            rect: RectF::default(),
            scale: 1.0,
        });
    }
    for r in running_apps {
        if seen_keys.contains(&r.key) {
            continue;
        }
        seen_keys.insert(r.key.clone());
        let (audio_pid, audio_playing, audio_muted) = match_audio(Some(r), &r.exe_path);
        slots.push(DockSlot {
            key: format!("app:{}", r.key),
            kind: SlotKind::App {
                exe_path: r.exe_path.clone(),
                aumid: r.aumid.clone(),
                title: r.display_name.clone(),
                running: Some(r.clone()),
                is_pinned: false,
                audio_pid,
                audio_playing,
                audio_muted,
            },
            base_len: icon_slot,
            rect: RectF::default(),
            scale: 1.0,
        });
    }

    // Pinned and running apps share one user-defined order (drag & drop). Apps not in
    // the saved order keep their natural place after the known ones.
    if let Some(ref order) = st.settings.dock_item_order {
        let app_idx: Vec<usize> = (0..slots.len())
            .filter(|&i| matches!(slots[i].kind, SlotKind::App { .. }))
            .collect();
        if app_idx.len() > 1 {
            let rank = |sl: &DockSlot| -> usize {
                if let SlotKind::App { exe_path, .. } = &sl.kind {
                    order
                        .iter()
                        .position(|o| o.eq_ignore_ascii_case(exe_path))
                        .unwrap_or(usize::MAX)
                } else {
                    usize::MAX
                }
            };
            let mut apps: Vec<DockSlot> = app_idx.iter().map(|&i| slots[i].clone()).collect();
            apps.sort_by_key(|a| rank(a)); // stable: unknown apps keep their order
            for (i, a) in app_idx.into_iter().zip(apps) {
                slots[i] = a;
            }
        }
    }

    // Folder Stacks
    let stacks = st
        .settings
        .stack_folders
        .clone()
        .unwrap_or_else(crate::widgets::stacks::default_stack_folders);
    for folder in stacks.into_iter().filter(|_| include_apps) {
        let label = Path::new(&folder)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Stack")
            .to_string();
        slots.push(DockSlot {
            key: format!("stack:{}", folder.to_ascii_lowercase()),
            kind: SlotKind::Stack { folder, label },
            base_len: icon_slot,
            rect: RectF::default(),
            scale: 1.0,
        });
    }

    // Active Widgets (exclude any assigned to Dynamic Island on this monitor when Island is enabled,
    // and defer widgets/tray to TopStatusBar when Dual Bar mode is configured)
    let dual_top_owns_widgets = st.role == BarRole::PrimaryDock
        && st.settings.top_bar.enabled
        && st.settings.top_bar.hide_widgets_on_bottom_dock
        && st.settings.edge != DockEdge::Top;
    let show_widgets = !dual_top_owns_widgets && (st.is_primary || st.settings.secondary_widgets);
    // Card height = slot height (bar - 8) minus the card's vertical inset (6).
    let card_h =
        DockMetrics::compute_bar_thickness(&st.settings, st.monitor.dip_bounds().height) - 14.0;
    if show_widgets {
        for wid in &st.settings.widgets.clone() {
            if st.settings.dynamic_island_enabled {
                if let Some(target_disp) = st.settings.dynamic_island_placements.get(wid) {
                    if target_disp == AppSettings::DYNAMIC_ISLAND_ALL_DISPLAYS
                        || target_disp == &st.monitor.device_name
                    {
                        continue;
                    }
                }
            }
            if wid == "Media" && !st.settings.taskbar_widget_enabled {
                continue;
            }
            if wid == "Media"
                && st.settings.taskbar_widget_hide_completely
                && data.media.active().is_none()
            {
                continue;
            }
            if wid == "Media" && st.settings.taskbar_widget_hide_when_paused {
                let playing = data
                    .media
                    .active()
                    .is_some_and(|m| m.status == crate::media::MediaPlaybackState::Playing);
                if playing {
                    st.media_last_playing = Some(Instant::now());
                }
                let recent = st
                    .media_last_playing
                    .is_some_and(|t| t.elapsed().as_millis() < MEDIA_IDLE_HIDE_MS);
                if !playing && !recent {
                    continue;
                }
            }
            if wid == "Battery" && data.hw.battery_percent.is_none() {
                continue;
            }
            let w_render = format_widget_tile(wid, data);
            let glyph = widget_glyph(&w_render.id, data);
            let columns = widget_columns(&w_render.id, data).unwrap_or_default();
            let is_media = w_render.id == "Media";
            let active = data.media.active();
            let media_active = is_media && active.is_some();
            let media_playing =
                active.is_some_and(|m| m.status == crate::media::MediaPlaybackState::Playing);
            // The visualizer's space is reserved for as long as a media session exists:
            // tying the tile width to live audio made the whole dock jump at every
            // silence (pause, track gap). Only the bars themselves come and go.
            let viz_active = is_media && media_active && st.settings.taskbar_visualizer_enabled;
            if is_media {
                st.viz_live = data.visualizer.has_content;
                st.media_tint = if st.settings.use_album_art_as_accent_color {
                    active
                        .and_then(|m| m.dominant_accent)
                        .and_then(|c| readable_tint(c, st.tokens.is_dark))
                } else {
                    None
                };
            }
            let media_layout = is_media.then_some((
                st.settings.taskbar_widget_controls_enabled && media_active,
                viz_active,
            ));
            let vertical = matches!(st.settings.edge, DockEdge::Left | DockEdge::Right);
            let measured = if st.role == BarRole::TopStatusBar {
                0.0
            } else if vertical {
                let card_w = DockMetrics::compute_bar_thickness(
                    &st.settings,
                    st.monitor.dip_bounds().height,
                ) - 12.0
                    - 4.0;
                vertical_widget_len(&w_render, glyph, &columns, card_w)
            } else if is_media && st.settings.taskbar_widget_fixed_width {
                w_render.desired_width
            } else {
                let w = measure_widget_width(st, &w_render, glyph, &columns, media_layout, card_h);
                if is_media {
                    w
                } else {
                    sticky_width(&mut st.width_floor, wid, w)
                }
            };
            let small = !vertical
                && st
                    .settings
                    .widget_sizes
                    .get(wid.as_str())
                    .is_some_and(|v| v == "small");
            let measured = if small && st.role != BarRole::TopStatusBar {
                card_h + 8.0
            } else {
                measured
            };
            let visual = match w_render.id.as_str() {
                "SunriseSunset" => {
                    let snap = crate::productivity::sunrise::today_solar_snapshot(
                        st.settings.sunrise_lat,
                        st.settings.sunrise_lon,
                    );
                    let sr = crate::productivity::sunrise::format_hours_hhmm(snap.sunrise_hours);
                    let ss = crate::productivity::sunrise::format_hours_hhmm(snap.sunset_hours);
                    let next_time = if snap.polar.is_some() {
                        "—".to_string()
                    } else if snap.next_is_sunset {
                        ss.clone()
                    } else {
                        sr.clone()
                    };
                    let ev = if snap.next_is_sunset {
                        "Sunset"
                    } else {
                        "Sunrise"
                    };
                    let until =
                        crate::productivity::sunrise::format_duration_hm(snap.minutes_until_next);
                    let dl = crate::productivity::sunrise::format_duration_hm(
                        (snap.daylight_hours * 60.0).round() as u32,
                    );
                    let tooltip = match snap.polar {
                        Some(crate::productivity::sunrise::PolarDay::PolarNight) => {
                            "Polar night · the sun does not rise today".to_string()
                        }
                        Some(crate::productivity::sunrise::PolarDay::MidnightSun) => {
                            "Midnight sun · the sun does not set today".to_string()
                        }
                        None => format!("↑ {sr}  ↓ {ss} · {ev} in {until} · {dl} of daylight"),
                    };
                    WidgetVisual::SunriseSunset {
                        arc_progress: snap.arc_progress,
                        is_daytime: snap.is_daytime,
                        next_time,
                        tooltip,
                    }
                }
                "DayProgress" => {
                    let snap = crate::widgets::DayProgressSnapshot::now();
                    let pct_label = format!("{:.0}%", snap.day_frac * 100.0);
                    let left_short =
                        crate::productivity::sunrise::format_duration_hm(snap.remaining_sec / 60);
                    let tooltip = format!(
                        "Day {pct_label} ({left_short} left) · W {:.0}% · Y {:.0}%",
                        snap.week_frac * 100.0,
                        snap.year_frac * 100.0
                    );
                    WidgetVisual::DayProgress {
                        day_frac: snap.day_frac,
                        pct_label,
                        left_short,
                        tooltip,
                    }
                }
                "Stopwatch" => {
                    let sw = data.stopwatch;
                    let state = if sw.running {
                        "Running"
                    } else if sw.elapsed_sec > 0 {
                        "Paused"
                    } else {
                        "Ready"
                    };
                    let tooltip = if sw.laps.is_empty() {
                        format!("Stopwatch · {} ({state})", sw.formatted())
                    } else {
                        format!(
                            "Stopwatch · {} ({state}, {} laps)",
                            sw.formatted(),
                            sw.laps.len()
                        )
                    };
                    WidgetVisual::Stopwatch {
                        running: sw.running,
                        elapsed_sec: sw.elapsed_sec,
                        sweep_frac: (sw.elapsed_sec % 60) as f32 / 60.0,
                        short_time: sw.short_label(),
                        tooltip,
                    }
                }
                "Countdown" => {
                    let cd = data.countdown;
                    let finished = cd.is_finished();
                    let state = if finished {
                        "Finished!"
                    } else if cd.running {
                        "Running"
                    } else if cd.remaining_sec < cd.total_sec {
                        "Paused"
                    } else {
                        "Ready"
                    };
                    let tooltip = format!(
                        "Timer · {} / {} ({state})",
                        cd.formatted(),
                        cd.total_label()
                    );
                    WidgetVisual::Countdown {
                        running: cd.running,
                        finished,
                        remaining_sec: cd.remaining_sec,
                        total_sec: cd.total_sec,
                        remaining_frac: cd.remaining_fraction(),
                        short_time: cd.short_label(),
                        tooltip,
                    }
                }
                "SystemStats" => {
                    let gpu_part = data
                        .hw
                        .gpu_percent
                        .map(|g| format!(" · GPU {g:.0}%"))
                        .unwrap_or_default();
                    let temp_part = data
                        .hw
                        .gpu_temp_c
                        .map(|t| format!(" {t:.0}°C"))
                        .unwrap_or_default();
                    WidgetVisual::SystemStats {
                        cpu_pct: data.hw.cpu_percent,
                        ram_pct: data.hw.ram_percent,
                        tooltip: format!(
                            "CPU {:.0}% · RAM {:.0}%{gpu_part}{temp_part}",
                            data.hw.cpu_percent, data.hw.ram_percent
                        ),
                    }
                }
                "TopCpu" => {
                    let app = if data.top_procs.top_cpu_name.is_empty() {
                        "Idle".into()
                    } else {
                        data.top_procs.top_cpu_name.clone()
                    };
                    let pct = data.top_procs.top_cpu_percent;
                    WidgetVisual::TopCpu {
                        pct,
                        tooltip: format!("Top CPU: {app} ({pct:.1}%)"),
                    }
                }
                "TopRam" => {
                    let app = if data.top_procs.top_ram_name.is_empty() {
                        "RAM".into()
                    } else {
                        data.top_procs.top_ram_name.clone()
                    };
                    let mb = data.top_procs.top_ram_mb;
                    let frac = if data.hw.ram_total_gb > 0.1 {
                        (mb as f32 / (data.hw.ram_total_gb * 1024.0)).clamp(0.0, 1.0)
                    } else {
                        (data.hw.ram_percent / 100.0).clamp(0.0, 1.0)
                    };
                    let compact_val = crate::hardware::processes::format_ram_compact(mb);
                    let full_val = crate::hardware::processes::format_ram_mb(mb);
                    WidgetVisual::TopRam {
                        frac,
                        compact_val,
                        tooltip: format!("Top RAM: {app} ({full_val})"),
                    }
                }
                "Brightness" => WidgetVisual::Brightness {
                    pct: data.brightness_pct,
                    tooltip: format!(
                        "Display Brightness · {}% (Scroll to adjust)",
                        data.brightness_pct
                    ),
                },
                "NetSpeed" => {
                    let down_s = crate::hardware::stats::format_net_speed(data.hw.net_down_bps);
                    let up_s = crate::hardware::stats::format_net_speed(data.hw.net_up_bps);
                    WidgetVisual::NetSpeed {
                        down_compact: crate::hardware::stats::format_net_speed_compact(
                            data.hw.net_down_bps,
                        ),
                        up_compact: crate::hardware::stats::format_net_speed_compact(
                            data.hw.net_up_bps,
                        ),
                        down_active: data.hw.net_down_bps >= 1024,
                        up_active: data.hw.net_up_bps >= 1024,
                        tooltip: format!("↓ {down_s}  ·  ↑ {up_s}"),
                    }
                }
                "Battery" => {
                    let pct = data.hw.battery_percent;
                    let state = if data.hw.battery_charging {
                        "Charging".into()
                    } else if data.hw.energy_saver_active {
                        "Energy Saver".into()
                    } else if let Some(secs) = data.hw.battery_life_secs {
                        format!(
                            "{} left",
                            crate::productivity::sunrise::format_duration_hm(secs / 60)
                        )
                    } else if data.hw.battery_ac_online && pct.is_some_and(|p| p >= 99) {
                        "Fully charged".into()
                    } else if data.hw.battery_ac_online {
                        "Plugged in".into()
                    } else {
                        "AC Power".into()
                    };
                    let tooltip = match pct {
                        Some(p) => format!("Battery {p}% · {state}"),
                        None => format!("Power · {state}"),
                    };
                    WidgetVisual::Battery {
                        pct,
                        charging: data.hw.battery_charging,
                        energy_saver: data.hw.energy_saver_active,
                        tooltip,
                    }
                }
                "BluetoothBattery" => {
                    let first = crate::widgets::featured_wireless(data.wireless);
                    let pct = first.map(|d| d.percent);
                    let is_low = first.is_some_and(|d| d.is_low);
                    let kind_glyph = first
                        .map(|d| crate::widgets::wireless_glyph(d.kind))
                        .unwrap_or(GlyphKind::Bluetooth);
                    // Every device in the tooltip, so hovering answers "how are the
                    // others?" without opening the popover.
                    let tooltip = if data.wireless.is_empty() {
                        "Wireless Devices · None connected".into()
                    } else {
                        data.wireless
                            .iter()
                            .map(|d| format!("{} {}%", d.name, d.percent))
                            .collect::<Vec<_>>()
                            .join("  ·  ")
                    };
                    WidgetVisual::BluetoothBattery {
                        pct,
                        is_low,
                        kind_glyph,
                        count: data.wireless.len(),
                        tooltip,
                    }
                }
                "Storage" => {
                    let first = data.hw.drives.first();
                    let used_frac = first
                        .map(|d| (d.used_percent / 100.0).clamp(0.0, 1.0))
                        .unwrap_or(0.0);
                    let free_compact = first
                        .map(|d| format!("{:.0}G", d.free_gb))
                        .unwrap_or_else(|| "—".into());
                    let tooltip = first
                        .map(|d| {
                            format!(
                                "{} {:.0} GB free / {:.0} GB ({:.0}% used)",
                                d.letter, d.free_gb, d.total_gb, d.used_percent
                            )
                        })
                        .unwrap_or_else(|| "Storage".into());
                    WidgetVisual::Storage {
                        used_frac,
                        free_compact,
                        tooltip,
                    }
                }
                "UsbEject" => {
                    let count = data.usb_drives.len();
                    let first_letter = data
                        .usb_drives
                        .first()
                        .map(|d| format!("{}:", d.letter))
                        .unwrap_or_default();
                    let tooltip = if count > 1 {
                        format!("{count} removable USB drives · Click to eject")
                    } else if let Some(d) = data.usb_drives.first() {
                        if d.volume_name.is_empty() {
                            format!("Safely eject {}", d.label)
                        } else {
                            format!("Safely eject {}", crate::widgets::usb_drive_title(d))
                        }
                    } else {
                        "USB Eject · No removable drives".into()
                    };
                    WidgetVisual::UsbEject {
                        count,
                        first_letter,
                        tooltip,
                    }
                }
                "OnScreenKeyboard" => {
                    let open = crate::platform::shell::is_on_screen_keyboard_open();
                    WidgetVisual::OnScreenKeyboard {
                        open,
                        tooltip: if open {
                            "On-Screen Keyboard (Open · Click to close)".into()
                        } else {
                            "On-Screen Keyboard (Click to open)".into()
                        },
                    }
                }
                "Notifications" => {
                    let dnd_on = st.settings.focus_mode_enabled;
                    WidgetVisual::Notifications {
                        dnd_on,
                        tooltip: if dnd_on {
                            "Notifications · Do Not Disturb On (Win+N)".into()
                        } else {
                            "Notification Center (Win+N)".into()
                        },
                    }
                }
                "VirtualDesktops" => {
                    let index = data.virtual_desktop_index.max(1);
                    let count = data.virtual_desktop_count.max(index);
                    WidgetVisual::VirtualDesktops {
                        index,
                        count,
                        tooltip: format!("Virtual Desktop {index} of {count} (Scroll to switch)"),
                    }
                }
                "PowerMenu" => WidgetVisual::PowerMenu {
                    tooltip: "Power Menu · Lock, Sleep, Restart, Shutdown".into(),
                },
                "AiLimits" => {
                    let mode = st.settings.ai_usage_ring;
                    let mut active: Vec<&crate::hardware::AiQuotaInfo> =
                        data.ai_quotas.iter().filter(|q| q.known()).collect();
                    active.sort_by(|a, b| {
                        b.ring_percent(mode)
                            .partial_cmp(&a.ring_percent(mode))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                    let active_count = active.len();
                    let peak_pct = active
                        .first()
                        .map(|q| q.ring_percent(mode).clamp(0.0, 100.0))
                        .unwrap_or(0.0);
                    let top_bars = active
                        .iter()
                        .take(4)
                        .map(|q| {
                            (
                                q.provider.brand_color(),
                                (q.ring_percent(mode) / 100.0).clamp(0.0, 1.0),
                            )
                        })
                        .collect();
                    let tooltip = if active_count > 0 {
                        let summary: Vec<String> = active
                            .iter()
                            .take(3)
                            .map(|q| {
                                format!(
                                    "{} {:.0}%",
                                    q.provider.short_name(),
                                    q.ring_percent(mode).clamp(0.0, 100.0)
                                )
                            })
                            .collect();
                        format!("AI Quotas · {active_count} active · {}", summary.join(", "))
                    } else {
                        "AI Quotas · No local providers configured".into()
                    };
                    WidgetVisual::AiLimits {
                        peak_pct,
                        active_count,
                        peak_code: active.first().map(|q| q.provider.badge_code()),
                        top_bars,
                        tooltip,
                    }
                }
                other if other.starts_with("AiUsage") => {
                    if let Some(provider) = crate::hardware::AiProviderId::from_widget_id(other) {
                        let mode = st.settings.ai_usage_ring;
                        if let Some(q) = data.ai_quotas.iter().find(|q| q.provider == provider) {
                            let pct = q.ring_percent(mode).clamp(0.0, 100.0);
                            let s_pct = q.session_used_pct.clamp(0.0, 100.0);
                            let w_pct = q.weekly_used_pct.clamp(0.0, 100.0);
                            let tooltip = if q.configured && !q.exact {
                                format!(
                                    "{} · {}",
                                    provider.short_name(),
                                    q.detail_lines.join(" · ")
                                )
                            } else if q.configured {
                                format!(
                                    "{} · 5h {:.0}% · 7d {:.0}% · {}",
                                    provider.short_name(),
                                    s_pct,
                                    w_pct,
                                    q.reset_countdown
                                )
                            } else {
                                format!("{} · Not configured", provider.short_name())
                            };
                            WidgetVisual::AiQuota {
                                code: provider.badge_code(),
                                brand: provider.brand_color(),
                                // Ring and value only for a real figure.
                                single_bar: q.bar_labels().1.is_empty(),
                                configured: q.known(),
                                pct,
                                session_pct: s_pct,
                                weekly_pct: w_pct,
                                tooltip,
                            }
                        } else {
                            WidgetVisual::AiQuota {
                                code: provider.badge_code(),
                                brand: provider.brand_color(),
                                single_bar: false,
                                configured: false,
                                pct: 0.0,
                                session_pct: 0.0,
                                weekly_pct: 0.0,
                                tooltip: format!("{} · Checking…", provider.short_name()),
                            }
                        }
                    } else {
                        WidgetVisual::None
                    }
                }
                "Media" => {
                    let state = if media_playing {
                        "Playing"
                    } else if media_active {
                        "Paused"
                    } else {
                        "Idle"
                    };
                    let tooltip = if media_active {
                        if w_render.secondary.is_empty() {
                            format!("{} ({state})", w_render.primary)
                        } else {
                            format!("{} — {} ({state})", w_render.primary, w_render.secondary)
                        }
                    } else {
                        "No Media Playing".into()
                    };
                    WidgetVisual::Media {
                        active: media_active,
                        playing: media_playing,
                        progress: w_render.progress_frac,
                        tooltip,
                    }
                }
                "Audio" => {
                    let pct = (data.master_volume * 100.0).round() as i32;
                    // Only real audio gear: a low mouse battery has no place on the
                    // volume tile.
                    let bt_dev = crate::widgets::audio_output_device(data.wireless);
                    let bt_is_low = bt_dev.is_some_and(|d| d.is_low);
                    let bt_part = bt_dev
                        .map(|d| format!(" · {} {}%", d.name, d.percent))
                        .unwrap_or_default();
                    let mic_part = if data.mic_muted {
                        " · Mic Muted"
                    } else {
                        " · Mic Live"
                    };
                    let base = if data.master_muted {
                        "Master Volume: Muted".to_string()
                    } else {
                        format!("Master Volume: {pct}%")
                    };
                    WidgetVisual::Audio {
                        volume: data.master_volume.clamp(0.0, 1.0),
                        muted: data.master_muted,
                        mic_muted: data.mic_muted,
                        bt_is_low,
                        device_glyph: bt_dev.map(|d| crate::widgets::wireless_glyph(d.kind)),
                        tooltip: format!("{base}{bt_part}{mic_part} (Click for mixer)"),
                    }
                }
                "Microphone" => WidgetVisual::Microphone {
                    muted: data.mic_muted,
                    tooltip: if data.mic_muted {
                        "Microphone: Muted (Click to unmute)".into()
                    } else {
                        "Microphone: Live (Click to mute)".into()
                    },
                },
                "QuickSettings" => {
                    let vol_s = if data.master_muted {
                        "Muted".into()
                    } else {
                        format!("{:.0}%", (data.master_volume * 100.0).round())
                    };
                    let dnd_on = st.settings.focus_mode_enabled;
                    WidgetVisual::QuickSettings {
                        night_light_on: data.night_light_on,
                        dnd_on,
                        master_muted: data.master_muted,
                        tooltip: format!(
                            "Quick Settings · Vol {vol_s} · Night {} · DND {}",
                            if data.night_light_on { "On" } else { "Off" },
                            if dnd_on { "On" } else { "Off" }
                        ),
                    }
                }
                "NightLight" => WidgetVisual::NightLight {
                    enabled: data.night_light_on,
                    tooltip: if data.night_light_on {
                        "Night Light: On (Click to turn off)".into()
                    } else {
                        "Night Light: Off (Click to turn on)".into()
                    },
                },
                "DoNotDisturb" => {
                    let enabled = st.settings.focus_mode_enabled;
                    WidgetVisual::DoNotDisturb {
                        enabled,
                        tooltip: if enabled {
                            "Do Not Disturb: On (Click to allow alerts)".into()
                        } else {
                            "Do Not Disturb: Off (Click to mute alerts)".into()
                        },
                    }
                }
                "KeyboardLayout" => {
                    let code = w_render.primary.clone();
                    let name = crate::hardware::stats::keyboard_layout_name_for_code(&code);
                    WidgetVisual::KeyboardLayout {
                        tooltip: format!(
                            "Keyboard: {code} ({name}) · Click for layouts · Scroll to switch"
                        ),
                        code,
                    }
                }
                "Focus" => {
                    let is_break =
                        matches!(data.focus.phase, crate::widgets::focus::FocusPhase::Break);
                    let state = if data.focus.running {
                        "Running"
                    } else {
                        "Paused"
                    };
                    WidgetVisual::Focus {
                        running: data.focus.running,
                        is_break,
                        progress: data.focus.progress().clamp(0.0, 1.0),
                        short_time: data.focus.short_label(),
                        session_index: data.focus.session_index.max(1) as u32,
                        total_sessions: data.focus.total_sessions.max(1) as u32,
                        tooltip: format!(
                            "Focus Timer · {} · {} ({state})",
                            data.focus.formatted(),
                            data.focus.session_label()
                        ),
                    }
                }
                "ScreenTime" => {
                    let total = data.screen_time.today_total_secs();
                    let top = data.screen_time.top_apps(1);
                    let top_part = top
                        .first()
                        .map(|(app, s)| {
                            let mins = s / 60;
                            format!(" · Top: {app} ({mins}m)")
                        })
                        .unwrap_or_default();
                    WidgetVisual::ScreenTime {
                        daily_frac: (total as f32 / (8.0 * 3600.0)).clamp(0.0, 1.0),
                        compact_total: data.screen_time.formatted_compact(),
                        tooltip: format!(
                            "Screen Time Today: {}{top_part}",
                            data.screen_time.formatted_total()
                        ),
                    }
                }
                "Todos" => {
                    let done = data.todos.iter().filter(|t| t.done).count();
                    let total = data.todos.len();
                    let open = total.saturating_sub(done);
                    let next = data
                        .todos
                        .iter()
                        .find(|t| !t.done)
                        .map(|t| format!(" · Next: {}", t.text))
                        .unwrap_or_default();
                    WidgetVisual::Todos {
                        open,
                        total,
                        frac: if total > 0 {
                            (done as f32 / total as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        },
                        tooltip: format!("Reminders · {open} open / {total} total{next}"),
                    }
                }
                "Notes" => {
                    let count = data.notes.len();
                    let prev = data
                        .notes
                        .first()
                        .map(|n| format!(" · {}", n.text))
                        .unwrap_or_else(|| " · Click to add note".into());
                    WidgetVisual::Notes {
                        count,
                        tooltip: format!("Quick Notes ({count}){prev}"),
                    }
                }
                "Calendar" => {
                    use chrono::Datelike;
                    let now_ep = chrono::Utc::now().timestamp();
                    let day_num = chrono::Local::now().day();
                    if let Some(ev) = crate::productivity::calendar::next_upcoming_event(
                        data.calendar_events,
                        now_ep,
                    ) {
                        let happening_now =
                            crate::productivity::calendar::is_event_live(ev, now_ep);
                        let mins = (ev.start_epoch - now_ep) / 60;
                        let soon = !happening_now && (0..=15).contains(&mins);
                        let eta = crate::productivity::calendar::format_time_until(
                            ev.start_epoch,
                            now_ep,
                            data.settings.clock_24_hour,
                        );
                        WidgetVisual::Calendar {
                            has_event: true,
                            happening_now,
                            soon,
                            day_num,
                            tooltip: format!("Next: {} ({eta})", ev.title),
                        }
                    } else {
                        WidgetVisual::Calendar {
                            has_event: false,
                            happening_now: false,
                            soon: false,
                            day_num,
                            tooltip: "Calendar · No upcoming events".into(),
                        }
                    }
                }
                "RecentFiles" => WidgetVisual::RecentFiles {
                    tooltip: "Recent Files · Click to view recent documents".into(),
                },
                "ActiveWindow" => {
                    let is_desktop = data.active_window_app.trim().is_empty();
                    let raw = if is_desktop {
                        "DT"
                    } else {
                        data.active_window_app.trim()
                    };
                    let monogram: String = raw
                        .chars()
                        .filter(|c| c.is_alphanumeric())
                        .take(2)
                        .collect::<String>()
                        .to_ascii_uppercase();
                    let monogram = if monogram.is_empty() {
                        "WN".into()
                    } else {
                        monogram
                    };
                    let tooltip = if is_desktop {
                        "Active Window: Desktop".into()
                    } else if data.active_window_title.is_empty() {
                        format!("{} (Click to Maximize / Restore)", data.active_window_app)
                    } else {
                        format!(
                            "{} — {} (Click to Maximize / Restore)",
                            data.active_window_app, data.active_window_title
                        )
                    };
                    WidgetVisual::ActiveWindow {
                        monogram,
                        is_desktop,
                        tooltip,
                    }
                }
                "ClipboardQuick" => {
                    let has_text = !data.clipboard_preview.is_empty();
                    let tooltip = if has_text {
                        format!(
                            "Clipboard: {} (Click to inspect · Win+V)",
                            data.clipboard_preview
                        )
                    } else {
                        "Clipboard: Empty (Click for history · Win+V)".into()
                    };
                    WidgetVisual::ClipboardQuick { has_text, tooltip }
                }
                "Screenshot" => WidgetVisual::Screenshot {
                    tooltip: "Screen Snip · Click to capture region (Win+Shift+S)".into(),
                },
                "PowerToys" => {
                    let installed = crate::platform::powertoys::is_powertoys_installed();
                    let awake_on = crate::platform::powertoys::is_always_awake_enabled();
                    let awake_part = if awake_on { " · Always Awake ON" } else { "" };
                    WidgetVisual::PowerToys {
                        installed,
                        awake_on,
                        tooltip: if installed {
                            format!("PowerToys Hub · Connected{awake_part} (Click for tools)")
                        } else {
                            format!("PowerToys Hub · Not installed{awake_part} (Click for tools)")
                        },
                    }
                }
                "Crypto" => {
                    if let Some(first) = data.market.crypto.first() {
                        let sym = first.symbol.trim_end_matches("USDT").to_string();
                        let price_short = crate::hardware::market::format_crypto_price(first.price);
                        let lines: Vec<String> = data
                            .market
                            .crypto
                            .iter()
                            .take(4)
                            .map(|c| {
                                format!(
                                    "{} {} ({:+.1}%)",
                                    c.symbol.trim_end_matches("USDT"),
                                    crate::hardware::market::format_crypto_price(c.price),
                                    c.change_24h_pct
                                )
                            })
                            .collect();
                        WidgetVisual::Crypto {
                            sym,
                            price_short,
                            change_pct: first.change_24h_pct,
                            has_data: true,
                            tooltip: format!("Crypto · {}", lines.join(" · ")),
                        }
                    } else {
                        WidgetVisual::Crypto {
                            sym: "BTC".into(),
                            price_short: "—".into(),
                            change_pct: 0.0,
                            has_data: false,
                            tooltip: "Crypto · Fetching Binance prices…".into(),
                        }
                    }
                }
                "Currency" => {
                    let from = st.settings.currency_from.clone();
                    let to = st.settings.currency_to.clone();
                    let amt = st.settings.currency_amount;
                    let (converted_short, has_rate, tooltip) = match data.market.currency_rate {
                        Some(r) => {
                            let val = amt * r;
                            let short = if val >= 100.0 {
                                format!("{val:.0}")
                            } else {
                                format!("{val:.1}")
                            };
                            (
                                short,
                                true,
                                format!("{amt:.0} {from} = {val:.2} {to} (1 {from} = {r:.4} {to})"),
                            )
                        }
                        None => (
                            "—".into(),
                            false,
                            format!("{amt:.0} {from} → {to} · Fetching rate…"),
                        ),
                    };
                    WidgetVisual::Currency {
                        from,
                        converted_short,
                        has_rate,
                        tooltip,
                    }
                }
                "GitHubActivity" => {
                    let user = st.settings.github_username.trim();
                    let connected = !user.is_empty();
                    let push_count = data.market.github_push_count;
                    let tooltip = if !connected {
                        "GitHub Activity · Set username in settings".into()
                    } else if data.market.github_summary.is_empty() {
                        format!("GitHub @{user} · Loading events…")
                    } else if let Some(ev) = data.market.github_events.first() {
                        format!(
                            "GitHub · {} · Latest: {} in {}",
                            data.market.github_summary, ev.kind, ev.repo
                        )
                    } else {
                        format!("GitHub · {}", data.market.github_summary)
                    };
                    WidgetVisual::GitHubActivity {
                        connected,
                        push_count,
                        tooltip,
                    }
                }
                "ColorPicker" => {
                    let clip = data.clipboard_preview.trim();
                    let swatch = if clip.len() == 7 && clip.starts_with('#') {
                        crate::theme::ColorRgba::from_hex(clip)
                    } else {
                        None
                    };
                    let tooltip = if swatch.is_some() {
                        format!(
                            "Color Picker · {} on clipboard (Click to pick)",
                            clip.to_ascii_uppercase()
                        )
                    } else {
                        "Color Picker · Click to sample color (#HEX)".into()
                    };
                    WidgetVisual::ColorPicker { swatch, tooltip }
                }
                "CustomScript" => {
                    let out = data.custom_script;
                    let has_error = out.last_error.is_some()
                        || out.state.as_deref() == Some("err")
                        || out.state.as_deref() == Some("error");
                    let accent = out
                        .color_hex
                        .as_deref()
                        .and_then(crate::theme::ColorRgba::from_hex)
                        .or(match out.state.as_deref() {
                            Some("ok") | Some("good") => Some(st.tokens.success),
                            Some("warn") | Some("warning") => Some(st.tokens.warning),
                            Some("err") | Some("error") => Some(st.tokens.danger),
                            _ => None,
                        });
                    let tip = if let Some(ref e) = out.last_error {
                        format!("Script Error: {e}")
                    } else if !out.tooltip.is_empty() {
                        out.tooltip.clone()
                    } else if !out.primary.is_empty() {
                        format!("{} · {}", out.primary, out.secondary)
                    } else {
                        "Custom Script · Click to view or configure".into()
                    };
                    WidgetVisual::CustomScript {
                        accent,
                        has_error,
                        // A failed run's last progress value is stale; drop it.
                        progress: out.progress.filter(|_| out.last_error.is_none()),
                        tooltip: tip,
                    }
                }
                _ => WidgetVisual::None,
            };
            let measured = if st.role == BarRole::TopStatusBar {
                measure_widget_compact(
                    st,
                    &w_render,
                    glyph,
                    &columns,
                    media_active,
                    viz_active,
                    &visual,
                )
            } else {
                measured
            };
            slots.push(DockSlot {
                key: format!("widget:{wid}"),
                kind: SlotKind::Widget {
                    id: w_render.id,
                    primary: w_render.primary,
                    secondary: w_render.secondary,
                    progress: w_render.progress_frac,
                    glyph,
                    columns,
                    media_active,
                    media_playing,
                    viz_active,
                    visual,
                },
                base_len: measured,
                rect: RectF::default(),
                scale: 1.0,
            });
        }
    }

    if st.settings.start_placement == StartButtonPlacement::End {
        slots.push(DockSlot {
            key: "start".into(),
            kind: SlotKind::Start,
            base_len: icon_slot,
            rect: RectF::default(),
            scale: 1.0,
        });
    }

    if st.role == BarRole::TopStatusBar {
        if st.settings.top_bar.collapsible_tray && !st.pinned_tray_items.is_empty() {
            if st.top_tray_expanded {
                for item in &st.pinned_tray_items {
                    slots.push(DockSlot {
                        key: format!("traypin:{}", item.id),
                        kind: SlotKind::TrayPin { item: item.clone() },
                        base_len: (icon_slot * 0.80).max(26.0),
                        rect: RectF::default(),
                        scale: 1.0,
                    });
                }
            }
            slots.push(DockSlot {
                key: "toptray:toggle".into(),
                kind: SlotKind::TopTrayToggle {
                    expanded: st.top_tray_expanded,
                },
                base_len: 20.0,
                rect: RectF::default(),
                scale: 1.0,
            });
        } else {
            for item in &st.pinned_tray_items {
                slots.push(DockSlot {
                    key: format!("traypin:{}", item.id),
                    kind: SlotKind::TrayPin { item: item.clone() },
                    base_len: (icon_slot * 0.80).max(26.0),
                    rect: RectF::default(),
                    scale: 1.0,
                });
            }
        }
        if st.settings.show_tray_button {
            slots.push(DockSlot {
                key: "tray".into(),
                kind: SlotKind::Tray,
                base_len: 28.0,
                rect: RectF::default(),
                scale: 1.0,
            });
        }
        let dnd_on = st.settings.focus_mode_enabled;
        let status_count =
            (dnd_on as usize) + (data.night_light_on as usize) + (data.mic_muted as usize);
        if st.settings.top_bar.show_status_indicators && status_count > 0 {
            let status_w = (status_count as f32 * 16.0 + 10.0).max(26.0);
            slots.push(DockSlot {
                key: "topbar:status".into(),
                kind: SlotKind::TopBarStatus {
                    dnd_on,
                    night_light_on: data.night_light_on,
                    mic_muted: data.mic_muted,
                },
                base_len: status_w,
                rect: RectF::default(),
                scale: 1.0,
            });
        }
        if st.settings.show_search_button {
            slots.push(DockSlot {
                key: "search".into(),
                kind: SlotKind::Search,
                base_len: 28.0,
                rect: RectF::default(),
                scale: 1.0,
            });
        }
        if st.settings.show_quick_settings_button {
            slots.push(DockSlot {
                key: "quicksettings".into(),
                kind: SlotKind::QuickSettingsCluster {
                    wifi_on: crate::hardware::quick_settings::is_wifi_connected(),
                    master_volume: data.master_volume,
                    master_muted: data.master_muted,
                    battery_pct: data.hw.battery_percent,
                    battery_charging: data.hw.battery_charging,
                    energy_saver: data.hw.energy_saver_active,
                    night_light_on: data.night_light_on,
                },
                base_len: if data.hw.battery_percent.is_some() {
                    114.0
                } else {
                    70.0
                },
                rect: RectF::default(),
                scale: 1.0,
            });
        }
        if st.settings.top_bar.effective_zone("Clock") == TopBarZone::Right {
            if let Some(pos) = slots.iter().position(|s| s.key == "widget:Clock") {
                let clock_slot = slots.remove(pos);
                slots.push(clock_slot);
            }
        }
    } else {
        if !dual_top_owns_widgets && st.settings.show_quick_settings_button {
            slots.push(DockSlot {
                key: "quicksettings".into(),
                kind: SlotKind::QuickSettingsCluster {
                    wifi_on: crate::hardware::quick_settings::is_wifi_connected(),
                    master_volume: data.master_volume,
                    master_muted: data.master_muted,
                    battery_pct: data.hw.battery_percent,
                    battery_charging: data.hw.battery_charging,
                    energy_saver: data.hw.energy_saver_active,
                    night_light_on: data.night_light_on,
                },
                base_len: if matches!(st.settings.edge, DockEdge::Left | DockEdge::Right) {
                    icon_slot
                } else if data.hw.battery_percent.is_some() {
                    118.0
                } else {
                    80.0
                },
                rect: RectF::default(),
                scale: 1.0,
            });
        }

        if !dual_top_owns_widgets && st.settings.show_tray_button {
            slots.push(DockSlot {
                key: "tray".into(),
                kind: SlotKind::Tray,
                base_len: 30.0,
                rect: RectF::default(),
                scale: 1.0,
            });
        }

        for item in st
            .pinned_tray_items
            .iter()
            .filter(|_| !dual_top_owns_widgets)
        {
            slots.push(DockSlot {
                key: format!("traypin:{}", item.id),
                kind: SlotKind::TrayPin { item: item.clone() },
                base_len: (icon_slot * 0.80).max(28.0),
                rect: RectF::default(),
                scale: 1.0,
            });
        }
    }

    if st.settings.show_recycle_bin {
        slots.push(DockSlot {
            key: "bin".into(),
            kind: SlotKind::RecycleBin {
                count: st.state_recycle_count_safe(),
            },
            base_len: icon_slot,
            rect: RectF::default(),
            scale: 1.0,
        });
    }

    if st.settings.show_desktop_button {
        slots.push(DockSlot {
            key: "peek".into(),
            kind: SlotKind::ShowDesktop,
            base_len: 30.0,
            rect: RectF::default(),
            scale: 1.0,
        });
    }

    let has_left = slots.iter().any(|s| !is_right_pill(&s.kind));
    let has_right = slots.iter().any(|s| is_right_pill(&s.kind));
    let split_gap = section_gap(&st.settings, st.geometry.is_vertical, has_left && has_right);
    st.content_length =
        (slots.iter().map(|s| s.base_len + 4.0).sum::<f32>() + split_gap).max(120.0);
    st.slots = slots;
    if let Some((group, ref order, since)) = st.drag_order {
        let settled = st.drag.is_none()
            && (group_keys(&st.slots, group) == *order || since.elapsed().as_secs() >= 3);
        if settled {
            st.drag_order = None;
        } else {
            let order = order.clone();
            apply_group_order(&mut st.slots, group, &order);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DragGroup {
    Pinned,
    Widget,
}

pub(super) struct PressState {
    pub(super) key: String,
    pub(super) x: f32,
    pub(super) y: f32,
}

pub(super) struct DragState {
    pub(super) key: String,
    pub(super) group: DragGroup,
    /// Cursor offset inside the grabbed slot along the dock axis.
    pub(super) grab: f32,
    /// Cursor position along the dock axis.
    pub(super) pos: f32,
    /// True when a pinned app has been pulled away from the bar far enough to unpin on release.
    pub(super) unpin_armed: bool,
}

thread_local! {
    /// (frames, background s, slots s, EndDraw s) — diagnostics only.
    static PAINT_PROFILE: std::cell::RefCell<(u32, f64, f64, f64)> =
        const { std::cell::RefCell::new((0, 0.0, 0.0, 0.0)) };
}

/// Duration of the recycle-bin "gulp" after a drop.
const BIN_ANIM_MS: u128 = 950;

/// Distance (DIP) the cursor must travel before a press turns into a drag.
const DRAG_THRESHOLD: f32 = 6.0;

pub(super) fn drag_group(kind: &SlotKind) -> Option<DragGroup> {
    match kind {
        SlotKind::App { .. } => Some(DragGroup::Pinned),
        SlotKind::Widget { .. } => Some(DragGroup::Widget),
        _ => None,
    }
}

fn axis_of(st: &DockState, x: f32, y: f32) -> f32 {
    if st.geometry.is_vertical {
        y
    } else {
        x
    }
}

fn slot_axis(st: &DockState, r: RectF) -> (f32, f32) {
    if st.geometry.is_vertical {
        (r.y, r.height)
    } else {
        (r.x, r.width)
    }
}

/// Reorders the slots of `group` in place to follow `order` (keys), leaving every
/// other slot where it is.
fn apply_group_order(slots: &mut [DockSlot], group: DragGroup, order: &[String]) {
    let idx: Vec<usize> = (0..slots.len())
        .filter(|&i| drag_group(&slots[i].kind) == Some(group))
        .collect();
    if idx.len() < 2 {
        return;
    }
    let mut members: Vec<DockSlot> = idx.iter().map(|&i| slots[i].clone()).collect();
    members.sort_by_key(|m| order.iter().position(|k| k == &m.key).unwrap_or(usize::MAX));
    for (slot_i, m) in idx.into_iter().zip(members) {
        slots[slot_i] = m;
    }
}

fn group_keys(slots: &[DockSlot], group: DragGroup) -> Vec<String> {
    slots
        .iter()
        .filter(|s| drag_group(&s.kind) == Some(group))
        .map(|s| s.key.clone())
        .collect()
}

/// Divider between the app strip and the widget strip (single-pill docks), as a
/// position along the dock's main axis (x when horizontal, y when vertical).
pub(super) fn divider_pos(st: &DockState) -> Option<f32> {
    if st.settings.layout == DockLayout::Split || st.role == BarRole::TopStatusBar {
        return None;
    }
    let i = st.slots.iter().position(|s| is_right_pill(&s.kind))?;
    if i == 0 {
        return None;
    }
    let (a, b) = (st.slots[i - 1].rect, st.slots[i].rect);
    Some(if st.geometry.is_vertical {
        (a.bottom() + b.y) * 0.5
    } else {
        (a.right() + b.x) * 0.5
    })
}

pub(super) fn over_divider(st: &DockState, px: f32, py: f32) -> bool {
    if st.role == BarRole::TopStatusBar {
        return false;
    }
    let Some(d) = divider_pos(st) else {
        return false;
    };
    let g = &st.geometry;
    if g.is_vertical {
        let bar_lx = g.bar_rect.x - g.window_rect.x;
        (py - d).abs() <= 5.0 && px >= bar_lx && px <= bar_lx + g.bar_rect.width
    } else {
        let bar_ly = g.bar_rect.y - g.window_rect.y;
        (px - d).abs() <= 5.0 && py >= bar_ly && py <= bar_ly + g.bar_rect.height
    }
}

pub(super) fn over_resize_edge(st: &DockState, px: f32, py: f32) -> Option<bool> {
    if st.geometry.is_vertical || st.settings.layout == DockLayout::FullWidth {
        return None;
    }
    let g = &st.geometry;
    let bar_lx = g.bar_rect.x - g.window_rect.x;
    let bar_rx = bar_lx + g.bar_rect.width;
    let bar_ly = g.bar_rect.y - g.window_rect.y;
    if py < bar_ly || py > bar_ly + g.bar_rect.height {
        return None;
    }
    if (px - bar_lx).abs() <= 5.0 {
        Some(true)
    } else if (px - bar_rx).abs() <= 5.0 {
        Some(false)
    } else {
        None
    }
}

/// Moves the dragged item to the position under the cursor, animating the others.
fn update_drag(st: &mut DockState) {
    let Some(ref d) = st.drag else {
        return;
    };
    let (key, group, grab, pos) = (d.key.clone(), d.group, d.grab, d.pos);
    let Some(dragged) = st.slots.iter().find(|s| s.key == key).cloned() else {
        return;
    };
    let (_, len) = slot_axis(st, dragged.rect);
    let center = pos - grab + len * 0.5;
    let current = group_keys(&st.slots, group);
    let others: Vec<&DockSlot> = st
        .slots
        .iter()
        .filter(|s| drag_group(&s.kind) == Some(group) && s.key != key)
        .collect();
    let insert_at = others
        .iter()
        .filter(|s| {
            let (a, l) = slot_axis(st, s.rect);
            a + l * 0.5 < center
        })
        .count();
    let mut order: Vec<String> = others.iter().map(|s| s.key.clone()).collect();
    order.insert(insert_at.min(order.len()), key.clone());
    if order == current {
        return;
    }
    // FLIP: remember where everything was, reorder, then offset by the difference.
    let before: HashMap<String, f32> = st
        .slots
        .iter()
        .map(|s| (s.key.clone(), slot_axis(st, s.rect).0))
        .collect();
    apply_group_order(&mut st.slots, group, &order);
    st.drag_order = Some((group, order, Instant::now()));
    layout_slots(st);
    let after: Vec<(String, f32)> = st
        .slots
        .iter()
        .map(|s| (s.key.clone(), slot_axis(st, s.rect).0))
        .collect();
    for (k, new_a) in after {
        if k == key {
            continue;
        }
        if let Some(old_a) = before.get(&k) {
            let delta = old_a - new_a;
            if delta.abs() > 0.5 {
                *st.reorder_offsets.entry(k).or_insert(0.0) += delta;
            }
        }
    }
}

/// Applies the width being dragged right away: geometry, window and repaint happen
/// locally on every mouse move; the setting is saved once on release.
fn apply_live_width(st: &mut DockState) {
    let Some(w) = st.live_width else {
        return;
    };
    st.settings.dock_width_mode = crate::config::DockWidthMode::Pixels;
    st.settings.dock_width_pixels = w;
    let old = st.geometry.window_rect;
    st.geometry = DockMetrics::compute_geometry(
        &st.settings,
        dock_area(&st.settings, st.role, st.monitor.dip_bounds()),
        st.content_length,
    );
    layout_slots(st);
    let wr = st.geometry.window_rect;
    if (wr.width - old.width).abs() > 0.5 || (wr.height - old.height).abs() > 0.5 {
        if let Some(ref mut t) = st.target {
            t.resize(wr.width.max(1.0) as u32, wr.height.max(1.0) as u32);
        }
    }
    show_window_topmost(st.hwnd, wr.scaled(st.scale), false);
    st.last_shown_rect = Some(wr);
    unsafe {
        let _ = InvalidateRect(st.hwnd, None, false);
        let _ = windows::Win32::Graphics::Gdi::UpdateWindow(st.hwnd);
    }
}

/// Persists the order produced by a finished drag.
fn commit_drag(st: &mut DockState) {
    let Some(d) = st.drag.take() else {
        return;
    };
    if d.unpin_armed {
        if let Some(exe) = st.slots.iter().find_map(|s| {
            if s.key == d.key {
                if let SlotKind::App {
                    exe_path,
                    is_pinned: true,
                    ..
                } = &s.kind
                {
                    return Some(exe_path.clone());
                }
            }
            None
        }) {
            st.drag_order = None;
            let _ = st.action_tx.send(DockAction::UnpinApp(exe));
            return;
        }
    }
    match d.group {
        DragGroup::Pinned => {
            let order: Vec<String> = st
                .slots
                .iter()
                .filter_map(|s| match &s.kind {
                    SlotKind::App { exe_path, .. } => Some(exe_path.clone()),
                    _ => None,
                })
                .collect();
            let _ = st.action_tx.send(DockAction::SetAppOrder(order));
        }
        DragGroup::Widget => {
            let order: Vec<String> = st
                .slots
                .iter()
                .filter_map(|s| s.key.strip_prefix("widget:").map(|w| w.to_string()))
                .collect();
            let action = if st.role == BarRole::TopStatusBar {
                DockAction::SetTopBarWidgetOrder(order)
            } else {
                DockAction::SetWidgetOrder(order)
            };
            let _ = st.action_tx.send(action);
        }
    }
    // Keep showing the new order until the saved settings come back around.
    if let Some((_, _, ref mut t)) = st.drag_order {
        *t = Instant::now();
    }
}

/// Extra space between the app strip and the widget strip: a pill gap in Split layout,
/// room for a hairline divider otherwise.
/// Computes the dock window rect interpolated along its screen edge for smooth
/// auto-hide slide animations (`progress = 0.0` visible, `1.0` slid off-screen).
pub fn autohide_slid_rect(g: &DockGeometry, edge: DockEdge, progress: f32) -> RectF {
    let p = progress.clamp(0.0, 1.0);
    if p <= 0.0001 {
        return g.window_rect;
    }
    let slide = g.bar_thickness + g.bottom_gap.max(g.top_gap) + 12.0;
    let d = slide * p;
    let mut r = g.window_rect;
    match edge {
        DockEdge::Bottom => r.y += d,
        DockEdge::Top => r.y -= d,
        DockEdge::Left => r.x -= d,
        DockEdge::Right => r.x += d,
    }
    r
}

pub(super) fn section_gap(settings: &AppSettings, _is_vertical: bool, has_both: bool) -> f32 {
    if !has_both {
        0.0
    } else if settings.layout == DockLayout::Split {
        16.0
    } else {
        8.0
    }
}

pub(super) fn is_right_pill(k: &SlotKind) -> bool {
    matches!(
        k,
        SlotKind::Widget { .. }
            | SlotKind::QuickSettingsCluster { .. }
            | SlotKind::Tray
            | SlotKind::TrayPin { .. }
            | SlotKind::TopTrayToggle { .. }
            | SlotKind::TopBarStatus { .. }
            | SlotKind::RecycleBin { .. }
            | SlotKind::ShowDesktop
    )
}

impl DockState {
    fn state_recycle_count_safe(&self) -> u64 {
        self.recycle_count
    }
}

pub(super) fn layout_slots(st: &mut DockState) {
    let g = &st.geometry;
    let bar_local_x = g.bar_rect.x - g.window_rect.x;
    let bar_local_y = g.bar_rect.y - g.window_rect.y;
    let is_vert = g.is_vertical;
    let overflow_h = dock_overflows(st);
    let g = &st.geometry;
    let pad = if overflow_h { 24.0f32 } else { 10.0f32 };
    let gap = 4.0f32;

    let count = st.slots.len();
    let mut scales = vec![1.0f64; count];
    let mut bases = vec![0.0f64; count];
    let mut extras = vec![0.0f64; count];

    let pointer_axis = st.pointer_pos.map(|(px, py)| if is_vert { py } else { px });

    let max_scale =
        if st.settings.magnification_enabled && !is_vert && st.role != BarRole::TopStatusBar {
            1.38
        } else {
            1.0
        };

    // First pass nominal centers to compute target fisheye scales
    let container_len = if is_vert {
        g.bar_rect.height
    } else {
        g.bar_rect.width
    } - pad * 2.0;
    let align_off = DockMetrics::align_offset(
        st.settings.content_alignment,
        container_len,
        st.content_length,
    );
    st.scroll_offset =
        DockMetrics::clamp_scroll(st.scroll_offset, st.content_length, container_len);

    let mut cursor =
        if is_vert { bar_local_y } else { bar_local_x } + pad + align_off - st.scroll_offset;
    for (i, slot) in st.slots.iter().enumerate() {
        bases[i] = slot.base_len as f64;
        let center = cursor + slot.base_len * 0.5;
        let target_scale = match (&slot.kind, pointer_axis) {
            (SlotKind::Widget { .. }, _)
            | (SlotKind::ShowDesktop, _)
            | (SlotKind::Tray, _)
            | (SlotKind::TopTrayToggle { .. }, _)
            | (SlotKind::TopBarStatus { .. }, _) => 1.0,
            (_, Some(pa)) => FisheyeLayout::compute_target_scale(
                (pa - center) as f64,
                (g.icon_size * 2.6) as f64,
                max_scale,
            ),
            (_, None) => 1.0,
        };
        let spring = st
            .springs
            .entry(slot.key.clone())
            .or_insert_with(|| SpringScalar::new(1.0, max_scale));
        spring.max_val = max_scale;
        spring.set_target(target_scale);
        scales[i] = spring.value;
        cursor += slot.base_len + gap;
    }

    let available_expansion = (container_len - st.content_length).max(0.0) as f64;
    let total_extra =
        FisheyeLayout::compute_slot_extras(&scales, &bases, available_expansion, &mut extras)
            as f32;

    let adj_align = DockMetrics::align_offset(
        st.settings.content_alignment,
        container_len,
        st.content_length + total_extra,
    );
    let mut pos =
        if is_vert { bar_local_y } else { bar_local_x } + pad + adj_align - st.scroll_offset;

    let mut split_inserted = false;
    let has_left = st.slots.iter().any(|s| !is_right_pill(&s.kind));
    let gap_len = section_gap(&st.settings, is_vert, has_left);
    for (i, slot) in st.slots.iter_mut().enumerate() {
        if gap_len > 0.0 && !split_inserted && i > 0 && is_right_pill(&slot.kind) {
            pos += gap_len;
            split_inserted = true;
        }
        slot.scale = scales[i];
        let w = slot.base_len + extras[i] as f32;
        if is_vert {
            slot.rect = RectF::new(bar_local_x + 6.0, pos, g.bar_rect.width - 12.0, w);
        } else {
            slot.rect = RectF::new(pos, bar_local_y + 4.0, w, g.bar_rect.height - 8.0);
        }
        pos += w + gap;
    }

    if st.role == BarRole::TopStatusBar && !is_vert {
        layout_top_bar_zones(st, bar_local_x, bar_local_y);
    }
}

/// Whether the dock's content is longer than its main axis (width, or height on a
/// side dock) and has to scroll. The top bar fits itself instead and never scrolls.
pub(super) fn dock_overflows(st: &DockState) -> bool {
    let main = if st.geometry.is_vertical {
        st.geometry.bar_rect.height
    } else {
        st.geometry.bar_rect.width
    };
    st.role != BarRole::TopStatusBar && st.content_length > main - 20.0
}

/// Menu-bar layout for the top status bar: Start + app title + menus on the left,
/// centre-zone widgets in the middle, everything else packed to the right edge.
///
/// Responsive: when everything does not fit, widgets switch to their tight form
/// one by one (biggest saving first), then the app title shortens, then widgets
/// are left out, starting with the ones furthest from the right edge, as in a
/// macOS menu bar.
fn layout_top_bar_zones(st: &mut DockState, bar_x: f32, bar_y: f32) {
    let g = st.geometry.clone();
    let inset = 3.0;
    let h = (g.bar_rect.height - inset * 2.0).max(16.0);
    let y = bar_y + inset;
    let pad = 8.0;
    let gap = 2.0;
    let zones: Vec<TopBarZone> = st
        .slots
        .iter()
        .map(|s| match &s.kind {
            SlotKind::Start | SlotKind::AppTitle { .. } | SlotKind::TopBarMenu { .. } => {
                TopBarZone::Left
            }
            SlotKind::Widget { id, .. } => st.settings.top_bar.effective_zone(id),
            _ => TopBarZone::Right,
        })
        .collect();
    let mut widths: Vec<f32> = st
        .slots
        .iter()
        .map(|s| match s.kind {
            SlotKind::Start => h + 6.0,
            SlotKind::Search | SlotKind::Tray | SlotKind::ShowDesktop => h,
            _ => s.base_len,
        })
        .collect();
    let mut hidden = vec![false; st.slots.len()];
    let available = g.bar_rect.width - pad * 2.0;
    let fits =
        |widths: &[f32], hidden: &[bool]| top_bar_needed(&zones, widths, hidden, gap) <= available;

    let mut tight = std::collections::HashSet::new();
    if !fits(&widths, &hidden) {
        // 1. Tight forms, biggest saving first.
        let kinds: Vec<SlotKind> = st.slots.iter().map(|s| s.kind.clone()).collect();
        let mut savings: Vec<(usize, f32)> = Vec::new();
        for (i, k) in kinds.iter().enumerate() {
            if let Some(tw) = paint::top_widget_tight_len(st, k) {
                if tw + 0.5 < widths[i] {
                    savings.push((i, tw));
                }
            }
        }
        savings.sort_by(|a, b| {
            (widths[b.0] - b.1)
                .partial_cmp(&(widths[a.0] - a.1))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for (i, tw) in savings {
            if fits(&widths, &hidden) {
                break;
            }
            widths[i] = tw;
            tight.insert(st.slots[i].key.clone());
        }
        // 2. Shorter app title.
        let over = top_bar_needed(&zones, &widths, &hidden, gap) - available;
        if over > 0.0 {
            if let Some(i) = st
                .slots
                .iter()
                .position(|s| matches!(s.kind, SlotKind::AppTitle { .. }))
            {
                let min_w = 72.0f32.min(widths[i]);
                widths[i] = (widths[i] - over).max(min_w);
            }
        }
        // 3. Leave widgets out: right zone from its left end, then centre, then left.
        let mut order: Vec<usize> = Vec::new();
        for zone in [TopBarZone::Right, TopBarZone::Center, TopBarZone::Left] {
            for (i, s) in st.slots.iter().enumerate() {
                if zones[i] == zone && matches!(s.kind, SlotKind::Widget { .. }) {
                    order.push(i);
                }
            }
        }
        for i in order {
            if fits(&widths, &hidden) {
                break;
            }
            hidden[i] = true;
        }
    }
    st.top_tight = tight;
    st.top_hidden = st
        .slots
        .iter()
        .enumerate()
        .filter(|(i, _)| hidden[*i])
        .map(|(_, s)| s.key.clone())
        .collect();

    // Place.
    let mut x = bar_x + pad;
    let mut left_end = x;
    for (i, s) in st.slots.iter_mut().enumerate() {
        s.scale = 1.0;
        if hidden[i] {
            s.rect = RectF::new(-10_000.0, y, 0.0, h);
            continue;
        }
        if zones[i] != TopBarZone::Left {
            continue;
        }
        s.rect = RectF::new(x, y, widths[i], h);
        x += widths[i] + gap;
        left_end = x;
    }

    let mut rx = bar_x + g.bar_rect.width - pad;
    let mut right_start = rx;
    for (i, s) in st.slots.iter_mut().enumerate().rev() {
        if hidden[i] || zones[i] != TopBarZone::Right {
            continue;
        }
        rx -= widths[i];
        s.rect = RectF::new(rx, y, widths[i], h);
        rx -= gap;
        right_start = rx;
    }

    let centre_ids: Vec<usize> = (0..st.slots.len())
        .filter(|i| !hidden[*i] && zones[*i] == TopBarZone::Center)
        .collect();
    if !centre_ids.is_empty() {
        let total_w: f32 = centre_ids.iter().map(|i| widths[*i]).sum::<f32>()
            + gap * (centre_ids.len().saturating_sub(1) as f32);
        let centre = bar_x + g.bar_rect.width * 0.5;
        let notch_merged =
            st.settings.dynamic_island_enabled && st.settings.top_bar.notch_merge_island;
        let mut cx = if notch_merged {
            let notch_r = centre + 115.0 + 8.0;
            notch_r.clamp(
                left_end + 8.0,
                (right_start - 8.0 - total_w).max(left_end + 8.0),
            )
        } else {
            (centre - total_w * 0.5).clamp(
                left_end + 8.0,
                (right_start - 8.0 - total_w).max(left_end + 8.0),
            )
        };
        for i in centre_ids {
            let w = widths[i];
            st.slots[i].rect = RectF::new(cx, y, w, h);
            cx += w + gap;
        }
    }
}

/// Width the top bar's visible slots need, gaps and zone spacing included.
fn top_bar_needed(zones: &[TopBarZone], widths: &[f32], hidden: &[bool], gap: f32) -> f32 {
    let mut total = 0.0;
    let mut counts = [0usize; 3];
    for (i, w) in widths.iter().enumerate() {
        if hidden[i] {
            continue;
        }
        total += w;
        counts[match zones[i] {
            TopBarZone::Left => 0,
            TopBarZone::Center => 1,
            TopBarZone::Right => 2,
        }] += 1;
    }
    let gaps: usize = counts.iter().map(|c| c.saturating_sub(1)).sum();
    let zone_gaps = counts.iter().filter(|c| **c > 0).count().saturating_sub(1) as f32 * 16.0;
    total + gaps as f32 * gap + zone_gaps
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DockState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_APP_VSYNC => {
            if let Some(ref p) = st.vsync {
                p.ack();
            }
            if !st.animating {
                return LRESULT(0);
            }
            let now = Instant::now();
            let raw_dt = (now - st.last_anim_tick).as_secs_f64();
            let dt = raw_dt.clamp(0.004, 0.05);
            st.last_anim_tick = now;
            if frame_stats_enabled() {
                st.frame_stats.intervals_ms.push((raw_dt * 1000.0) as f32);
            }

            let mut any_active = false;
            let mag_speed = st.settings.magnification_speed;
            for sp in st.springs.values_mut() {
                if sp.step_with_speed(dt, mag_speed) {
                    any_active = true;
                }
            }
            // Frame-rate independent decay (0.84 per 60Hz frame).
            let decay = 0.84f64.powf(dt * 60.0) as f32;
            for b in st.bounce_y.values_mut() {
                if *b > 0.2 {
                    *b *= decay;
                    any_active = true;
                } else {
                    *b = 0.0;
                }
            }
            // Glide reordered slots into their new places.
            let k = (-(dt * 16.0)).exp() as f32;
            st.reorder_offsets.retain(|_, o| {
                *o *= k;
                o.abs() > 0.3
            });
            if !st.reorder_offsets.is_empty() || st.drag.is_some() {
                any_active = true;
            }
            st.appear
                .retain(|_, t| t.elapsed().as_secs_f32() * 1000.0 < APPEAR_MS);
            st.leaving
                .retain(|l| l.start.elapsed().as_secs_f32() * 1000.0 < LEAVE_MS);
            if !st.appear.is_empty() || !st.leaving.is_empty() {
                any_active = true;
            }
            if let Some(t) = st.bin_anim {
                if t.elapsed().as_millis() < BIN_ANIM_MS {
                    any_active = true;
                } else {
                    st.bin_anim = None;
                }
            }
            layout_slots(st);
            if (st.hide_progress - st.hide_target).abs() > 0.006 {
                let step = (1.0 - (-(dt * 14.0)).exp()) as f32;
                st.hide_progress += (st.hide_target - st.hide_progress) * step;
                if (st.hide_progress - st.hide_target).abs() <= 0.006 {
                    st.hide_progress = st.hide_target;
                } else {
                    any_active = true;
                }
                if st.hide_target >= 0.995 && st.hide_progress >= 0.995 {
                    hide_window(hwnd);
                    st.last_shown_rect = None;
                } else {
                    let slid = autohide_slid_rect(&st.geometry, st.settings.edge, st.hide_progress);
                    show_window_topmost(hwnd, slid.scaled(st.scale), false);
                    st.last_shown_rect = Some(slid);
                }
            } else if st.hide_target >= 0.995 && st.hide_progress >= 0.995 {
                hide_window(hwnd);
                st.last_shown_rect = None;
            }
            let _ = InvalidateRect(hwnd, None, false);

            if !any_active {
                st.animating = false;
                if let Some(ref p) = st.vsync {
                    p.stop();
                }
                if frame_stats_enabled() {
                    st.frame_stats.flush();
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / st.scale;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / st.scale;

            // A pending edge press becomes a resize only after real horizontal movement.
            if let Some((is_left, start_sx, start_w)) = st.resize_pending {
                let mut cur = POINT::default();
                let _ = GetCursorPos(&mut cur);
                if (cur.x as f32 - start_sx).abs() >= 4.0 * st.scale {
                    st.resize_pending = None;
                    st.resizing_edge = Some((is_left, start_sx, start_w));
                }
            }

            if let Some((start_y, start_scale)) = st.divider_drag {
                let mut cur = POINT::default();
                let _ = GetCursorPos(&mut cur);
                let now = if st.geometry.is_vertical {
                    cur.x
                } else {
                    cur.y
                };
                let dy = (now as f32 - start_y) / st.scale;
                let toward_center = match st.settings.edge {
                    DockEdge::Top | DockEdge::Left => dy,
                    DockEdge::Bottom | DockEdge::Right => -dy,
                };
                let new_scale =
                    (start_scale * (1.0 + toward_center as f64 / 110.0)).clamp(0.75, 1.5);
                if (new_scale - st.settings.dock_scale).abs() > 0.004 {
                    let _ = st.action_tx.send(DockAction::SetDockScale {
                        scale: new_scale,
                        commit: false,
                    });
                }
                return LRESULT(0);
            }

            if let Some(ref pr) = st.press {
                let moved = ((px - pr.x).powi(2) + (py - pr.y).powi(2)).sqrt();
                if moved >= DRAG_THRESHOLD && st.drag.is_none() {
                    let key = pr.key.clone();
                    if let Some(slot) = st.slots.iter().find(|s| s.key == key).cloned() {
                        if let Some(group) = drag_group(&slot.kind) {
                            let (a, _) = slot_axis(st, slot.rect);
                            let start_axis = axis_of(st, pr.x, pr.y);
                            st.drag = Some(DragState {
                                key: key.clone(),
                                group,
                                grab: start_axis - a,
                                pos: axis_of(st, px, py),
                                unpin_armed: false,
                            });
                            st.drag_order =
                                Some((group, group_keys(&st.slots, group), Instant::now()));
                            st.hovered_slot_key = Some(key);
                            st.last_hover_preview_key = None;
                            let _ = st.action_tx.send(DockAction::DismissPreview);
                        }
                    }
                }
            }
            if st.drag.is_some() {
                let a = axis_of(st, px, py);
                let mut armed = false;
                if let Some(d_key) = st.drag.as_ref().map(|d| d.key.as_str()) {
                    if let Some(slot) = st.slots.iter().find(|s| s.key == d_key) {
                        if matches!(
                            slot.kind,
                            SlotKind::App {
                                is_pinned: true,
                                ..
                            }
                        ) {
                            let g = &st.geometry;
                            let perp = if g.is_vertical {
                                let bar_lx = g.bar_rect.x - g.window_rect.x;
                                let bar_rx = bar_lx + g.bar_rect.width;
                                if px < bar_lx {
                                    bar_lx - px
                                } else if px > bar_rx {
                                    px - bar_rx
                                } else {
                                    0.0
                                }
                            } else {
                                let bar_ly = g.bar_rect.y - g.window_rect.y;
                                let bar_by = bar_ly + g.bar_rect.height;
                                if py < bar_ly {
                                    bar_ly - py
                                } else if py > bar_by {
                                    py - bar_by
                                } else {
                                    0.0
                                }
                            };
                            armed = perp > 68.0;
                        }
                    }
                }
                if let Some(ref mut d) = st.drag {
                    d.pos = a;
                    d.unpin_armed = armed;
                }
                st.pointer_pos = Some((px, py));
                update_drag(st);
                start_anim_timer(hwnd, st);
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }

            if let Some((is_left, start_sx, start_w)) = st.resizing_edge {
                let mut cur = POINT::default();
                let _ = GetCursorPos(&mut cur);
                let delta = (cur.x as f32 - start_sx) / st.scale;
                let new_w = DockMetrics::compute_resized_width(
                    start_w,
                    delta,
                    is_left,
                    240.0,
                    st.geometry.max_bar_length,
                );
                if st.live_width != Some(new_w) {
                    st.live_width = Some(new_w);
                    apply_live_width(st);
                }
                return LRESULT(0);
            }

            if let Some((start_x, start_scroll)) = st.panning_start {
                st.scroll_offset = start_scroll - (px - start_x);
                layout_slots(st);
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }

            if st.pointer_pos.is_none() {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }

            st.pointer_pos = Some((px, py));
            layout_slots(st);
            start_anim_timer(hwnd, st);

            // Track hover for live DWM preview
            let hovered = st.slots.iter().find(|s| s.rect.contains(px, py)).cloned();
            let hkey = hovered.as_ref().map(|s| s.key.clone());
            if hkey != st.last_hover_preview_key {
                st.last_hover_preview_key = hkey.clone();
                st.hovered_slot_key = hkey;
                if let Some(slot) = hovered {
                    if let SlotKind::App {
                        running: Some(ref grp),
                        ..
                    } = slot.kind
                    {
                        if !grp.windows.is_empty() {
                            let anchor = RectF::new(
                                st.geometry.window_rect.x + slot.rect.x,
                                st.geometry.window_rect.y + slot.rect.y,
                                slot.rect.width,
                                slot.rect.height,
                            )
                            .scaled(st.scale);
                            let _ = st.action_tx.send(DockAction::HoverApp {
                                windows: grp.windows.clone(),
                                anchor_rect: anchor,
                                monitor_index: st.monitor_index,
                                icon_size: st.geometry.icon_size,
                            });
                        } else {
                            let _ = st.action_tx.send(DockAction::ClearHoverApp);
                        }
                    } else {
                        let _ = st.action_tx.send(DockAction::ClearHoverApp);
                    }
                } else {
                    let _ = st.action_tx.send(DockAction::ClearHoverApp);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            st.pointer_pos = None;
            st.hovered_slot_key = None;
            st.last_hover_preview_key = None;
            layout_slots(st);
            start_anim_timer(hwnd, st);
            let _ = st.action_tx.send(DockAction::ClearHoverApp);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / st.scale;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / st.scale;
            let bar_lx = st.geometry.bar_rect.x - st.geometry.window_rect.x;
            let bar_rx = bar_lx + st.geometry.bar_rect.width;
            let _ = (bar_lx, bar_rx);
            if let Some(is_left) = over_resize_edge(st, px, py) {
                let mut cur = POINT::default();
                let _ = GetCursorPos(&mut cur);
                st.resize_pending = Some((is_left, cur.x as f32, st.geometry.bar_rect.width));
                SetCapture(hwnd);
                return LRESULT(0);
            }
            if over_divider(st, px, py) {
                let mut cur = POINT::default();
                let _ = GetCursorPos(&mut cur);
                let start = if st.geometry.is_vertical {
                    cur.x
                } else {
                    cur.y
                };
                st.divider_drag = Some((start as f32, st.settings.dock_scale));
                SetCapture(hwnd);
                return LRESULT(0);
            }
            st.click_origin = st
                .slots
                .iter()
                .find(|s| s.rect.contains(px, py))
                .map(|s| (s.key.clone(), px, py));
            if let Some(slot) = st.slots.iter().find(|s| s.rect.contains(px, py)) {
                if drag_group(&slot.kind).is_some() {
                    st.press = Some(PressState {
                        key: slot.key.clone(),
                        x: px,
                        y: py,
                    });
                    SetCapture(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / st.scale;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / st.scale;
            let local_bar = RectF::new(
                st.geometry.bar_rect.x - st.geometry.window_rect.x,
                st.geometry.bar_rect.y - st.geometry.window_rect.y,
                st.geometry.bar_rect.width,
                st.geometry.bar_rect.height,
            );
            if local_bar.contains(px, py) && !st.slots.iter().any(|s| s.rect.contains(px, py)) {
                if st.role == BarRole::TopStatusBar {
                    if st.settings.top_bar.double_click_maximize {
                        let _ = st
                            .action_tx
                            .send(DockAction::SettingCommand("aw:maximize".into()));
                    }
                } else {
                    let _ = st.action_tx.send(DockAction::EmptySpaceDoubleClick);
                }
            }
            LRESULT(0)
        }
        WM_MBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / st.scale;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / st.scale;
            st.middle_press_slot =
                st.slots
                    .iter()
                    .find(|s| s.rect.contains(px, py))
                    .and_then(|s| {
                        if let SlotKind::App { exe_path, .. } = &s.kind {
                            Some((exe_path.clone(), px))
                        } else {
                            None
                        }
                    });
            st.panning_start = Some((px, st.scroll_offset));
            SetCapture(hwnd);
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / st.scale;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / st.scale;
            if st.panning_start.take().is_some() {
                let _ = ReleaseCapture();
            }
            if let Some((exe_path, start_x)) = st.middle_press_slot.take() {
                if (px - start_x).abs() <= 4.0 && st.settings.middle_click_new_instance {
                    launch_app(&exe_path);
                    return LRESULT(0);
                }
            }
            if let Some(slot) = st.slots.iter().find(|s| s.rect.contains(px, py)) {
                if let SlotKind::App { exe_path, .. } = &slot.kind {
                    if st.settings.middle_click_new_instance {
                        launch_app(exe_path);
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            // ReleaseCapture synchronously sends WM_CAPTURECHANGED; without this flag
            // that handler wiped the drag/divider/resize state first, so every drop
            // fell through as a click and launched the dragged app.
            st.releasing_capture = true;
            let _ = ReleaseCapture();
            st.releasing_capture = false;
            st.press = None;
            let origin = st.click_origin.take();
            if st.resizing_edge.take().is_some() {
                if let Some(w) = st.live_width.take() {
                    let _ = st.action_tx.send(DockAction::SetDockWidthPixels(w));
                }
                return LRESULT(0);
            }
            st.resize_pending = None;
            if st.divider_drag.take().is_some() {
                let _ = st.action_tx.send(DockAction::SetDockScale {
                    scale: st.settings.dock_scale,
                    commit: true,
                });
                return LRESULT(0);
            }
            if st.drag.is_some() {
                commit_drag(st);
                start_anim_timer(hwnd, st);
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / st.scale;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / st.scale;

            // Overflow edge chevron click handling (main axis: x, or y on side docks)
            let vert = st.geometry.is_vertical;
            let bar_lx = if vert {
                st.geometry.bar_rect.y - st.geometry.window_rect.y
            } else {
                st.geometry.bar_rect.x - st.geometry.window_rect.x
            };
            let bar_rx = bar_lx
                + if vert {
                    st.geometry.bar_rect.height
                } else {
                    st.geometry.bar_rect.width
                };
            let overflow_h = dock_overflows(st);
            let container_len = (if vert {
                st.geometry.bar_rect.height
            } else {
                st.geometry.bar_rect.width
            }) - if overflow_h { 48.0 } else { 20.0 };
            let pa = if vert { py } else { px };
            if overflow_h && st.content_length > container_len {
                if pa >= bar_lx && pa <= bar_lx + 24.0 && st.scroll_offset > 0.5 {
                    st.scroll_offset = (st.scroll_offset - 84.0).max(0.0);
                    layout_slots(st);
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
                if pa <= bar_rx
                    && pa >= bar_rx - 24.0
                    && st.scroll_offset < st.content_length - container_len - 0.5
                {
                    st.scroll_offset = DockMetrics::clamp_scroll(
                        st.scroll_offset + 84.0,
                        st.content_length,
                        container_len,
                    );
                    layout_slots(st);
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
            }

            // Only a press and release on the same item, without moving away, is a click.
            // (A quick flick from one icon onto another used to launch the second app.)
            let target = st
                .slots
                .iter()
                .find(|s| s.rect.contains(px, py))
                .map(|s| s.key.clone());
            let is_click = match (&origin, &target) {
                (Some((ok, ox, oy)), Some(tk)) => {
                    ok == tk && ((px - ox).powi(2) + (py - oy).powi(2)).sqrt() < DRAG_THRESHOLD
                }
                _ => false,
            };
            if is_click {
                handle_left_click(st, px, py);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / st.scale;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / st.scale;
            handle_right_click(hwnd, st, px, py);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
            let shift = (GetKeyState(VK_SHIFT.0 as i32) & -0x8000) != 0;
            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) & -0x8000) != 0;
            let alt = (GetKeyState(VK_MENU.0 as i32) & -0x8000) != 0;
            let px = st.pointer_pos.map(|p| p.0).unwrap_or(0.0);
            let py = st.pointer_pos.map(|p| p.1).unwrap_or(0.0);
            let hovered_app_audio = if alt {
                st.slots.iter().find_map(|s| {
                    if s.rect.contains(px, py) {
                        if let SlotKind::App {
                            audio_pid: Some(pid),
                            ..
                        } = &s.kind
                        {
                            return Some(*pid);
                        }
                    }
                    None
                })
            } else {
                None
            };
            let over_media = st
                .slots
                .iter()
                .any(|s| s.key == "widget:Media" && s.rect.contains(px, py));
            let over_audio = st
                .slots
                .iter()
                .any(|s| s.key == "widget:Audio" && s.rect.contains(px, py));
            let over_brightness = st
                .slots
                .iter()
                .any(|s| s.key == "widget:Brightness" && s.rect.contains(px, py));
            let over_desktops = st
                .slots
                .iter()
                .any(|s| s.key == "widget:VirtualDesktops" && s.rect.contains(px, py));
            let over_countdown = st
                .slots
                .iter()
                .any(|s| s.key == "widget:Countdown" && s.rect.contains(px, py));
            let over_kbd = st
                .slots
                .iter()
                .any(|s| s.key == "widget:KeyboardLayout" && s.rect.contains(px, py));
            let hovered_multi_windows = st.slots.iter().find_map(|s| {
                if s.rect.contains(px, py) {
                    if let SlotKind::App {
                        running: Some(grp), ..
                    } = &s.kind
                    {
                        if grp.windows.len() > 1 {
                            return Some(grp.windows.clone());
                        }
                    }
                }
                None
            });

            if let Some(pid) = hovered_app_audio {
                let _ = st
                    .action_tx
                    .send(DockAction::AdjustAppVolume { pid, delta });
            } else if over_audio {
                let _ = st.action_tx.send(DockAction::AdjustMasterVolume(delta));
            } else if over_brightness {
                let step = if delta > 0.0 { 5 } else { -5 };
                let _ = st.action_tx.send(DockAction::AdjustBrightness(step));
            } else if over_desktops {
                let _ = st
                    .action_tx
                    .send(DockAction::CycleVirtualDesktop(delta < 0.0));
            } else if over_countdown {
                let step = if delta > 0.0 { 60 } else { -60 };
                let _ = st
                    .action_tx
                    .send(DockAction::SettingCommand(format!("cd:add:{step}")));
            } else if over_kbd {
                let cmd = if delta < 0.0 { "kbd:next" } else { "kbd:prev" };
                let _ = st.action_tx.send(DockAction::SettingCommand(cmd.into()));
            } else if let Some(wins) =
                hovered_multi_windows.filter(|_| st.settings.wheel_switch_app_windows)
            {
                cycle_app_window(&wins, delta < 0.0);
            } else if over_media {
                if shift || st.settings.taskbar_widget_scroll_volume_mode == ScrollVolumeMode::Off {
                    let _ = st
                        .action_tx
                        .send(DockAction::Media(MediaCommand::CycleSession(delta < 0.0)));
                } else {
                    let _ = st.action_tx.send(DockAction::AdjustMasterVolume(delta));
                }
            } else if (shift || ctrl || dock_overflows(st)) && st.role != BarRole::TopStatusBar {
                let step = if ctrl { 16.0 } else { 42.0 };
                st.scroll_offset -= delta * step;
                layout_slots(st);
                let _ = InvalidateRect(hwnd, None, false);
            } else if st.role == BarRole::TopStatusBar {
                match st.settings.top_bar.wheel_action {
                    TopBarWheelAction::Volume => {
                        let _ = st.action_tx.send(DockAction::AdjustMasterVolume(delta));
                    }
                    TopBarWheelAction::VirtualDesktop => {
                        let _ = st
                            .action_tx
                            .send(DockAction::CycleVirtualDesktop(delta < 0.0));
                    }
                    TopBarWheelAction::Brightness => {
                        let step = if delta > 0.0 { 5 } else { -5 };
                        let _ = st.action_tx.send(DockAction::AdjustBrightness(step));
                    }
                    TopBarWheelAction::Off => {}
                }
            } else if st.settings.wheel_volume_enabled {
                let _ = st.action_tx.send(DockAction::AdjustMasterVolume(delta));
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut core::ffi::c_void);
            handle_drop_files(st, hdrop);
            DragFinish(hdrop);
            LRESULT(0)
        }
        WM_CAPTURECHANGED_MSG => {
            if st.releasing_capture {
                return LRESULT(0);
            }
            if st.drag.take().is_some() {
                // Aborted (e.g. Alt+Tab): fall back to the saved order.
                st.drag_order = None;
                st.reorder_offsets.clear();
                let _ = InvalidateRect(hwnd, None, false);
            }
            st.press = None;
            st.divider_drag = None;
            st.resize_pending = None;
            st.resizing_edge = None;
            LRESULT(0)
        }
        WM_SETCURSOR_MSG => {
            if let Some((px, py)) = st.pointer_pos {
                let shape = if st.divider_drag.is_some() || over_divider(st, px, py) {
                    Some(if st.geometry.is_vertical {
                        IDC_SIZEWE
                    } else {
                        IDC_SIZENS
                    })
                } else if st.resizing_edge.is_some() || over_resize_edge(st, px, py).is_some() {
                    Some(IDC_SIZEWE)
                } else {
                    None
                };
                if let Some(id) = shape {
                    if let Ok(c) = LoadCursorW(None, id) {
                        SetCursor(c);
                        return LRESULT(1);
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let t0 = Instant::now();
            // Partial update when Windows asks for less than the whole window.
            let full = st.geometry.window_rect.scaled(st.scale);
            let rc = ps.rcPaint;
            let dirty_w = (rc.right - rc.left) as f32;
            let dirty_h = (rc.bottom - rc.top) as f32;
            let clip =
                if dirty_w > 0.0 && (dirty_w < full.width - 1.0 || dirty_h < full.height - 1.0) {
                    Some(RectF::new(
                        rc.left as f32 / st.scale,
                        rc.top as f32 / st.scale,
                        dirty_w / st.scale,
                        dirty_h / st.scale,
                    ))
                } else {
                    None
                };
            paint_dock(st, clip);
            if frame_stats_enabled() && st.animating {
                st.frame_stats
                    .paint_ms
                    .push(t0.elapsed().as_secs_f32() * 1000.0);
            }
            let _ = EndPaint(hwnd, &ps);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_DPICHANGED_MSG => {
            let new_dpi = ((wparam.0 >> 16) & 0xFFFF) as u16;
            if new_dpi >= 96 {
                st.scale = (new_dpi as f32 / 96.0).max(1.0);
                st.monitor.dpi = new_dpi as u32;
                st.geometry = DockMetrics::compute_geometry(
                    &st.settings,
                    dock_area(&st.settings, st.role, st.monitor.dip_bounds()),
                    st.content_length,
                );
                let wr = st.geometry.window_rect;
                let phys = wr.scaled(st.scale);
                show_window_topmost(hwnd, phys, false);
                if let Some(ref mut t) = st.target {
                    t.resize(wr.width.round() as u32, wr.height.round() as u32);
                }
                layout_slots(st);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// After a rebuild: slots that are new grow in, slots that vanished shrink out at their
/// old spot, and everything that shifted because of it glides from where it was.
/// Only runs when the set of slots changed (not for every widget-width wobble).
fn begin_slot_transitions(st: &mut DockState, before: &[(DockSlot, f32)], was_vertical: bool) {
    if before.is_empty()
        || st.drag.is_some()
        || st.drag_order.is_some()
        || was_vertical != st.geometry.is_vertical
        || !st.settings.effective_animations_enabled()
    {
        return;
    }
    let same_set = before.len() == st.slots.len()
        && before
            .iter()
            .zip(&st.slots)
            .all(|((a, _), b)| a.key == b.key);
    if same_set {
        return;
    }
    let g = &st.geometry;
    let now = Instant::now();
    let mut changed = false;
    for s in &st.slots {
        let new_pos = if g.is_vertical {
            g.window_rect.y + s.rect.y
        } else {
            g.window_rect.x + s.rect.x
        };
        match before.iter().find(|(b, _)| b.key == s.key) {
            Some((_, old_pos)) => {
                let d = old_pos - new_pos;
                if d.abs() > 0.5 {
                    st.reorder_offsets.insert(s.key.clone(), d);
                    changed = true;
                }
            }
            None => {
                st.appear.insert(s.key.clone(), now);
                changed = true;
            }
        }
    }
    for (b, pos) in before {
        if !st.slots.iter().any(|s| s.key == b.key) {
            st.leaving.retain(|l| l.slot.key != b.key);
            st.leaving.push(LeavingSlot {
                slot: b.clone(),
                axis_pos: *pos,
                start: now,
            });
            changed = true;
        }
    }
    if changed {
        let hwnd = st.hwnd;
        start_anim_timer(hwnd, st);
    }
}

pub(super) fn start_anim_timer(_hwnd: HWND, st: &mut DockState) {
    if !st.animating && st.settings.effective_animations_enabled() {
        st.animating = true;
        st.last_anim_tick = Instant::now();
        if let Some(ref p) = st.vsync {
            p.start();
        }
    }
}

fn handle_left_click(st: &mut DockState, px: f32, py: f32) {
    let Some(slot) = st.slots.iter().find(|s| s.rect.contains(px, py)).cloned() else {
        return;
    };
    match slot.kind {
        SlotKind::Start => {
            if st.role == BarRole::TopStatusBar
                && st.settings.top_bar.start_action == TopBarStartAction::SystemMenu
            {
                unsafe {
                    menu::show_top_bar_dropdown(
                        st.hwnd,
                        st,
                        slot.rect,
                        menu::TopBarDropdown::System,
                    );
                }
            } else if st.settings.start_action == StartButtonAction::Launcher {
                let _ = st.action_tx.send(DockAction::ToggleLauncher);
            } else {
                open_windows_start();
            }
        }
        SlotKind::Search => {
            if st.role == BarRole::TopStatusBar {
                let _ = st.action_tx.send(DockAction::ToggleLauncher);
            } else {
                open_windows_search();
            }
        }
        SlotKind::TaskView => open_task_view(),
        SlotKind::Tray => {
            let anchor = slot_screen_anchor(st, slot.rect);
            let _ = st.action_tx.send(DockAction::ToggleTrayPopup(anchor));
        }
        SlotKind::QuickSettingsCluster { .. } => {
            let anchor = slot_screen_anchor(st, slot.rect);
            let _ = st.action_tx.send(DockAction::OpenWidgetPopover {
                id: "QuickSettings".into(),
                anchor,
            });
        }
        SlotKind::TrayPin { item } => {
            crate::platform::tray::activate_tray_app(item.pid, &item.exe_path);
        }
        SlotKind::ShowDesktop => toggle_show_desktop(),
        SlotKind::RecycleBin { .. } => {
            let g = &st.geometry;
            let anchor = if g.is_vertical {
                RectF::new(
                    g.bar_rect.x,
                    g.window_rect.y + slot.rect.y,
                    g.bar_rect.width,
                    slot.rect.height,
                )
            } else {
                RectF::new(
                    g.window_rect.x + slot.rect.x,
                    g.bar_rect.y,
                    slot.rect.width,
                    g.bar_rect.height,
                )
            }
            .scaled(st.scale);
            let _ = st.action_tx.send(DockAction::ToggleStackPopup {
                folder: crate::ui::stack_popup::RECYCLE_KEY.to_string(),
                anchor,
                edge: st.settings.edge,
            });
        }
        SlotKind::Stack { folder, .. } => {
            let g = &st.geometry;
            let anchor = if g.is_vertical {
                RectF::new(
                    g.bar_rect.x,
                    g.window_rect.y + slot.rect.y,
                    g.bar_rect.width,
                    slot.rect.height,
                )
            } else {
                RectF::new(
                    g.window_rect.x + slot.rect.x,
                    g.bar_rect.y,
                    slot.rect.width,
                    g.bar_rect.height,
                )
            }
            .scaled(st.scale);
            let _ = st.action_tx.send(DockAction::ToggleStackPopup {
                folder,
                anchor,
                edge: st.settings.edge,
            });
        }
        SlotKind::App {
            exe_path, running, ..
        } => {
            st.bounce_y.insert(slot.key.clone(), 8.0);
            start_anim_timer(st.hwnd, st);
            let shift_held = unsafe { (GetKeyState(VK_SHIFT.0 as i32) & -0x8000) != 0 };
            if shift_held {
                launch_app(&exe_path);
                return;
            }
            if let Some(grp) = running {
                if let Some(first) = grp.windows.first() {
                    if grp.has_foreground
                        && st.settings.genie_minimize_enabled
                        && st.settings.effective_animations_enabled()
                    {
                        let target_rect = RectF::new(
                            st.geometry.window_rect.x + slot.rect.x,
                            st.geometry.window_rect.y + slot.rect.y,
                            slot.rect.width,
                            slot.rect.height,
                        )
                        .scaled(st.scale);
                        crate::platform::thumbnails::animate_genie_minimize(
                            first.hwnd_raw,
                            target_rect,
                        );
                        return;
                    }
                    activate_or_toggle_window(first.hwnd_raw, true);
                    return;
                }
            }
            launch_app(&exe_path);
        }
        SlotKind::AppTitle { .. } => unsafe {
            menu::show_top_bar_dropdown(st.hwnd, st, slot.rect, menu::TopBarDropdown::App);
        },
        SlotKind::TopBarMenu { kind, .. } => unsafe {
            menu::show_top_bar_dropdown(st.hwnd, st, slot.rect, menu::TopBarDropdown::Menu(kind));
        },
        SlotKind::TopTrayToggle { .. } => {
            st.top_tray_expanded = !st.top_tray_expanded;
            let _ = st
                .action_tx
                .send(DockAction::SettingCommand("tb:refresh".into()));
        }
        SlotKind::TopBarStatus {
            dnd_on,
            night_light_on,
            mic_muted,
        } => {
            let mut active: Vec<&'static str> = Vec::with_capacity(3);
            if dnd_on {
                active.push("view:dnd");
            }
            if night_light_on {
                active.push("view:night_light");
            }
            if mic_muted {
                active.push("mic:toggle");
            }
            if !active.is_empty() {
                let seg_w = (slot.rect.width / active.len() as f32).max(1.0);
                let idx = (((px - slot.rect.x) / seg_w).floor() as isize)
                    .clamp(0, active.len() as isize - 1) as usize;
                let _ = st
                    .action_tx
                    .send(DockAction::SettingCommand(active[idx].into()));
            }
        }
        SlotKind::Widget {
            id,
            media_active,
            visual,
            ..
        } => {
            let is_small = !st.geometry.is_vertical
                && st.role != BarRole::TopStatusBar
                && st
                    .settings
                    .widget_sizes
                    .get(slot.key.strip_prefix("widget:").unwrap_or(id.as_str()))
                    .is_some_and(|v| v == "small");
            if (id == "Stopwatch" || id == "Countdown")
                && !is_small
                && !st.geometry.is_vertical
                && st.role != BarRole::TopStatusBar
            {
                let btns = timer_control_rects(widget_card_rect(slot.rect));
                let hit_y = slot.rect.contains(px, py);
                if hit_y && px >= btns[0].x - 2.0 && px <= btns[0].right() + 2.0 {
                    let cmd = if id == "Stopwatch" {
                        "sw:toggle"
                    } else {
                        "cd:toggle"
                    };
                    let _ = st.action_tx.send(DockAction::SettingCommand(cmd.into()));
                    return;
                }
                if hit_y && px >= btns[1].x - 2.0 && px <= btns[1].right() + 2.0 {
                    let cmd = match visual {
                        WidgetVisual::Stopwatch {
                            running,
                            elapsed_sec,
                            ..
                        } => {
                            if running {
                                Some("sw:lap")
                            } else if elapsed_sec > 0 {
                                Some("sw:reset")
                            } else {
                                None
                            }
                        }
                        WidgetVisual::Countdown {
                            running,
                            finished,
                            remaining_sec,
                            total_sec,
                            ..
                        } => {
                            if running || finished || remaining_sec != total_sec {
                                Some("cd:reset")
                            } else {
                                Some("cd:add:60")
                            }
                        }
                        _ => None,
                    };
                    if let Some(cmd) = cmd {
                        let _ = st.action_tx.send(DockAction::SettingCommand(cmd.into()));
                        return;
                    }
                }
            }
            if id == "Focus"
                && !is_small
                && !st.geometry.is_vertical
                && st.role != BarRole::TopStatusBar
            {
                let btns = timer_control_rects(widget_card_rect(slot.rect));
                let hit_y = slot.rect.contains(px, py);
                if hit_y && px >= btns[0].x - 2.0 && px <= btns[0].right() + 2.0 {
                    let _ = st
                        .action_tx
                        .send(DockAction::SettingCommand("focus:toggle".into()));
                    return;
                }
                if hit_y && px >= btns[1].x - 2.0 && px <= btns[1].right() + 2.0 {
                    let cmd = if matches!(visual, WidgetVisual::Focus { running: true, .. }) {
                        "focus:skip"
                    } else {
                        "focus:reset"
                    };
                    let _ = st.action_tx.send(DockAction::SettingCommand(cmd.into()));
                    return;
                }
            }
            if id == "VirtualDesktops"
                && !is_small
                && !st.geometry.is_vertical
                && st.role != BarRole::TopStatusBar
            {
                let btns = timer_control_rects(widget_card_rect(slot.rect));
                let hit_y = slot.rect.contains(px, py);
                if hit_y && px >= btns[0].x - 2.0 && px <= btns[0].right() + 2.0 {
                    let _ = st.action_tx.send(DockAction::CycleVirtualDesktop(false));
                    return;
                }
                if hit_y && px >= btns[1].x - 2.0 && px <= btns[1].right() + 2.0 {
                    let _ = st.action_tx.send(DockAction::CycleVirtualDesktop(true));
                    return;
                }
            }
            if id == "CustomScript"
                && !is_small
                && !st.geometry.is_vertical
                && st.role != BarRole::TopStatusBar
            {
                let btn = ai_refresh_rect(widget_card_rect(slot.rect));
                if slot.rect.contains(px, py) && px >= btn.x - 2.0 && px <= btn.right() + 2.0 {
                    let _ = st
                        .action_tx
                        .send(DockAction::SettingCommand("cs:run".into()));
                    return;
                }
            }
            if (id == "AiLimits" || id.starts_with("AiUsage"))
                && !is_small
                && !st.geometry.is_vertical
                && st.role != BarRole::TopStatusBar
            {
                let btn = ai_refresh_rect(widget_card_rect(slot.rect));
                if slot.rect.contains(px, py) && px >= btn.x - 2.0 && px <= btn.right() + 2.0 {
                    let _ = st
                        .action_tx
                        .send(DockAction::SettingCommand("ai:refresh".into()));
                    return;
                }
            }
            if id == "Media" {
                if st.role == BarRole::TopStatusBar && media_active {
                    let btn = paint::compact_media_play_rect(
                        slot.rect,
                        st.settings.taskbar_visualizer_enabled && !st.top_tight.contains(&slot.key),
                    );
                    if slot.rect.contains(px, py) && px >= btn.x - 2.0 && px <= btn.right() + 2.0 {
                        let _ = st
                            .action_tx
                            .send(DockAction::Media(MediaCommand::PlayPause));
                        return;
                    }
                }
                // Inline prev / play / next hit zones (same geometry as the painter).
                if st.settings.taskbar_widget_controls_enabled
                    && media_active
                    && !is_small
                    && !st.geometry.is_vertical
                    && st.role != BarRole::TopStatusBar
                {
                    let btns = media_control_rects(widget_card_rect(slot.rect));
                    let cmds = [
                        MediaCommand::Previous,
                        MediaCommand::PlayPause,
                        MediaCommand::Next,
                    ];
                    let hit_y = slot.rect.contains(px, py);
                    for (b, cmd) in btns.iter().zip(cmds) {
                        if hit_y && px >= b.x - 1.0 && px <= b.right() + 1.0 {
                            let _ = st.action_tx.send(DockAction::Media(cmd));
                            return;
                        }
                    }
                }
                // The tile opens the media controls; clicking the controls card then
                // jumps to the player app.
                let anchor = slot_screen_anchor(st, slot.rect);
                let _ = st.action_tx.send(DockAction::OpenMediaFlyout(Some(anchor)));
            } else if id == "Audio" {
                if !is_small && !st.geometry.is_vertical && st.role != BarRole::TopStatusBar {
                    let btn = audio_mute_rect(widget_card_rect(slot.rect));
                    if slot.rect.contains(px, py) && px >= btn.x - 2.0 && px <= btn.right() + 2.0 {
                        let _ = st
                            .action_tx
                            .send(DockAction::SettingCommand("audio:toggle_mute".into()));
                        return;
                    }
                }
                let anchor = slot_screen_anchor(st, slot.rect);
                let _ = st
                    .action_tx
                    .send(DockAction::OpenVolumeFlyout(Some(anchor)));
            } else if matches!(
                id.as_str(),
                "Weather"
                    | "SystemStats"
                    | "TopCpu"
                    | "TopRam"
                    | "Brightness"
                    | "NetSpeed"
                    | "Battery"
                    | "UsbEject"
                    | "VirtualDesktops"
                    | "PowerMenu"
                    | "KeyboardLayout"
                    | "Clock"
                    | "SunriseSunset"
                    | "DayProgress"
                    | "Stopwatch"
                    | "Countdown"
                    | "Focus"
                    | "Storage"
                    | "Todos"
                    | "QuickSettings"
                    | "Notes"
                    | "ScreenTime"
                    | "Calendar"
                    | "RecentFiles"
                    | "ClipboardQuick"
                    | "BluetoothBattery"
                    | "AiLimits"
                    | "PowerToys"
                    | "Crypto"
                    | "Currency"
                    | "GitHubActivity"
                    | "CustomScript"
            ) || id.starts_with("AiUsage")
                || id.starts_with("custom:")
            {
                let anchor = slot_screen_anchor(st, slot.rect);
                let _ = st
                    .action_tx
                    .send(DockAction::OpenWidgetPopover { id, anchor });
            } else {
                let _ = st.action_tx.send(DockAction::ToggleWidgetInteraction(id));
            }
        }
    }
}

fn slot_screen_anchor(st: &DockState, slot_rect: RectF) -> RectF {
    let g = &st.geometry;
    if g.is_vertical {
        RectF::new(
            g.bar_rect.x,
            g.window_rect.y + slot_rect.y,
            g.bar_rect.width,
            slot_rect.height,
        )
    } else {
        RectF::new(
            g.window_rect.x + slot_rect.x,
            g.bar_rect.y,
            slot_rect.width,
            g.bar_rect.height,
        )
    }
    .scaled(st.scale)
}

unsafe fn handle_drop_files(st: &mut DockState, hdrop: HDROP) {
    let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
    let mut drop_pt = POINT::default();
    let _ = windows::Win32::UI::Shell::DragQueryPoint(hdrop, &mut drop_pt);
    let hit = st
        .slots
        .iter()
        .find(|s| {
            s.rect
                .contains(drop_pt.x as f32 / st.scale, drop_pt.y as f32 / st.scale)
        })
        .cloned();

    for i in 0..count {
        let len = DragQueryFileW(hdrop, i, None);
        if len == 0 {
            continue;
        }
        let mut buf = vec![0u16; len as usize + 1];
        DragQueryFileW(hdrop, i, Some(&mut buf));
        let path_str = String::from_utf16_lossy(&buf[..len as usize]);
        let path = Path::new(&path_str);

        if let Some(ref slot) = hit {
            match &slot.kind {
                SlotKind::RecycleBin { .. } => {
                    if send_file_to_recycle_bin(path) {
                        // Bin "gulps": a hop plus a squash-and-stretch pulse.
                        // The squash happens when the paper lands (see the paint code).
                        st.bin_anim = Some(Instant::now());
                        st.last_recycle_query = None;
                        let (cnt, _) = query_recycle_bin_items();
                        st.recycle_count = cnt;
                        let hwnd = st.hwnd;
                        start_anim_timer(hwnd, st);
                    }
                    continue;
                }
                SlotKind::ShowDesktop => {
                    let _ = copy_file_to_desktop(path);
                    continue;
                }
                SlotKind::App { exe_path, .. } => {
                    launch_app_with_arg(exe_path, &path_str);
                    continue;
                }
                _ => {}
            }
        }

        if path.is_dir() {
            let _ = st.action_tx.send(DockAction::AddStackFolder(path_str));
        } else if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            if let Some((target, _)) = resolve_shortcut(path) {
                let _ = st.action_tx.send(DockAction::PinApp(target));
            }
        } else if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            let _ = st.action_tx.send(DockAction::PinApp(path_str));
        }
    }
}

/// Builds a window-less dock state that paints into an offscreen WIC target
/// (gallery exports and design QA sheets).
fn offscreen_state(
    ctx: RenderContext,
    cfg: AppSettings,
    role: BarRole,
    monitor: MonitorInfoData,
    tokens: &ThemeTokens,
    data: &WidgetDataContext<'_>,
    scale: f32,
) -> Box<DockState> {
    let geom = DockMetrics::compute_geometry(&cfg, monitor.dip_bounds(), 320.0);
    let (tx, _rx) = std::sync::mpsc::channel();
    Box::new(DockState {
        hwnd: HWND::default(),
        monitor_index: 0,
        monitor: monitor.clone(),
        is_primary: true,
        role,
        settings: cfg.clone(),
        tokens: tokens.clone(),
        loc: crate::config::Localization::new(&cfg.language),
        matcher: IconMatcher::load(cfg.theme_pack.as_deref(), cfg.theme_application_icons),
        icon_cache: IconCache::new(32),
        target: None,
        ctx,
        action_tx: tx,
        slots: Vec::new(),
        springs: HashMap::new(),
        bounce_y: HashMap::new(),
        geometry: geom,
        scroll_offset: 0.0,
        content_length: 120.0,
        pointer_pos: None,
        last_anim_tick: Instant::now(),
        animating: false,
        hidden_by_autohide: false,
        hide_progress: 0.0,
        hide_target: 0.0,
        resizing_edge: None,
        panning_start: None,
        hovered_slot_key: None,
        last_hover_preview_key: None,
        recycle_count: 0,
        media_thumb_rgba: None,
        visualizer_bars: data.visualizer.bars.clone(),
        marquee_offset: 0.0,
        marquee_last_title: String::new(),
        last_keep_in_recordings: true,
        dynamic_state: DynamicSurfaceState::NormalWindow,
        press: None,
        drag: None,
        drag_order: None,
        reorder_offsets: HashMap::new(),
        divider_drag: None,
        click_origin: None,
        live_width: None,
        resize_pending: None,
        releasing_capture: false,
        bin_anim: None,
        middle_press_slot: None,
        last_recycle_query: None,
        last_shown_rect: None,
        last_topmost_enforce: Instant::now(),
        icon_override_cache: HashMap::new(),
        media_art_key: String::new(),
        vsync: None,
        frame_stats: FrameStats::default(),
        width_floor: HashMap::new(),
        scale,
        pinned_tray_items: Vec::new(),
        appear: HashMap::new(),
        leaving: Vec::new(),
        media_last_playing: None,
        viz_live: false,
        media_tint: None,
        powertoys_exe: None,
        active_exe_name: data.active_window_app.to_string(),
        active_window_title: data.active_window_title.to_string(),
        active_app: None,
        top_tray_expanded: false,
        top_tight: Default::default(),
        top_hidden: Default::default(),
        liquid_glass: None,
        liquid_glass_occluded: false,
        liquid_glass_cache: Vec::new(),
    })
}

/// Renders one or more widgets into an offscreen Direct2D dock pill RGBA image.
pub fn render_widget_strip_image(
    widget_ids: &[String],
    settings: &AppSettings,
    tokens: &ThemeTokens,
    data: &WidgetDataContext<'_>,
    scale: f32,
) -> Result<image::RgbaImage, String> {
    let ctx = RenderContext::new().map_err(|e| format!("RenderContext: {e:?}"))?;
    let mut cfg = settings.clone();
    cfg.position = crate::config::DockPosition::Center;
    cfg.edge = DockEdge::Bottom;
    cfg.layout = DockLayout::Floating;
    cfg.dock_width_mode = crate::config::DockWidthMode::Auto;
    cfg.show_search_button = false;
    cfg.show_task_view_button = false;
    cfg.show_tray_button = false;
    cfg.show_quick_settings_button = false;
    cfg.show_desktop_button = false;
    cfg.show_recycle_bin = false;
    cfg.start_placement = StartButtonPlacement::Hidden;
    cfg.stack_folders = Some(Vec::new());
    cfg.pin_order = Vec::new();
    cfg.widgets = widget_ids.to_vec();
    cfg.dock_surface.opacity = if tokens.is_dark { 0.90 } else { 0.92 };
    cfg.widget_surface.opacity = if tokens.is_dark { 0.24 } else { 0.62 };

    let monitor = MonitorInfoData {
        index: 0,
        device_name: "EXPORT".into(),
        is_primary: true,
        bounds: RectF::new(0.0, 0.0, 2400.0 * scale, 1080.0 * scale),
        work_area: RectF::new(0.0, 0.0, 2400.0 * scale, 1080.0 * scale),
        dpi: (96.0 * scale).round() as u32,
    };
    let mut st = offscreen_state(
        ctx,
        cfg,
        BarRole::PrimaryDock,
        monitor.clone(),
        tokens,
        data,
        scale,
    );
    rebuild_slots(&mut st, &[], data);
    // Keep narrow widgets tight while preserving pill corner rounding.
    let raw_content: f32 = st.slots.iter().map(|s| s.base_len + 4.0).sum();
    st.content_length = raw_content.max(44.0);
    st.geometry = DockMetrics::compute_geometry(
        &st.settings,
        dock_area(&st.settings, st.role, monitor.dip_bounds()),
        st.content_length,
    );
    layout_slots(&mut st);

    let win_w = st.geometry.window_rect.width.ceil().max(1.0) as u32;
    let win_h = st.geometry.window_rect.height.ceil().max(1.0) as u32;
    st.target = st.ctx.create_wic_target(win_w, win_h, scale);
    unsafe {
        paint_dock(&mut st, None);
    }
    let full = st
        .target
        .as_ref()
        .ok_or_else(|| "missing WIC target".to_string())?
        .to_rgba_image()?;
    let g = &st.geometry;
    let pad_px = (6.0 * scale).round();
    let bx = ((g.bar_rect.x - g.window_rect.x) * scale - pad_px).max(0.0) as u32;
    let by = ((g.bar_rect.y - g.window_rect.y) * scale - pad_px).max(0.0) as u32;
    let bw = ((g.bar_rect.width * scale + pad_px * 2.0).ceil() as u32)
        .min(full.width().saturating_sub(bx));
    let bh = ((g.bar_rect.height * scale + pad_px * 2.0).ceil() as u32)
        .min(full.height().saturating_sub(by));
    Ok(image::imageops::crop_imm(&full, bx, by, bw.max(1), bh.max(1)).to_image())
}

/// Renders the whole top bar (menus, app name, widgets, tray, Quick Settings)
/// offscreen at `width_dip`, for design QA. Touches no system state.
pub fn render_top_bar_image(
    settings: &AppSettings,
    tokens: &ThemeTokens,
    data: &WidgetDataContext<'_>,
    width_dip: f32,
    scale: f32,
) -> Result<image::RgbaImage, String> {
    let ctx = RenderContext::new().map_err(|e| format!("RenderContext: {e:?}"))?;
    let cfg = effective_top_bar_settings(settings);
    let monitor = MonitorInfoData {
        index: 0,
        device_name: "EXPORT".into(),
        is_primary: true,
        bounds: RectF::new(0.0, 0.0, width_dip * scale, 400.0 * scale),
        work_area: RectF::new(0.0, 0.0, width_dip * scale, 400.0 * scale),
        dpi: (96.0 * scale).round() as u32,
    };
    let mut st = offscreen_state(
        ctx,
        cfg,
        BarRole::TopStatusBar,
        monitor.clone(),
        tokens,
        data,
        scale,
    );
    st.active_app = Some(TopBarActiveApp {
        hwnd_raw: 0,
        pid: 0,
        exe_path: String::new(),
        app_name: data.active_window_app.to_string(),
        title: data.active_window_title.to_string(),
    });
    rebuild_slots(&mut st, &[], data);
    st.geometry = DockMetrics::compute_geometry(
        &st.settings,
        dock_area(&st.settings, st.role, monitor.dip_bounds()),
        st.content_length,
    );
    layout_slots(&mut st);
    let win_w = st.geometry.window_rect.width.ceil().max(1.0) as u32;
    let win_h = st.geometry.window_rect.height.ceil().max(1.0) as u32;
    st.target = st.ctx.create_wic_target(win_w, win_h, scale);
    unsafe {
        paint_dock(&mut st, None);
    }
    st.target
        .as_ref()
        .ok_or_else(|| "missing WIC target".to_string())?
        .to_rgba_image()
}

/// Renders the primary dock with `settings` exactly as configured (any edge, layout,
/// size, width or theme pack) on a `mon_w` x `mon_h` DIP monitor, for design QA.
/// Returns the whole dock window image. Touches no system state.
pub fn render_dock_image(
    settings: &AppSettings,
    tokens: &ThemeTokens,
    data: &WidgetDataContext<'_>,
    mon_w: f32,
    mon_h: f32,
    scale: f32,
) -> Result<image::RgbaImage, String> {
    let ctx = RenderContext::new().map_err(|e| format!("RenderContext: {e:?}"))?;
    let monitor = MonitorInfoData {
        index: 0,
        device_name: "EXPORT".into(),
        is_primary: true,
        bounds: RectF::new(0.0, 0.0, mon_w * scale, mon_h * scale),
        work_area: RectF::new(0.0, 0.0, mon_w * scale, mon_h * scale),
        dpi: (96.0 * scale).round() as u32,
    };
    let mut st = offscreen_state(
        ctx,
        settings.clone(),
        BarRole::PrimaryDock,
        monitor.clone(),
        tokens,
        data,
        scale,
    );
    rebuild_slots(&mut st, &[], data);
    st.geometry = DockMetrics::compute_geometry(
        &st.settings,
        dock_area(&st.settings, st.role, monitor.dip_bounds()),
        st.content_length,
    );
    layout_slots(&mut st);
    let win_w = st.geometry.window_rect.width.ceil().max(1.0) as u32;
    let win_h = st.geometry.window_rect.height.ceil().max(1.0) as u32;
    st.target = st.ctx.create_wic_target(win_w, win_h, scale);
    unsafe {
        paint_dock(&mut st, None);
    }
    st.target
        .as_ref()
        .ok_or_else(|| "missing WIC target".to_string())?
        .to_rgba_image()
}

/// Renders a single built-in widget's Medium and Small Direct2D pills side-by-side.
pub fn render_widget_pair_png(
    out: &std::path::Path,
    widget_id: &str,
    settings: &AppSettings,
    tokens: &ThemeTokens,
    data: &WidgetDataContext<'_>,
    scale: f32,
) -> Result<(u32, u32), String> {
    let mut med_s = settings.clone();
    med_s.widget_sizes.remove(widget_id);
    let med = render_widget_strip_image(&[widget_id.to_string()], &med_s, tokens, data, scale)?;

    let mut sm_s = settings.clone();
    sm_s.widget_sizes
        .insert(widget_id.to_string(), "small".into());
    let sm = render_widget_strip_image(&[widget_id.to_string()], &sm_s, tokens, data, scale)?;

    let gap = (14.0 * scale).round() as u32;
    let total_w = med.width() + gap + sm.width();
    let total_h = med.height().max(sm.height());
    let mut canvas = image::RgbaImage::new(total_w, total_h);
    image::imageops::overlay(&mut canvas, &med, 0, ((total_h - med.height()) / 2) as i64);
    image::imageops::overlay(
        &mut canvas,
        &sm,
        (med.width() + gap) as i64,
        ((total_h - sm.height()) / 2) as i64,
    );
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    canvas.save(out).map_err(|e| format!("PNG save: {e}"))?;
    Ok((total_w, total_h))
}

/// Renders a custom/marketplace widget strip directly from Direct2D to a PNG file.
pub fn render_widget_showcase_png(
    out: &std::path::Path,
    widget_ids: &[String],
    settings: &AppSettings,
    tokens: &ThemeTokens,
    data: &WidgetDataContext<'_>,
    scale: f32,
) -> Result<(u32, u32), String> {
    let img = render_widget_strip_image(widget_ids, settings, tokens, data, scale)?;
    if let Some(parent) = out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    img.save(out).map_err(|e| format!("PNG save: {e}"))?;
    Ok((img.width(), img.height()))
}
