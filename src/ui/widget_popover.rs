//! Small detail cards that open above a dock widget (weather forecast, system history,
//! month calendar, drives). The Direct2D surface is created on first open and released
//! when the card closes, so an unused popover costs no GPU memory.

use crate::config::{AiUsageRing, AppSettings, Localization, SurfaceKind, TemperatureUnit};
use crate::hardware::brightness::MonitorBrightnessEntry;
use crate::hardware::processes::TopProcessStats;
use crate::hardware::quick_settings::{QuickSettingsAction, QuickSettingsService};
use crate::hardware::stats::{HardwareSnapshot, StorageDriveInfo};
use crate::hardware::usb::RemovableDrive;
use crate::hardware::weather::{WeatherService, WeatherSnapshot};
use crate::hardware::{AiProviderId, AiQuotaInfo, WirelessDeviceBattery};
use crate::layout::RectF;
use crate::platform::backdrop::{apply_window_backdrop, BackdropKind, CornerKind};
use crate::platform::monitors::MonitorInfoData;
use crate::productivity::{CalendarEvent, NoteItem};
use crate::render::engine::{
    d2d_color, d2d_rect, RenderContext, TextAlign, TextWeight, WindowTarget,
};
use crate::render::primitives::{
    draw_battery_gauge, draw_button_bg, draw_flyout_surface, draw_glyph, draw_ring_meter,
    draw_slider, draw_solar_arc, lighten, slider_thumb_color, GlyphKind,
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
use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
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
    TopProcesses {
        mode_cpu: bool,
        hw: HardwareSnapshot,
        procs: TopProcessStats,
    },
    Brightness {
        percent: u32,
        monitors: Vec<MonitorBrightnessEntry>,
        night_light_on: bool,
    },
    NetSpeed {
        hw: HardwareSnapshot,
    },
    Battery {
        hw: HardwareSnapshot,
    },
    UsbEject {
        drives: Vec<RemovableDrive>,
    },
    VirtualDesktops {
        index: u32,
        count: u32,
    },
    PowerMenu {
        battery_pct: Option<u8>,
        charging: bool,
    },
    Clock {
        world: Vec<(String, i32)>,
        h24: bool,
    },
    SunriseSunset {
        snap: crate::productivity::sunrise::SolarSnapshot,
        lat: f64,
        lon: f64,
    },
    DayProgress {
        snap: crate::widgets::DayProgressSnapshot,
    },
    Stopwatch {
        running: bool,
        elapsed_sec: u32,
        laps: Vec<u32>,
    },
    Countdown {
        running: bool,
        total_sec: u32,
        remaining_sec: u32,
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
        mic_muted: bool,
        battery_pct: Option<u8>,
        battery_charging: bool,
        /// Battery readings, shown next to paired Bluetooth devices.
        wireless: Vec<crate::hardware::wireless_battery::WirelessDeviceBattery>,
    },
    KeyboardLayout {
        layouts: Vec<crate::hardware::stats::KeyboardLayoutEntry>,
        active_code: String,
    },
    Notes {
        items: Vec<NoteItem>,
    },
    ScreenTime {
        total_formatted: String,
        total_secs: u64,
        hourly_secs: [u64; 24],
        top_apps: Vec<(String, u64)>,
    },
    Calendar {
        events: Vec<CalendarEvent>,
    },
    Focus {
        running: bool,
        is_break: bool,
        remaining_sec: u32,
        total_sec: u32,
        session_index: i32,
        total_sessions: i32,
        work_minutes: i32,
        break_minutes: i32,
    },
    RecentFiles {
        files: Vec<crate::platform::shell::RecentFileEntry>,
    },
    Clipboard {
        preview: String,
        char_count: usize,
    },
    BluetoothBattery {
        devices: Vec<WirelessDeviceBattery>,
    },
    AiLimits {
        quotas: Vec<AiQuotaInfo>,
        focused: Option<AiProviderId>,
        ring_mode: AiUsageRing,
        refreshing: bool,
        last_updated: String,
        show_all: bool,
    },
    PowerToys {
        installed: bool,
        awake_on: bool,
    },
    Crypto {
        tickers: Vec<crate::hardware::market::CryptoTicker>,
        last_updated: String,
    },
    Currency {
        from: String,
        to: String,
        amount: f64,
        rate: Option<f64>,
        date: String,
    },
    GitHubActivity {
        username: String,
        summary: String,
        push_count: usize,
        events: Vec<crate::hardware::market::GitHubEventSummary>,
    },
    ColorPicker {
        history: Vec<(String, u8, u8, u8)>,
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
            // Five forecast rows plus the footer; 330 clipped the last day.
            PopoverContent::Weather { .. } => (340.0, 356.0),
            PopoverContent::System { hw } => {
                let rows = if hw.gpu_percent.is_some() { 3.0 } else { 2.0 };
                (360.0, 102.0 + rows * 82.0)
            }
            PopoverContent::TopProcesses { .. } => (356.0, 304.0),
            PopoverContent::Brightness { monitors, .. } => {
                let rows = monitors.len().clamp(1, 4) as f32;
                (352.0, 166.0 + rows * 52.0)
            }
            PopoverContent::NetSpeed { .. } => (360.0, 330.0),
            PopoverContent::Battery { .. } => (344.0, 250.0),
            PopoverContent::UsbEject { drives } => {
                let rows = drives.len().clamp(1, 5) as f32;
                (352.0, 108.0 + rows * 56.0)
            }
            PopoverContent::VirtualDesktops { .. } => (336.0, 224.0),
            PopoverContent::PowerMenu { .. } => (336.0, 236.0),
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
            PopoverContent::SunriseSunset { .. } => (356.0, 342.0),
            PopoverContent::DayProgress { .. } => (352.0, 336.0),
            PopoverContent::Stopwatch { laps, .. } => {
                let n = laps.len().min(6);
                let body = if n == 0 { 26.0 } else { n as f32 * 30.0 };
                (344.0, 204.0 + body)
            }
            PopoverContent::Countdown { .. } => (352.0, 286.0),
            PopoverContent::Storage { drives } => {
                (380.0, 110.0 + drives.len().clamp(1, 6) as f32 * 66.0)
            }
            PopoverContent::Todos { items } => {
                let rows = items.len().clamp(1, TODO_MAX_ROWS) as f32;
                (340.0, 66.0 + rows * TODO_ROW_H + TODO_ROW_H + 70.0)
            }
            PopoverContent::QuickSettings { .. } => (360.0, 356.0),
            PopoverContent::KeyboardLayout { layouts, .. } => {
                let rows = layouts.len().clamp(1, 8) as f32;
                (328.0, 52.0 + rows * 46.0 + 56.0)
            }
            PopoverContent::Notes { items } => {
                let rows = items.len().clamp(1, 8) as f32;
                (340.0, 66.0 + rows * TODO_ROW_H + TODO_ROW_H + 64.0)
            }
            PopoverContent::ScreenTime { top_apps, .. } => {
                let rows = top_apps.len().clamp(1, 6) as f32;
                (352.0, 146.0 + rows * 32.0 + 54.0)
            }
            PopoverContent::Calendar { events } => {
                let rows = events.len().clamp(1, 6) as f32;
                (356.0, 86.0 + rows * 44.0 + 58.0)
            }
            PopoverContent::Focus { .. } => (352.0, 312.0),
            PopoverContent::RecentFiles { files } => {
                let rows = files.len().clamp(1, 8) as f32;
                (364.0, 56.0 + rows * 42.0 + 56.0)
            }
            PopoverContent::Clipboard { .. } => (352.0, 218.0),
            PopoverContent::BluetoothBattery { devices } => {
                // Grid of battery rings, up to four per row (two rows max).
                let rows = devices.len().clamp(1, 8).div_ceil(BATTERY_COLS) as f32;
                (340.0, 52.0 + rows * BATTERY_CELL_H + 58.0)
            }
            PopoverContent::AiLimits {
                quotas,
                focused,
                show_all,
                ..
            } => {
                let focused_h = if focused.is_some_and(|fp| quotas.iter().any(|q| q.provider == fp))
                {
                    114.0
                } else {
                    0.0
                };
                let active_cnt = quotas.iter().filter(|q| q.configured).count();
                let list_h = if *show_all {
                    quotas.len().clamp(1, 12).div_ceil(2) as f32 * 52.0
                } else {
                    let rows = if active_cnt > 0 {
                        active_cnt.clamp(1, 6)
                    } else {
                        quotas.len().clamp(1, 4)
                    };
                    rows as f32 * 56.0
                };
                (384.0, 42.0 + 34.0 + focused_h + list_h + 56.0)
            }
            PopoverContent::PowerToys { .. } => (348.0, 338.0),
            PopoverContent::Crypto { tickers, .. } => {
                let rows = tickers.len().clamp(1, 6) as f32;
                (364.0, 56.0 + rows * 52.0 + 56.0)
            }
            PopoverContent::Currency { .. } => (356.0, 276.0),
            PopoverContent::GitHubActivity { events, .. } => {
                let rows = events.len().clamp(1, 6) as f32;
                (356.0, 72.0 + rows * 38.0 + 56.0)
            }
            PopoverContent::ColorPicker { history } => {
                let rows = history.len().clamp(1, 6) as f32;
                (344.0, 56.0 + rows * 44.0 + 56.0)
            }
            PopoverContent::CustomScript { .. } => (368.0, 276.0),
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
    brightness_sliders: Vec<(String, RectF)>,
    brightness_drag: Option<String>,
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
            brightness_sliders: Vec::new(),
            brightness_drag: None,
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
        st.brightness_sliders.clear();
        st.brightness_drag = None;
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
            if (self.state.qs_dragging.is_some()
                && matches!(content, PopoverContent::QuickSettings { .. }))
                || (self.state.brightness_drag.is_some()
                    && matches!(content, PopoverContent::Brightness { .. }))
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

    pub fn current_anchor(&self) -> RectF {
        self.state.anchor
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
            if let Some(ref mon_id) = st.brightness_drag.clone() {
                if let Some((_, r)) = st.brightness_sliders.iter().find(|(id, _)| id == mon_id) {
                    let frac = ((px - (r.x + 8.0)) / (r.width - 16.0).max(1.0)).clamp(0.0, 1.0);
                    let pct = (frac * 100.0).round().clamp(5.0, 100.0) as u32;
                    if let Some(PopoverContent::Brightness {
                        percent, monitors, ..
                    }) = st.content.as_mut()
                    {
                        *percent = pct;
                        for m in monitors.iter_mut() {
                            if &m.id == mon_id {
                                m.percent = pct;
                            }
                        }
                        let cmd = if monitors.len() <= 1 {
                            format!("brightness_set:{pct}")
                        } else {
                            format!("brightness_mon:{mon_id}:{pct}")
                        };
                        let _ = st.tx.send(DockAction::SettingCommand(cmd));
                    }
                }
            }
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
            if matches!(st.content, Some(PopoverContent::Brightness { .. })) {
                for (mon_id, r) in st.brightness_sliders.clone() {
                    if r.contains(px, py) {
                        st.brightness_drag = Some(mon_id.clone());
                        SetCapture(hwnd);
                        let frac = ((px - (r.x + 8.0)) / (r.width - 16.0).max(1.0)).clamp(0.0, 1.0);
                        let pct = (frac * 100.0).round().clamp(5.0, 100.0) as u32;
                        if let Some(PopoverContent::Brightness {
                            percent, monitors, ..
                        }) = st.content.as_mut()
                        {
                            *percent = pct;
                            for m in monitors.iter_mut() {
                                if m.id == mon_id {
                                    m.percent = pct;
                                }
                            }
                            let cmd = if monitors.len() <= 1 {
                                format!("brightness_set:{pct}")
                            } else {
                                format!("brightness_mon:{mon_id}:{pct}")
                            };
                            let _ = st.tx.send(DockAction::SettingCommand(cmd));
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                        return LRESULT(0);
                    }
                }
            }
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
            if st.qs_dragging.take().is_some() || st.brightness_drag.take().is_some() {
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
                            "note_copy"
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
                    || action.starts_with("sw:")
                    || action.starts_with("cd:")
                    || action.starts_with("brightness_set:")
                    || action.starts_with("usb:")
                    || action.starts_with("vd:")
                    || action.starts_with("ai:")
                    || action.starts_with("kbd:")
                    || action.starts_with("focus:")
                    || action.starts_with("st:")
                    || action.starts_with("cal:")
                    || action.starts_with("rf:refresh")
                    || action.starts_with("clip:")
                    || action.starts_with("note_copy:")
                    || action.starts_with("mkt:")
                    || action.starts_with("fx:")
                    || action.starts_with("cs:")
                    || action == "pt:awake"
                    || action.starts_with("cp:copy:")
                    || action == "bt:refresh"
                    || action == "tp:toggle_mode"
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
        a if a.starts_with("settings:")
            || a.starts_with("pt:")
            || a.starts_with("cs:")
            || a.starts_with("pwr:")
            || a.starts_with("sys:")
            || a.starts_with("osk:")
            || a.starts_with("notif:")
            || a.starts_with("open:") =>
        {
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
    st.brightness_sliders.clear();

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
                    let hero_g = crate::render::primitives::weather_glyph(s.weather_code);
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(PAD, 44.0, 44.0, 44.0),
                        hero_g,
                        sky_tint(&st.tokens, hero_g),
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
                    let today = Local::now().date_naive();
                    for d in s.forecast.iter().take(5) {
                        let day = NaiveDate::parse_from_str(&d.date, "%Y-%m-%d")
                            .map(|nd| {
                                if nd == today {
                                    "Today".to_string()
                                } else {
                                    nd.format("%a").to_string()
                                }
                            })
                            .unwrap_or_else(|_| d.date.clone());
                        text!(
                            &day,
                            RectF::new(PAD, y, 44.0, 28.0),
                            12.0,
                            TextWeight::SemiBold,
                            TextAlign::Leading,
                            fg
                        );
                        // Each day shows its sky, so the week reads at a glance.
                        let dg = crate::render::primitives::weather_glyph(d.weather_code);
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(PAD + 44.0, y + 6.0, 16.0, 16.0),
                            dg,
                            sky_tint(&st.tokens, dg),
                        );
                        // Chance of rain (only when it is meaningful).
                        if let Some(p) = d.precip_chance.filter(|p| *p >= 10) {
                            let rain_col = ColorRgba::new(0.30, 0.60, 0.95, 1.0);
                            text!(
                                &format!("{p}%"),
                                RectF::new(PAD + 64.0, y, 30.0, 28.0),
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
                RectF::new(PAD, 12.0, w - 140.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let sum_txt = format!("CPU {:.0}% · RAM {:.0}%", hw.cpu_percent, hw.ram_percent);
            let pill_w = (st
                .ctx
                .measure_text(&sum_txt, &font, 11.0, TextWeight::SemiBold)
                + 16.0)
                .min(165.0);
            let pill_r = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
            draw_button_bg(&rt, pill_r, accent.with_alpha(0.16), true);
            text!(
                &sum_txt,
                pill_r,
                11.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                accent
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
        Some(PopoverContent::TopProcesses {
            mode_cpu,
            hw,
            procs,
        }) => {
            let title = if mode_cpu {
                "Top CPU Processes"
            } else {
                "Top Memory Processes"
            };
            let badge = if mode_cpu {
                format!("System {:.0}%", hw.cpu_percent)
            } else {
                format!("{:.1} / {:.0} GB", hw.ram_used_gb, hw.ram_total_gb)
            };
            text!(
                title,
                RectF::new(PAD, 12.0, w - 130.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let pill_w = (st
                .ctx
                .measure_text(&badge, &font, 11.0, TextWeight::SemiBold)
                + 16.0)
                .min(140.0);
            let pill_r = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
            draw_button_bg(&rt, pill_r, accent.with_alpha(0.16), true);
            text!(
                &badge,
                pill_r,
                11.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                accent
            );

            let mut y = 44.0;
            if mode_cpu {
                if procs.top_cpu_list.is_empty() {
                    text!(
                        "Sampling active processes…",
                        RectF::new(PAD, y + 40.0, w, 24.0),
                        12.0,
                        TextWeight::Normal,
                        TextAlign::Center,
                        fg2
                    );
                } else {
                    for (idx, (exe, pid, pct)) in procs.top_cpu_list.iter().take(5).enumerate() {
                        let name = &crate::productivity::screentime::friendly_app_name(exe);
                        let r = RectF::new(PAD, y, w, 36.0);
                        draw_button_bg(&rt, r, st.tokens.widget_card, false);
                        let frac = (*pct / 100.0).clamp(0.0, 1.0);
                        let col = if *pct >= 65.0 {
                            st.tokens.danger
                        } else if *pct >= 30.0 {
                            st.tokens.warning
                        } else {
                            accent
                        };
                        text!(
                            &format!("{}. {name}", idx + 1),
                            RectF::new(r.x + 10.0, r.y + 4.0, w - 120.0, 18.0),
                            12.0,
                            TextWeight::SemiBold,
                            TextAlign::Leading,
                            fg
                        );
                        text!(
                            &format!("PID {pid}  ·  {pct:.1}%"),
                            RectF::new(r.x + 10.0, r.y + 4.0, w - 20.0, 18.0),
                            11.5,
                            TextWeight::SemiBold,
                            TextAlign::Trailing,
                            col
                        );
                        draw_button_bg(
                            &rt,
                            RectF::new(r.x + 10.0, r.y + 26.0, w - 20.0, 4.5),
                            fg2.with_alpha(0.16),
                            true,
                        );
                        draw_button_bg(
                            &rt,
                            RectF::new(r.x + 10.0, r.y + 26.0, ((w - 20.0) * frac).max(4.5), 4.5),
                            col,
                            true,
                        );
                        y += 41.0;
                    }
                }
            } else if procs.top_ram_list.is_empty() {
                text!(
                    "Sampling active processes…",
                    RectF::new(PAD, y + 40.0, w, 24.0),
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Center,
                    fg2
                );
            } else {
                let total_mb = (hw.ram_total_gb * 1024.0).max(1024.0);
                for (idx, (exe, pid, mb)) in procs.top_ram_list.iter().take(5).enumerate() {
                    let name = &crate::productivity::screentime::friendly_app_name(exe);
                    let r = RectF::new(PAD, y, w, 36.0);
                    draw_button_bg(&rt, r, st.tokens.widget_card, false);
                    let frac = (*mb as f32 / total_mb).clamp(0.0, 1.0);
                    let col = if frac >= 0.35 {
                        st.tokens.warning
                    } else {
                        accent
                    };
                    text!(
                        &format!("{}. {name}", idx + 1),
                        RectF::new(r.x + 10.0, r.y + 4.0, w - 135.0, 18.0),
                        12.0,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        fg
                    );
                    text!(
                        &format!(
                            "PID {pid}  ·  {}",
                            crate::hardware::processes::format_ram_mb(*mb)
                        ),
                        RectF::new(r.x + 10.0, r.y + 4.0, w - 20.0, 18.0),
                        11.5,
                        TextWeight::SemiBold,
                        TextAlign::Trailing,
                        col
                    );
                    draw_button_bg(
                        &rt,
                        RectF::new(r.x + 10.0, r.y + 26.0, w - 20.0, 4.5),
                        fg2.with_alpha(0.16),
                        true,
                    );
                    draw_button_bg(
                        &rt,
                        RectF::new(r.x + 10.0, r.y + 26.0, ((w - 20.0) * frac).max(4.5), 4.5),
                        col,
                        true,
                    );
                    y += 41.0;
                }
            }
            buttons.push(("Task Manager".into(), "taskmgr".into()));
        }
        Some(PopoverContent::Brightness {
            percent,
            monitors,
            night_light_on,
        }) => {
            text!(
                "Display Brightness",
                RectF::new(PAD, 12.0, w - 90.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let pill_r = RectF::new(PAD + w - 58.0, 12.0, 58.0, 22.0);
            draw_button_bg(&rt, pill_r, st.tokens.warning.with_alpha(0.20), true);
            text!(
                &format!("{percent}%"),
                pill_r,
                11.5,
                TextWeight::Bold,
                TextAlign::Center,
                st.tokens.warning
            );

            let mut y = 44.0;
            let mon_list: Vec<(String, String, u32)> = if monitors.is_empty() {
                vec![("internal".into(), "Display".into(), percent)]
            } else {
                monitors
                    .iter()
                    .take(4)
                    .map(|m| (m.id.clone(), m.name.clone(), m.percent))
                    .collect()
            };
            for (mon_id, mon_name, pct) in mon_list {
                text!(
                    &mon_name,
                    RectF::new(PAD, y, w - 60.0, 18.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    &format!("{pct}%"),
                    RectF::new(PAD + w - 56.0, y, 56.0, 18.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Trailing,
                    fg2
                );
                let s_rect = RectF::new(PAD, y + 20.0, w, 24.0);
                draw_slider(
                    &rt,
                    s_rect,
                    pct as f32 / 100.0,
                    fg2.with_alpha(0.22),
                    st.tokens.warning,
                    slider_thumb_color(st.tokens.is_dark),
                );
                st.brightness_sliders.push((mon_id, s_rect));
                y += 52.0;
            }

            let chip_w = (w - 18.0) / 4.0;
            for (i, pct) in [25u32, 50, 75, 100].iter().enumerate() {
                let r = RectF::new(PAD + i as f32 * (chip_w + 6.0), y + 4.0, chip_w, 28.0);
                let active = percent.abs_diff(*pct) <= 2;
                let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                let bg = if active {
                    st.tokens.warning.with_alpha(if hov { 0.34 } else { 0.22 })
                } else if hov {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                };
                draw_button_bg(&rt, r, bg, false);
                text!(
                    &format!("{pct}%"),
                    r,
                    11.5,
                    if active {
                        TextWeight::SemiBold
                    } else {
                        TextWeight::Normal
                    },
                    TextAlign::Center,
                    if active { st.tokens.warning } else { fg }
                );
                st.buttons
                    .push((format!("{pct}%"), format!("brightness_set:{pct}"), r));
            }

            let nl_r = RectF::new(PAD, y + 40.0, w, 30.0);
            let nl_hov = st.hover.is_some_and(|(hx, hy)| nl_r.contains(hx, hy));
            draw_button_bg(
                &rt,
                nl_r,
                if night_light_on {
                    accent.with_alpha(if nl_hov { 0.32 } else { 0.22 })
                } else if nl_hov {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                },
                false,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(nl_r.x + 10.0, nl_r.y + 6.0, 18.0, 18.0),
                if night_light_on {
                    GlyphKind::NightLight
                } else {
                    GlyphKind::Weather
                },
                if night_light_on { accent } else { fg2 },
            );
            text!(
                "Night Light",
                RectF::new(nl_r.x + 36.0, nl_r.y, 140.0, nl_r.height),
                12.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg
            );
            text!(
                if night_light_on { "On" } else { "Off" },
                RectF::new(nl_r.right() - 60.0, nl_r.y, 48.0, nl_r.height),
                11.5,
                TextWeight::SemiBold,
                TextAlign::Trailing,
                if night_light_on { accent } else { fg2 }
            );
            st.buttons
                .push(("Night Light".into(), "qs_nightlight".into(), nl_r));
            buttons.push(("Display settings".into(), "ms-settings:display".into()));
        }
        Some(PopoverContent::NetSpeed { hw }) => {
            use crate::hardware::stats::{format_bytes_total, format_net_speed};
            text!(
                "Network Traffic",
                RectF::new(PAD, 12.0, w - 120.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let tot_str = format!(
                "Session {}",
                format_bytes_total(hw.net_session_rx + hw.net_session_tx)
            );
            let pill_w = (st
                .ctx
                .measure_text(&tot_str, &font, 11.0, TextWeight::SemiBold)
                + 16.0)
                .min(165.0);
            let pill_r = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
            draw_button_bg(&rt, pill_r, accent.with_alpha(0.16), true);
            text!(
                &tot_str,
                pill_r,
                11.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                accent
            );

            let cw = (w - 8.0) * 0.5;
            let cards = [
                (
                    "Download ↓",
                    format_net_speed(hw.net_down_bps),
                    format!("Total {}", format_bytes_total(hw.net_session_rx)),
                    accent,
                ),
                (
                    "Upload ↑",
                    format_net_speed(hw.net_up_bps),
                    format!("Total {}", format_bytes_total(hw.net_session_tx)),
                    st.tokens.success,
                ),
            ];
            for (i, (lbl, spd, sub, col)) in cards.iter().enumerate() {
                let r = RectF::new(PAD + i as f32 * (cw + 8.0), 42.0, cw, 64.0);
                draw_button_bg(&rt, r, st.tokens.widget_card, false);
                text!(
                    lbl,
                    RectF::new(r.x + 10.0, r.y + 6.0, r.width - 20.0, 16.0),
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    *col
                );
                text!(
                    spd,
                    RectF::new(r.x + 10.0, r.y + 23.0, r.width - 20.0, 22.0),
                    15.5,
                    TextWeight::Bold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    sub,
                    RectF::new(r.x + 10.0, r.y + 44.0, r.width - 20.0, 15.0),
                    10.5,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
            }

            let normalize_hist = |vals: &[f32]| -> Vec<f32> {
                let peak = vals.iter().copied().fold(10.0f32, f32::max);
                vals.iter()
                    .map(|v| (v / peak * 100.0).clamp(0.0, 100.0))
                    .collect()
            };
            let down_norm = normalize_hist(&hw.net_down_history);
            let up_norm = normalize_hist(&hw.net_up_history);
            let down_peak = hw.net_down_history.iter().copied().fold(0.0f32, f32::max);
            let up_peak = hw.net_up_history.iter().copied().fold(0.0f32, f32::max);
            let mut y = 118.0;
            for (lbl, norm, peak_kb, col) in [
                ("Download History", &down_norm, down_peak, accent),
                ("Upload History", &up_norm, up_peak, st.tokens.success),
            ] {
                text!(
                    lbl,
                    RectF::new(PAD, y, 140.0, 18.0),
                    11.5,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    &format!("Peak {}", format_net_speed((peak_kb * 1024.0) as u64)),
                    RectF::new(PAD + 140.0, y, w - 140.0, 18.0),
                    11.0,
                    TextWeight::Normal,
                    TextAlign::Trailing,
                    fg2
                );
                let g = RectF::new(PAD, y + 20.0, w, 46.0);
                draw_button_bg(&rt, g, fg2.with_alpha(0.08), false);
                draw_area_graph(
                    &rt,
                    &st.ctx,
                    RectF::new(g.x + 4.0, g.y + 4.0, g.width - 8.0, g.height - 8.0),
                    norm,
                    col,
                );
                y += 76.0;
            }
            buttons.push((
                "Network settings".into(),
                "ms-settings:network-status".into(),
            ));
        }
        Some(PopoverContent::Battery { hw }) => {
            let pct = hw.battery_percent;
            let (status_lbl, status_col) = if hw.battery_charging {
                ("Charging", st.tokens.success)
            } else if hw.energy_saver_active {
                ("Energy Saver", st.tokens.warning)
            } else if pct.is_some_and(|p| p <= 10) {
                ("Critical", st.tokens.danger)
            } else if pct.is_some_and(|p| p <= 20) {
                ("Low", st.tokens.warning)
            } else if pct.is_some() {
                (
                    if hw.battery_ac_online && pct.is_some_and(|p| p >= 99) {
                        "Full"
                    } else if hw.battery_ac_online {
                        "Plugged in"
                    } else {
                        "On Battery"
                    },
                    accent,
                )
            } else {
                ("AC Power", accent)
            };
            // The gauge speaks battery health (green / amber / red), not the
            // theme accent, matching the dock tile.
            let gauge_col = if hw.battery_charging {
                st.tokens.success
            } else {
                match pct {
                    Some(p) if p <= 10 => st.tokens.danger,
                    Some(p) if p <= 20 => st.tokens.warning,
                    Some(_) if hw.energy_saver_active => st.tokens.warning,
                    Some(_) => st.tokens.success,
                    None => accent,
                }
            };
            text!(
                "Power & Battery",
                RectF::new(PAD, 12.0, w - 110.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let pill_w = 92.0;
            let pill_r = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
            draw_button_bg(&rt, pill_r, status_col.with_alpha(0.18), true);
            text!(
                status_lbl,
                pill_r,
                11.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                status_col
            );

            let hero = RectF::new(PAD, 42.0, w, 78.0);
            draw_button_bg(&rt, hero, st.tokens.widget_card, false);
            draw_battery_gauge(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(hero.x + 14.0, hero.y + 27.0, 44.0, 24.0),
                pct,
                hw.battery_charging,
                fg,
                gauge_col,
            );
            let big = pct.map(|p| format!("{p}%")).unwrap_or_else(|| "AC".into());
            text!(
                &big,
                RectF::new(hero.x + 72.0, hero.y + 10.0, hero.width - 84.0, 36.0),
                28.0,
                TextWeight::Bold,
                TextAlign::Leading,
                fg
            );
            let sub = if hw.battery_charging {
                "Charger connected · Replenishing".into()
            } else if let Some(secs) = hw.battery_life_secs {
                format!(
                    "Estimated {} remaining",
                    crate::productivity::sunrise::format_duration_hm(secs / 60)
                )
            } else if pct.is_some() {
                if hw.battery_ac_online && pct.is_some_and(|p| p >= 99) {
                    "Fully charged · on AC power".into()
                } else if hw.battery_ac_online {
                    "Connected to AC power".into()
                } else {
                    "Discharging on battery".into()
                }
            } else {
                "Desktop / AC power supply".into()
            };
            text!(
                &sub,
                RectF::new(hero.x + 72.0, hero.y + 46.0, hero.width - 84.0, 18.0),
                11.5,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2
            );

            let cw = (w - 8.0) * 0.5;
            let cards = [
                (
                    "Power Source",
                    if hw.battery_ac_online || pct.is_none() {
                        "AC Adapter"
                    } else {
                        "Internal Battery"
                    },
                ),
                (
                    "Energy Saver",
                    if hw.energy_saver_active {
                        "Active"
                    } else {
                        "Off"
                    },
                ),
            ];
            for (i, (k, v)) in cards.iter().enumerate() {
                let r = RectF::new(PAD + i as f32 * (cw + 8.0), 130.0, cw, 50.0);
                // The Energy Saver card is a door to its Windows switch: Windows has
                // no public API to flip it, so the card opens exactly that page.
                let actionable = i == 1;
                let hov = actionable && st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                let bg = if hov {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                };
                draw_button_bg(&rt, r, bg, false);
                text!(
                    k,
                    RectF::new(r.x + 10.0, r.y + 7.0, r.width - 20.0, 16.0),
                    10.5,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
                let v_col = if actionable && hw.energy_saver_active {
                    st.tokens.warning
                } else {
                    fg
                };
                text!(
                    v,
                    RectF::new(r.x + 10.0, r.y + 24.0, r.width - 20.0, 18.0),
                    12.5,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    v_col
                );
                if actionable {
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(r.right() - 22.0, r.y + (r.height - 12.0) * 0.5, 12.0, 12.0),
                        GlyphKind::ChevronRight,
                        if hov { fg } else { fg2 },
                    );
                    st.buttons
                        .push(("Energy Saver".into(), "ms-settings:batterysaver".into(), r));
                }
            }
            buttons.push(("Power & battery".into(), "ms-settings:powersleep".into()));
        }
        Some(PopoverContent::UsbEject { drives }) => {
            text!(
                "Removable Drives",
                RectF::new(PAD, 12.0, w - 80.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let pill_r = RectF::new(PAD + w - 68.0, 12.0, 68.0, 22.0);
            draw_button_bg(&rt, pill_r, accent.with_alpha(0.16), true);
            text!(
                &format!("{} found", drives.len()),
                pill_r,
                11.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                accent
            );
            if drives.is_empty() {
                text!(
                    "No removable USB drives connected",
                    RectF::new(PAD, 58.0, w, 28.0),
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Center,
                    fg2
                );
            } else {
                let mut y = 44.0;
                for d in drives.iter().take(5) {
                    let row = RectF::new(PAD, y, w, 48.0);
                    draw_button_bg(&rt, row, st.tokens.widget_card, false);
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(row.x + 10.0, row.y + 15.0, 18.0, 18.0),
                        GlyphKind::Usb,
                        accent,
                    );
                    let title = crate::widgets::usb_drive_title(d);
                    text!(
                        &title,
                        RectF::new(row.x + 36.0, row.y + 6.0, w - 166.0, 18.0),
                        12.0,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        fg
                    );
                    let sub = if d.total_gb > 0.05 {
                        format!("{:.1} GB free of {:.1} GB", d.free_gb, d.total_gb)
                    } else {
                        "Ready to safely eject".into()
                    };
                    text!(
                        &sub,
                        RectF::new(row.x + 36.0, row.y + 24.0, w - 166.0, 16.0),
                        10.5,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        fg2
                    );
                    let open_r = RectF::new(row.right() - 122.0, row.y + 10.0, 54.0, 28.0);
                    let open_hov = st.hover.is_some_and(|(hx, hy)| open_r.contains(hx, hy));
                    draw_button_bg(
                        &rt,
                        open_r,
                        if open_hov {
                            st.tokens.widget_card_hover
                        } else {
                            fg2.with_alpha(0.14)
                        },
                        false,
                    );
                    text!(
                        "Open",
                        open_r,
                        11.0,
                        TextWeight::SemiBold,
                        TextAlign::Center,
                        fg
                    );
                    st.buttons
                        .push(("Open".into(), format!("usb:open:{}", d.letter), open_r));

                    let ej_r = RectF::new(row.right() - 62.0, row.y + 10.0, 54.0, 28.0);
                    let ej_hov = st.hover.is_some_and(|(hx, hy)| ej_r.contains(hx, hy));
                    draw_button_bg(
                        &rt,
                        ej_r,
                        if ej_hov {
                            crate::render::primitives::lighten(accent, 0.12)
                        } else {
                            accent
                        },
                        false,
                    );
                    text!(
                        "Eject",
                        ej_r,
                        11.0,
                        TextWeight::SemiBold,
                        TextAlign::Center,
                        ColorRgba::new(1.0, 1.0, 1.0, 1.0)
                    );
                    st.buttons
                        .push(("Eject".into(), format!("usb:eject:{}", d.letter), ej_r));
                    y += 56.0;
                }
            }
            buttons.push(("Refresh".into(), "usb:refresh".into()));
        }
        Some(PopoverContent::VirtualDesktops { index, count }) => {
            let cnt = count.max(1);
            let idx = index.clamp(1, cnt);
            text!(
                "Virtual Desktops",
                RectF::new(PAD, 12.0, w - 100.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let pill_r = RectF::new(PAD + w - 82.0, 12.0, 82.0, 22.0);
            draw_button_bg(&rt, pill_r, accent.with_alpha(0.16), true);
            text!(
                &format!("Desk {idx}/{cnt}"),
                pill_r,
                11.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                accent
            );

            // Visual desktop tiles strip.
            let shown = cnt.clamp(1, 6);
            let gap = 6.0;
            let tile_w = (w - gap * (shown as f32 - 1.0)) / shown as f32;
            for i in 1..=shown {
                let r = RectF::new(PAD + (i - 1) as f32 * (tile_w + gap), 44.0, tile_w, 54.0);
                let active = i == idx;
                draw_button_bg(
                    &rt,
                    r,
                    if active {
                        accent.with_alpha(0.24)
                    } else {
                        st.tokens.widget_card
                    },
                    false,
                );
                if active {
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(accent), None) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(r.x, r.y, r.width, r.height),
                            radiusX: 6.0,
                            radiusY: 6.0,
                        };
                        rt.DrawRoundedRectangle(&rr, &br, 1.5, None);
                    }
                }
                text!(
                    &i.to_string(),
                    r,
                    15.0,
                    TextWeight::Bold,
                    TextAlign::Center,
                    if active { accent } else { fg }
                );
            }

            let bw = (w - 8.0) * 0.5;
            for (i, (lbl, act)) in [
                ("← Previous", "vd:prev"),
                ("Next →", "vd:next"),
                ("+ New Desktop", "vd:new"),
                ("Close Current", "vd:close"),
            ]
            .iter()
            .enumerate()
            {
                let col = (i % 2) as f32;
                let row = (i / 2) as f32;
                let r = RectF::new(PAD + col * (bw + 8.0), 108.0 + row * 34.0, bw, 28.0);
                let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                draw_button_bg(
                    &rt,
                    r,
                    if hov {
                        st.tokens.widget_card_hover
                    } else {
                        st.tokens.widget_card
                    },
                    false,
                );
                text!(lbl, r, 11.5, TextWeight::SemiBold, TextAlign::Center, fg);
                st.buttons.push(((*lbl).into(), (*act).into(), r));
            }
            buttons.push(("Task View".into(), "vd:taskview".into()));
        }
        Some(PopoverContent::PowerMenu {
            battery_pct,
            charging,
        }) => {
            text!(
                "Power Options",
                RectF::new(PAD, 12.0, w - 100.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            if let Some(p) = battery_pct {
                // "84%" alone did not say what it measured.
                let b_txt = if charging {
                    format!("Charging {p}%")
                } else {
                    format!("Battery {p}%")
                };
                let pill_w = (st
                    .ctx
                    .measure_text(&b_txt, &font, 11.0, TextWeight::SemiBold)
                    + 18.0)
                    .max(68.0);
                let pill_r = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
                draw_button_bg(&rt, pill_r, st.tokens.success.with_alpha(0.16), true);
                text!(
                    &b_txt,
                    pill_r,
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    st.tokens.success
                );
            }
            let gap = 8.0;
            let tw = (w - gap) * 0.5;
            let th = 58.0;
            let tiles = [
                (
                    "Lock PC",
                    "Win+L",
                    "pwr:lock",
                    GlyphKind::LockClosed,
                    accent,
                ),
                (
                    "Sleep",
                    "Suspend PC",
                    "pwr:sleep",
                    GlyphKind::NightLight,
                    accent,
                ),
                (
                    "Restart",
                    "Reboot Windows",
                    "pwr:restart",
                    GlyphKind::Reset,
                    st.tokens.warning,
                ),
                (
                    "Shutdown",
                    "Power off",
                    "pwr:shutdown",
                    GlyphKind::Power,
                    st.tokens.danger,
                ),
            ];
            for (idx, (lbl, sub, act, gk, col)) in tiles.iter().enumerate() {
                let c = (idx % 2) as f32;
                let r_idx = (idx / 2) as f32;
                let r = RectF::new(PAD + c * (tw + gap), 44.0 + r_idx * (th + gap), tw, th);
                let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                let bg = if hov {
                    col.with_alpha(0.18)
                } else {
                    st.tokens.widget_card
                };
                draw_button_bg(&rt, r, bg, false);
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(r.x + 12.0, r.y + 19.0, 20.0, 20.0),
                    *gk,
                    if hov { *col } else { fg },
                );
                text!(
                    lbl,
                    RectF::new(r.x + 40.0, r.y + 10.0, r.width - 46.0, 20.0),
                    12.5,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    sub,
                    RectF::new(r.x + 40.0, r.y + 30.0, r.width - 46.0, 16.0),
                    10.5,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
                st.buttons.push(((*lbl).into(), (*act).into(), r));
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
                &now.format(if h24 { "%H:%M" } else { "%-I:%M %p" })
                    .to_string(),
                RectF::new(PAD, 28.0, w, 40.0),
                30.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg
            );
            text!(
                &format!(
                    "{}  ·  Week {}",
                    now.format("%-d %B %Y"),
                    now.iso_week().week()
                ),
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
                    if i >= 5 { fg2.with_alpha(0.7) } else { fg2 }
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
                    } else if day < now.day() {
                        // Days already behind you recede; the rest of the month reads first.
                        fg.with_alpha(0.42)
                    } else if col >= 5.0 {
                        fg2
                    } else {
                        fg
                    }
                );
            }
            if !world.is_empty() {
                let mut y = gy + 24.0 + month_rows() as f32 * 32.0 + 10.0;
                let utc = Utc::now();
                let local_min = now.offset().local_minus_utc() / 60;
                for (city, off) in world.iter().take(4) {
                    let h = ((utc.hour() as i32 + off).rem_euclid(24)) as u32;
                    text!(
                        city,
                        RectF::new(PAD, y, w - 150.0, 24.0),
                        12.0,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        fg
                    );
                    // "−3h", "+6h · Tomorrow": how far that city is from here, which
                    // is what you actually need before calling someone.
                    let diff_min = off * 60 - local_min;
                    let their_day = (utc + chrono::Duration::hours(*off as i64)).date_naive();
                    let day_lbl = match (their_day - now.date_naive()).num_days() {
                        1 => " · Tomorrow",
                        -1 => " · Yesterday",
                        _ => "",
                    };
                    let rel = if diff_min == 0 {
                        format!("Same time{day_lbl}")
                    } else {
                        let sign = if diff_min > 0 { "+" } else { "−" };
                        let a = diff_min.abs();
                        if a % 60 == 0 {
                            format!("{sign}{}h{day_lbl}", a / 60)
                        } else {
                            format!("{sign}{}h {}m{day_lbl}", a / 60, a % 60)
                        }
                    };
                    text!(
                        &rel,
                        RectF::new(PAD, y, w - 54.0, 24.0),
                        11.0,
                        TextWeight::Normal,
                        TextAlign::Trailing,
                        fg2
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
        Some(PopoverContent::SunriseSunset { snap, lat, lon }) => {
            use crate::productivity::sunrise::PolarDay;
            use crate::productivity::sunrise::{format_duration_hm, format_hours_hhmm};
            let polar = snap.polar;
            let dash = || "—".to_string();
            let sr = if polar.is_some() {
                dash()
            } else {
                format_hours_hhmm(snap.sunrise_hours)
            };
            let ss = if polar.is_some() {
                dash()
            } else {
                format_hours_hhmm(snap.sunset_hours)
            };
            let noon = if polar.is_some() {
                dash()
            } else {
                format_hours_hhmm(snap.solar_noon_hours)
            };
            let dl_mins = (snap.daylight_hours * 60.0).round() as u32;
            let dl_str = format_duration_hm(dl_mins);
            let until_str = format_duration_hm(snap.minutes_until_next);
            let next_lbl = match polar {
                Some(PolarDay::PolarNight) => {
                    "Polar night · the sun stays below the horizon".into()
                }
                Some(PolarDay::MidnightSun) => "Midnight sun · the sun stays up all day".into(),
                None if snap.next_is_sunset => format!("Sunset in {until_str}"),
                None => format!("Sunrise in {until_str}"),
            };
            let badge_col = if snap.is_daytime {
                st.tokens.warning
            } else {
                accent
            };
            let badge_txt = match polar {
                Some(PolarDay::PolarNight) => "Polar night".to_string(),
                Some(PolarDay::MidnightSun) => "Midnight sun".to_string(),
                None if snap.is_daytime => {
                    format!("Daylight · {:.0}%", snap.arc_progress * 100.0)
                }
                None => format!("Night · {:.0}%", snap.arc_progress * 100.0),
            };

            text!(
                "Sunrise & Sunset",
                RectF::new(PAD, 12.0, w - 120.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let pill_w = (st
                .ctx
                .measure_text(&badge_txt, &font, 11.0, TextWeight::SemiBold)
                + 16.0)
                .min(140.0);
            let pill_r = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
            draw_button_bg(&rt, pill_r, badge_col.with_alpha(0.18), true);
            text!(
                &badge_txt,
                pill_r,
                11.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                badge_col
            );

            // Hero solar arc card.
            let arc_card = RectF::new(PAD, 42.0, w, 108.0);
            draw_button_bg(&rt, arc_card, st.tokens.widget_card, false);
            draw_solar_arc(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(arc_card.x + 14.0, arc_card.y + 10.0, w - 28.0, 68.0),
                snap.arc_progress,
                snap.is_daytime,
                fg2,
                st.tokens.warning,
                accent,
                true,
            );
            text!(
                &format!("↑ {sr}"),
                RectF::new(arc_card.x + 14.0, arc_card.y + 82.0, 80.0, 18.0),
                12.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg
            );
            text!(
                &format!("Noon {noon}"),
                RectF::new(arc_card.x + 90.0, arc_card.y + 82.0, w - 180.0, 18.0),
                11.5,
                TextWeight::Normal,
                TextAlign::Center,
                fg2
            );
            text!(
                &format!("↓ {ss}"),
                RectF::new(arc_card.right() - 94.0, arc_card.y + 82.0, 80.0, 18.0),
                12.0,
                TextWeight::SemiBold,
                TextAlign::Trailing,
                fg
            );

            text!(
                &next_lbl,
                RectF::new(PAD, 158.0, w, 20.0),
                12.5,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg
            );

            let dawn = snap
                .civil_dawn_hours
                .map(format_hours_hhmm)
                .unwrap_or_else(|| "—".into());
            let dusk = snap
                .civil_dusk_hours
                .map(format_hours_hhmm)
                .unwrap_or_else(|| "—".into());
            let golden = if polar.is_some() {
                dash()
            } else {
                format!(
                    "{sr}–{} · {}–{ss}",
                    format_hours_hhmm(snap.sunrise_hours + 1.0),
                    format_hours_hhmm(snap.sunset_hours - 1.0)
                )
            };
            let cards = [
                ("Daylight", dl_str),
                (
                    "Night Length",
                    format_duration_hm(1440u32.saturating_sub(dl_mins)),
                ),
                (
                    "Civil Twilight",
                    if snap.civil_dawn_hours.is_none() && snap.civil_dusk_hours.is_none() {
                        "None today".to_string()
                    } else {
                        format!("{dawn} · {dusk}")
                    },
                ),
                ("Golden Hours", golden),
            ];
            let cw = (w - 8.0) * 0.5;
            let ch = 46.0;
            for (i, (k, v)) in cards.iter().enumerate() {
                let col = (i % 2) as f32;
                let row = (i / 2) as f32;
                let r = RectF::new(PAD + col * (cw + 8.0), 186.0 + row * (ch + 8.0), cw, ch);
                draw_button_bg(&rt, r, st.tokens.widget_card, false);
                text!(
                    k,
                    RectF::new(r.x + 10.0, r.y + 6.0, r.width - 20.0, 15.0),
                    10.5,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
                text!(
                    v,
                    RectF::new(r.x + 10.0, r.y + 22.0, r.width - 20.0, 18.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
            }
            let _ = (lat, lon);
            buttons.push(("Location settings…".into(), "settings:Widgets".into()));
        }
        Some(PopoverContent::DayProgress { snap }) => {
            use crate::productivity::sunrise::format_duration_hm;
            text!(
                "Day Progress",
                RectF::new(PAD, 12.0, w - 130.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let pill_txt = format!("{} · {}", snap.phase_label, snap.now_hhmm);
            let pill_w = (st
                .ctx
                .measure_text(&pill_txt, &font, 11.0, TextWeight::SemiBold)
                + 16.0)
                .min(140.0);
            let pill_r = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
            draw_button_bg(&rt, pill_r, accent.with_alpha(0.16), true);
            text!(
                &pill_txt,
                pill_r,
                11.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                accent
            );

            // Hero ring + elapsed/remaining summary.
            let hero = RectF::new(PAD, 42.0, w, 78.0);
            draw_button_bg(&rt, hero, st.tokens.widget_card, false);
            let ring_cx = hero.x + 42.0;
            let ring_cy = hero.y + hero.height * 0.5;
            let ring_r = 27.0;
            draw_ring_meter(
                &st.ctx.d2d_factory,
                &rt,
                ring_cx,
                ring_cy,
                ring_r,
                4.2,
                snap.day_frac,
                fg2.with_alpha(0.20),
                accent,
            );
            text!(
                &format!("{:.0}%", snap.day_frac * 100.0),
                RectF::new(
                    ring_cx - ring_r,
                    ring_cy - ring_r,
                    ring_r * 2.0,
                    ring_r * 2.0
                ),
                13.5,
                TextWeight::Bold,
                TextAlign::Center,
                fg
            );
            let info_x = hero.x + 84.0;
            let info_w = hero.width - 96.0;
            text!(
                &format!(
                    "{} elapsed · {} left",
                    format_duration_hm(snap.elapsed_sec / 60),
                    format_duration_hm(snap.remaining_sec / 60)
                ),
                RectF::new(info_x, hero.y + 14.0, info_w, 20.0),
                12.5,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg
            );
            text!(
                &format!(
                    "{} · Day {} of {} · {}",
                    snap.now_hhmmss, snap.year_day, snap.year_days, snap.year
                ),
                RectF::new(info_x, hero.y + 38.0, info_w, 18.0),
                11.5,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2
            );

            let bars = [
                (
                    "Today",
                    format!(
                        "{:.1}%  ·  {} / 24h",
                        snap.day_frac * 100.0,
                        format_duration_hm(snap.elapsed_sec / 60)
                    ),
                    snap.day_frac,
                    accent,
                ),
                (
                    "This Week",
                    format!(
                        "{:.1}%  ·  Day {}/7 ({})",
                        snap.week_frac * 100.0,
                        snap.week_day,
                        snap.weekday_short
                    ),
                    snap.week_frac,
                    st.tokens.success,
                ),
                (
                    "This Month",
                    format!(
                        "{:.1}%  ·  {} {}/{}",
                        snap.month_frac * 100.0,
                        snap.month_short,
                        snap.month_day,
                        snap.month_days
                    ),
                    snap.month_frac,
                    st.tokens.warning,
                ),
                (
                    "This Year",
                    format!(
                        "{:.1}%  ·  Day {}/{}",
                        snap.year_frac * 100.0,
                        snap.year_day,
                        snap.year_days
                    ),
                    snap.year_frac,
                    accent,
                ),
            ];
            let mut y = 132.0;
            for (lbl, right_txt, frac, col) in bars {
                text!(
                    lbl,
                    RectF::new(PAD, y, 110.0, 18.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    &right_txt,
                    RectF::new(PAD + 95.0, y, w - 95.0, 18.0),
                    11.5,
                    TextWeight::Normal,
                    TextAlign::Trailing,
                    fg2
                );
                let track = RectF::new(PAD, y + 22.0, w, 6.0);
                draw_button_bg(&rt, track, fg2.with_alpha(0.18), true);
                let fill_w = (w * frac.clamp(0.0, 1.0)).max(6.0);
                draw_button_bg(&rt, RectF::new(PAD, y + 22.0, fill_w, 6.0), col, true);
                y += 38.0;
            }
            buttons.push((
                "Date & time settings".into(),
                "ms-settings:dateandtime".into(),
            ));
        }
        Some(PopoverContent::Stopwatch {
            running,
            elapsed_sec,
            laps,
        }) => {
            use crate::widgets::focus::StopwatchState;
            let (status_lbl, status_col) = if running {
                ("Running", st.tokens.success)
            } else if elapsed_sec > 0 {
                ("Paused", st.tokens.warning)
            } else {
                ("Ready", fg2)
            };
            text!(
                "Stopwatch",
                RectF::new(PAD, 12.0, w - 100.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let pill_w = 72.0;
            let pill_r = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
            draw_button_bg(&rt, pill_r, status_col.with_alpha(0.18), true);
            text!(
                status_lbl,
                pill_r,
                11.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                status_col
            );

            let hero = RectF::new(PAD, 42.0, w, 70.0);
            draw_button_bg(&rt, hero, st.tokens.widget_card, false);
            let ring_cx = hero.x + 36.0;
            let ring_cy = hero.y + hero.height * 0.5;
            let sweep = if elapsed_sec > 0 {
                ((elapsed_sec % 60) as f32 / 60.0).max(0.03)
            } else {
                0.0
            };
            draw_ring_meter(
                &st.ctx.d2d_factory,
                &rt,
                ring_cx,
                ring_cy,
                22.0,
                3.6,
                sweep,
                fg2.with_alpha(0.20),
                if running {
                    st.tokens.success
                } else if elapsed_sec > 0 {
                    st.tokens.warning
                } else {
                    accent
                },
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(ring_cx - 9.0, ring_cy - 9.0, 18.0, 18.0),
                GlyphKind::Timer,
                fg,
            );
            let readout = StopwatchState::format_duration(elapsed_sec);
            text!(
                &readout,
                RectF::new(hero.x + 74.0, hero.y + 8.0, hero.width - 86.0, 36.0),
                28.0,
                TextWeight::Bold,
                TextAlign::Leading,
                fg
            );
            let sub = if laps.is_empty() {
                if running {
                    "Counting seconds · Tap Lap to split".into()
                } else {
                    "Tap Start to begin timing".into()
                }
            } else {
                let last_idx = laps.len() - 1;
                let prev = last_idx
                    .checked_sub(1)
                    .and_then(|i| laps.get(i).copied())
                    .unwrap_or(0);
                let split = laps[last_idx].saturating_sub(prev);
                format!(
                    "{} lap{} · Last +{}",
                    laps.len(),
                    if laps.len() == 1 { "" } else { "s" },
                    StopwatchState::format_duration(split)
                )
            };
            text!(
                &sub,
                RectF::new(hero.x + 74.0, hero.y + 44.0, hero.width - 86.0, 18.0),
                11.5,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2
            );

            // Interactive action row.
            let bw = (w - 16.0) / 3.0;
            let primary_lbl = if running {
                "Pause"
            } else if elapsed_sec > 0 {
                "Resume"
            } else {
                "Start"
            };
            let specs = [
                (primary_lbl, "sw:toggle", true),
                ("Lap", "sw:lap", false),
                ("Reset", "sw:reset", false),
            ];
            for (i, (lbl, act, is_pri)) in specs.iter().enumerate() {
                let r = RectF::new(PAD + i as f32 * (bw + 8.0), 122.0, bw, 34.0);
                let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                let bg = if *is_pri {
                    if hov {
                        crate::render::primitives::lighten(accent, 0.12)
                    } else {
                        accent
                    }
                } else if hov {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                };
                let tcol = if *is_pri {
                    ColorRgba::new(1.0, 1.0, 1.0, 1.0)
                } else {
                    fg
                };
                draw_button_bg(&rt, r, bg, false);
                text!(lbl, r, 12.0, TextWeight::SemiBold, TextAlign::Center, tcol);
                st.buttons.push(((*lbl).into(), (*act).into(), r));
            }

            text!(
                "Laps",
                RectF::new(PAD, 166.0, 120.0, 18.0),
                11.5,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            if !laps.is_empty() {
                text!(
                    &format!("{} total", laps.len()),
                    RectF::new(PAD + 120.0, 166.0, w - 120.0, 18.0),
                    11.0,
                    TextWeight::Normal,
                    TextAlign::Trailing,
                    fg2
                );
            }
            if laps.is_empty() {
                text!(
                    "Tap Lap while running to record splits",
                    RectF::new(PAD, 190.0, w, 24.0),
                    11.5,
                    TextWeight::Normal,
                    TextAlign::Center,
                    fg2
                );
            } else {
                let mut y = 190.0;
                for idx in (0..laps.len()).rev().take(6) {
                    let cum = laps[idx];
                    let prev = idx
                        .checked_sub(1)
                        .and_then(|i| laps.get(i).copied())
                        .unwrap_or(0);
                    let split = cum.saturating_sub(prev);
                    let row_r = RectF::new(PAD, y, w, 25.0);
                    draw_button_bg(&rt, row_r, st.tokens.widget_card, false);
                    text!(
                        &format!("Lap {}", idx + 1),
                        RectF::new(row_r.x + 10.0, row_r.y, 70.0, row_r.height),
                        11.5,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        fg
                    );
                    text!(
                        &format!("+{}", StopwatchState::format_duration(split)),
                        RectF::new(row_r.x + 80.0, row_r.y, w - 160.0, row_r.height),
                        11.5,
                        TextWeight::Normal,
                        TextAlign::Center,
                        accent
                    );
                    text!(
                        &StopwatchState::format_duration(cum),
                        RectF::new(row_r.right() - 82.0, row_r.y, 72.0, row_r.height),
                        11.5,
                        TextWeight::SemiBold,
                        TextAlign::Trailing,
                        fg2
                    );
                    y += 30.0;
                }
            }
        }
        Some(PopoverContent::Countdown {
            running,
            total_sec,
            remaining_sec,
        }) => {
            let finished = !running && remaining_sec == 0;
            let cd = crate::widgets::focus::CountdownState {
                running,
                total_sec,
                remaining_sec,
            };
            let rem_frac = cd.remaining_fraction();
            let (status_lbl, status_col) = if finished {
                ("Finished!", st.tokens.danger)
            } else if running {
                ("Running", accent)
            } else if remaining_sec < total_sec {
                ("Paused", st.tokens.warning)
            } else {
                ("Ready", fg2)
            };
            text!(
                "Countdown Timer",
                RectF::new(PAD, 12.0, w - 100.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let pill_w = 78.0;
            let pill_r = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
            draw_button_bg(&rt, pill_r, status_col.with_alpha(0.18), true);
            text!(
                status_lbl,
                pill_r,
                11.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                status_col
            );

            let hero = RectF::new(PAD, 42.0, w, 74.0);
            draw_button_bg(&rt, hero, st.tokens.widget_card, false);
            let ring_cx = hero.x + 37.0;
            let ring_cy = hero.y + hero.height * 0.5;
            let ring_col = if finished || (running && remaining_sec <= 10) {
                st.tokens.danger
            } else if (!running && remaining_sec < total_sec) || (running && rem_frac <= 0.2) {
                st.tokens.warning
            } else {
                accent
            };
            draw_ring_meter(
                &st.ctx.d2d_factory,
                &rt,
                ring_cx,
                ring_cy,
                24.0,
                3.8,
                if finished { 1.0 } else { rem_frac },
                fg2.with_alpha(0.20),
                ring_col,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(ring_cx - 9.0, ring_cy - 9.0, 18.0, 18.0),
                GlyphKind::Hourglass,
                if finished { st.tokens.danger } else { fg },
            );
            let readout = cd.formatted();
            text!(
                &readout,
                RectF::new(hero.x + 76.0, hero.y + 8.0, hero.width - 88.0, 38.0),
                29.0,
                TextWeight::Bold,
                TextAlign::Leading,
                if finished { st.tokens.danger } else { fg }
            );
            let eta_sub = if finished {
                format!("Time's up · {} timer", cd.total_label())
            } else if running {
                let end = Local::now() + chrono::Duration::seconds(remaining_sec as i64);
                format!(
                    "Ends at {} · {} total",
                    end.format(if st.settings.clock_24_hour {
                        "%H:%M"
                    } else {
                        "%-I:%M %p"
                    }),
                    cd.total_label()
                )
            } else {
                format!("Duration: {} · Scroll on tile ±1m", cd.total_label())
            };
            text!(
                &eta_sub,
                RectF::new(hero.x + 76.0, hero.y + 46.0, hero.width - 88.0, 18.0),
                11.5,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2
            );

            // 2x4 Preset chips.
            let presets: [(&str, u32); 8] = [
                ("1m", 60),
                ("3m", 180),
                ("5m", 300),
                ("10m", 600),
                ("15m", 900),
                ("25m", 1500),
                ("30m", 1800),
                ("1h", 3600),
            ];
            let chip_w = (w - 18.0) / 4.0;
            for (idx, (lbl, secs)) in presets.iter().enumerate() {
                let col = (idx % 4) as f32;
                let row = (idx / 4) as f32;
                let r = RectF::new(PAD + col * (chip_w + 6.0), 126.0 + row * 34.0, chip_w, 28.0);
                let active_preset = total_sec == *secs;
                let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                let bg = if active_preset {
                    accent.with_alpha(if hov { 0.34 } else { 0.24 })
                } else if hov {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                };
                draw_button_bg(&rt, r, bg, false);
                text!(
                    lbl,
                    r,
                    11.5,
                    if active_preset {
                        TextWeight::SemiBold
                    } else {
                        TextWeight::Normal
                    },
                    TextAlign::Center,
                    if active_preset { accent } else { fg }
                );
                st.buttons
                    .push(((*lbl).into(), format!("cd:set:{secs}"), r));
            }

            // Fine-tune +/- chips.
            let nudges = [
                ("-5m", "cd:add:-300"),
                ("-1m", "cd:add:-60"),
                ("+1m", "cd:add:60"),
                ("+5m", "cd:add:300"),
            ];
            for (i, (lbl, act)) in nudges.iter().enumerate() {
                let r = RectF::new(PAD + i as f32 * (chip_w + 6.0), 198.0, chip_w, 28.0);
                let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                let bg = if hov {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                };
                draw_button_bg(&rt, r, bg, false);
                text!(lbl, r, 11.5, TextWeight::SemiBold, TextAlign::Center, fg2);
                st.buttons.push(((*lbl).into(), (*act).into(), r));
            }

            // Primary Start/Pause/Restart + Reset row.
            let w0 = (w - 8.0) * 0.65;
            let w1 = w - 8.0 - w0;
            let r0 = RectF::new(PAD, 236.0, w0, 34.0);
            let r1 = RectF::new(PAD + w0 + 8.0, 236.0, w1, 34.0);
            let pri_lbl = if running {
                "Pause"
            } else if finished {
                "Restart"
            } else if remaining_sec < total_sec {
                "Resume"
            } else {
                "Start"
            };
            let hov0 = st.hover.is_some_and(|(hx, hy)| r0.contains(hx, hy));
            let base_col = if finished { st.tokens.danger } else { accent };
            let bg0 = if hov0 {
                crate::render::primitives::lighten(base_col, 0.12)
            } else {
                base_col
            };
            draw_button_bg(&rt, r0, bg0, false);
            text!(
                pri_lbl,
                r0,
                12.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                ColorRgba::new(1.0, 1.0, 1.0, 1.0)
            );
            st.buttons.push((pri_lbl.into(), "cd:toggle".into(), r0));

            let hov1 = st.hover.is_some_and(|(hx, hy)| r1.contains(hx, hy));
            draw_button_bg(
                &rt,
                r1,
                if hov1 {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                },
                false,
            );
            text!(
                "Reset",
                r1,
                12.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg
            );
            st.buttons.push(("Reset".into(), "cd:reset".into(), r1));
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
                let row_r = RectF::new(PAD - 4.0, y - 3.0, w + 8.0, 58.0);
                if st.hover.is_some_and(|(hx, hy)| row_r.contains(hx, hy)) {
                    draw_button_bg(&rt, row_r, st.tokens.widget_card_hover, false);
                }
                st.buttons
                    .push((d.letter.clone(), format!("open:{}\\", d.letter), row_r));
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
                    format!("{}:  Local Disk", d.letter.trim_end_matches(':'))
                } else {
                    format!("{}:  {}", d.letter.trim_end_matches(':'), d.label)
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
            // Same header as every other popover (grey title + status pill); the
            // list below keeps its Reminders look and behaviour.
            text!(
                "To-do",
                RectF::new(PAD, 12.0, w - 110.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            if !items.is_empty() {
                let (pill_txt, pill_col) = if open == 0 {
                    ("All done".to_string(), st.tokens.success)
                } else {
                    (format!("{open} open"), accent)
                };
                let pill_w = (st
                    .ctx
                    .measure_text(&pill_txt, &font, 11.0, TextWeight::SemiBold)
                    + 18.0)
                    .max(56.0);
                let pill_r = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
                draw_button_bg(&rt, pill_r, pill_col.with_alpha(0.16), true);
                text!(
                    &pill_txt,
                    pill_r,
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    pill_col
                );
            }
            let sub = if items.is_empty() {
                "Nothing to do".to_string()
            } else {
                format!("{done} of {} completed", items.len())
            };
            text!(
                &sub,
                RectF::new(PAD, 40.0, w, 18.0),
                11.0,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2
            );
            let done_frac = if items.is_empty() {
                0.0
            } else {
                done as f32 / items.len() as f32
            };
            draw_button_bg(
                &rt,
                RectF::new(PAD, 59.0, w, 3.0),
                fg2.with_alpha(0.16),
                true,
            );
            if done_frac > 0.005 {
                draw_button_bg(
                    &rt,
                    RectF::new(PAD, 59.0, (w * done_frac).max(4.0), 3.0),
                    if open == 0 { st.tokens.success } else { accent },
                    true,
                );
            }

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
            // "New task" row: click (or just start typing) to add.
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
                        "New task",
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
        Some(PopoverContent::KeyboardLayout {
            layouts,
            active_code,
        }) => {
            text!(
                loc.get_or("KeyboardLayout", "Keyboard Layout"),
                RectF::new(PAD, 12.0, w - 76.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let pill = RectF::new(PAD + w - 64.0, 12.0, 64.0, 22.0);
            draw_button_bg(&rt, pill, accent.with_alpha(0.18), true);
            text!(
                &active_code,
                pill,
                11.0,
                TextWeight::Bold,
                TextAlign::Center,
                accent
            );
            let mut y = 46.0;
            for l in layouts.iter().take(8) {
                let r = RectF::new(PAD, y, w, 40.0);
                let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                let bg = if l.active {
                    accent.with_alpha(if hov { 0.24 } else { 0.16 })
                } else if hov {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                };
                draw_button_bg(&rt, r, bg, false);
                let kcap = RectF::new(r.x + 8.0, r.y + 8.0, 42.0, 24.0);
                draw_button_bg(
                    &rt,
                    kcap,
                    if l.active {
                        accent.with_alpha(0.30)
                    } else {
                        fg2.with_alpha(0.14)
                    },
                    false,
                );
                text!(
                    &l.code,
                    kcap,
                    11.0,
                    TextWeight::Bold,
                    TextAlign::Center,
                    if l.active { accent } else { fg }
                );
                text!(
                    &l.name,
                    RectF::new(r.x + 60.0, r.y, r.width - 110.0, 40.0),
                    12.5,
                    if l.active {
                        TextWeight::SemiBold
                    } else {
                        TextWeight::Normal
                    },
                    TextAlign::Leading,
                    fg
                );
                if l.active {
                    text!(
                        "Active",
                        RectF::new(r.right() - 56.0, r.y, 46.0, 40.0),
                        10.5,
                        TextWeight::SemiBold,
                        TextAlign::Trailing,
                        accent
                    );
                }
                st.buttons
                    .push((l.name.clone(), format!("kbd:set:{}", l.hkl), r));
                y += 46.0;
            }
            if layouts.is_empty() {
                text!(
                    "No extra keyboard layouts installed",
                    RectF::new(PAD, 48.0, w, 24.0),
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
            }
            buttons.push(("Next layout".into(), "kbd:next".into()));
            buttons.push((
                "Language settings".into(),
                "ms-settings:regionlanguage".into(),
            ));
        }
        Some(PopoverContent::QuickSettings {
            night_light_on,
            dnd_on,
            wifi_on,
            bt_on,
            brightness_pct,
            master_volume,
            master_muted,
            mic_muted,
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
                    RectF::new(PAD, 12.0, w - 156.0, 22.0),
                    13.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg2
                );
                let mic_w = 74.0;
                let mic_right = if battery_pct.is_some() {
                    PAD + w - 66.0
                } else {
                    PAD + w
                };
                let mic_r = RectF::new(mic_right - mic_w, 12.0, mic_w, 22.0);
                let mic_hov = st.hover.is_some_and(|(hx, hy)| mic_r.contains(hx, hy));
                let mic_col = if mic_muted {
                    st.tokens.danger
                } else {
                    st.tokens.success
                };
                draw_button_bg(
                    &rt,
                    mic_r,
                    mic_col.with_alpha(if mic_hov { 0.26 } else { 0.16 }),
                    true,
                );
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(mic_r.x + 7.0, mic_r.y + 5.0, 12.0, 12.0),
                    if mic_muted {
                        GlyphKind::MicOff
                    } else {
                        GlyphKind::Mic
                    },
                    mic_col,
                );
                text!(
                    if mic_muted { "Muted" } else { "Mic On" },
                    RectF::new(mic_r.x + 21.0, mic_r.y, mic_r.width - 25.0, 22.0),
                    10.0,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    mic_col
                );
                st.buttons.push(("Mic".into(), "qs_mic".into(), mic_r));
                if let Some(bp) = battery_pct {
                    // A bare "84%" in the corner did not say what it measured.
                    let bcol = if battery_charging {
                        st.tokens.success
                    } else if bp <= 10 {
                        st.tokens.danger
                    } else if bp <= 20 {
                        st.tokens.warning
                    } else {
                        st.tokens.success
                    };
                    draw_battery_gauge(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(PAD + w - 58.0, 17.0, 21.0, 11.0),
                        Some(bp),
                        battery_charging,
                        fg2,
                        bcol,
                    );
                    text!(
                        &format!("{bp}%"),
                        RectF::new(PAD + w - 34.0, 13.0, 34.0, 20.0),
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
            // Standard popover header; the amber pill matches the tile's note plate.
            text!(
                loc.get_or("QuickNotes", "Quick Notes"),
                RectF::new(PAD, 12.0, w - 110.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            if !items.is_empty() {
                let pill_txt = if items.len() == 1 {
                    "1 note".to_string()
                } else {
                    format!("{} notes", items.len())
                };
                let pill_col = st.tokens.warning;
                let pill_w = (st
                    .ctx
                    .measure_text(&pill_txt, &font, 11.0, TextWeight::SemiBold)
                    + 18.0)
                    .max(56.0);
                let pill_r = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
                draw_button_bg(&rt, pill_r, pill_col.with_alpha(0.16), true);
                text!(
                    &pill_txt,
                    pill_r,
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    pill_col
                );
            }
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
                    RectF::new(PAD, y, w - 72.0, TODO_ROW_H),
                    12.5,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg
                );
                // When it was written; the delete button takes this spot on hover.
                if !hovered && !n.updated_at.trim().is_empty() {
                    text!(
                        n.updated_at.trim(),
                        RectF::new(PAD, y, w, TODO_ROW_H),
                        11.0,
                        TextWeight::Normal,
                        TextAlign::Trailing,
                        fg2
                    );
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
            total_secs,
            hourly_secs,
            top_apps,
        }) => {
            text!(
                loc.get_or("ScreenTimeToday", "Screen Time Today"),
                RectF::new(PAD, 12.0, w - 90.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            text!(
                &format!("{} apps", top_apps.len()),
                RectF::new(PAD + w - 90.0, 12.0, 90.0, 22.0),
                11.0,
                TextWeight::SemiBold,
                TextAlign::Trailing,
                accent
            );
            text!(
                &total_formatted,
                RectF::new(PAD, 32.0, w, 32.0),
                24.0,
                TextWeight::Bold,
                TextAlign::Leading,
                fg
            );

            // 24-hour activity strip
            let chart_r = RectF::new(PAD, 70.0, w, 46.0);
            draw_button_bg(&rt, chart_r, st.tokens.widget_card, false);
            let max_h = hourly_secs.iter().copied().max().unwrap_or(1).max(1) as f32;
            let cur_hour = Local::now().hour() as usize;
            let gap = 3.0f32;
            let bw = ((chart_r.width - 16.0 - gap * 23.0) / 24.0).max(4.0);
            let max_bh = chart_r.height - 14.0;
            for (hr, &secs) in hourly_secs.iter().enumerate() {
                let bx = chart_r.x + 8.0 + hr as f32 * (bw + gap);
                let frac = if secs == 0 {
                    0.08
                } else {
                    (secs as f32 / max_h).clamp(0.14, 1.0)
                };
                let bh = (max_bh * frac).max(3.0);
                let col = if hr == cur_hour {
                    accent
                } else if secs > 0 {
                    accent.with_alpha(0.45)
                } else {
                    fg2.with_alpha(0.18)
                };
                draw_button_bg(
                    &rt,
                    RectF::new(bx, chart_r.bottom() - 6.0 - bh, bw, bh),
                    col,
                    true,
                );
            }

            let denom = total_secs.max(1) as f32;
            let mut y = 126.0;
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
            for (app_exe, secs) in top_apps.iter().take(6) {
                let app = &crate::productivity::screentime::friendly_app_name(app_exe);
                let mins = secs / 60;
                let dur = if mins >= 60 {
                    format!("{}h {}m", mins / 60, mins % 60)
                } else {
                    format!("{mins}m")
                };
                let share = (*secs as f32 / denom * 100.0).clamp(0.0, 100.0);
                text!(
                    app,
                    RectF::new(PAD, y, w - 95.0, 20.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    &format!("{dur} · {share:.0}%"),
                    RectF::new(PAD, y, w, 20.0),
                    11.0,
                    TextWeight::Normal,
                    TextAlign::Trailing,
                    fg2
                );
                let frac = (*secs as f32 / denom).clamp(0.04, 1.0);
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
            buttons.push(("Reset today".into(), "st:reset".into()));
        }
        Some(PopoverContent::Calendar { events }) => {
            text!(
                loc.get_or("UpcomingSchedule", "Upcoming Schedule"),
                RectF::new(PAD, 12.0, w - 80.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let now_ep = Utc::now().timestamp();
            let upcoming: Vec<&CalendarEvent> = events
                .iter()
                .filter(|e| e.end_epoch >= now_ep)
                .take(6)
                .collect();
            text!(
                &format!("{} upcoming", upcoming.len()),
                RectF::new(PAD + w - 90.0, 12.0, 90.0, 22.0),
                11.0,
                TextWeight::SemiBold,
                TextAlign::Trailing,
                accent
            );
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
                let is_live = crate::productivity::calendar::is_event_live(ev, now_ep);
                let mins_until = (ev.start_epoch - now_ep) / 60;
                let bar_col = if is_live {
                    st.tokens.success
                } else if (0..=15).contains(&mins_until) {
                    st.tokens.warning
                } else {
                    accent
                };
                draw_button_bg(
                    &rt,
                    RectF::new(PAD, y, w, 38.0),
                    st.tokens.widget_card,
                    false,
                );
                draw_button_bg(
                    &rt,
                    RectF::new(PAD + 4.0, y + 7.0, 3.0, 24.0),
                    bar_col,
                    true,
                );
                text!(
                    &ev.title,
                    RectF::new(PAD + 13.0, y + 3.0, w - 96.0, 20.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                let rem = crate::productivity::calendar::format_time_until(
                    ev.start_epoch,
                    now_ep,
                    st.settings.clock_24_hour,
                );
                text!(
                    &rem,
                    RectF::new(PAD, y + 3.0, w - 10.0, 20.0),
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Trailing,
                    bar_col
                );
                let time_rng = crate::productivity::calendar::format_event_time_local(
                    ev.start_epoch,
                    ev.end_epoch,
                );
                let sub_line = if ev.source.is_empty() {
                    time_rng
                } else if time_rng.is_empty() {
                    ev.source.clone()
                } else {
                    format!("{time_rng} · {}", ev.source)
                };
                if !sub_line.is_empty() {
                    text!(
                        &sub_line,
                        RectF::new(PAD + 13.0, y + 20.0, w - 23.0, 16.0),
                        10.5,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        fg2
                    );
                }
                y += 44.0;
            }
            buttons.push((
                loc.get_or("Refresh", "Refresh").into(),
                "cal:refresh".into(),
            ));
            buttons.push((
                loc.get_or("CalendarFeeds", "Calendar feeds…").into(),
                "settings:Widgets".into(),
            ));
        }
        Some(PopoverContent::Focus {
            running,
            is_break,
            remaining_sec,
            total_sec,
            session_index,
            total_sessions,
            work_minutes,
            break_minutes,
        }) => {
            let phase_col = if is_break { st.tokens.success } else { accent };
            let phase_title = if is_break {
                "Break Phase"
            } else {
                "Focus Session"
            };
            text!(
                phase_title,
                RectF::new(PAD, 12.0, w - 100.0, 22.0),
                13.5,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg
            );
            let sess_txt = format!("Session {session_index}/{total_sessions}");
            let pill_r = RectF::new(PAD + w - 96.0, 12.0, 96.0, 22.0);
            draw_button_bg(&rt, pill_r, phase_col.with_alpha(0.18), true);
            text!(
                &sess_txt,
                pill_r,
                10.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                phase_col
            );

            let prog = if total_sec == 0 {
                0.0
            } else {
                (1.0 - (remaining_sec as f32 / total_sec as f32)).clamp(0.0, 1.0)
            };
            let cx = PAD + 48.0;
            let cy = 94.0;
            draw_ring_meter(
                &st.ctx.d2d_factory,
                &rt,
                cx,
                cy,
                38.0,
                6.0,
                prog,
                fg2.with_alpha(0.20),
                phase_col,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(cx - 14.0, cy - 14.0, 28.0, 28.0),
                GlyphKind::Focus,
                phase_col,
            );

            let mmss = format!("{:02}:{:02}", remaining_sec / 60, remaining_sec % 60);
            text!(
                &mmss,
                RectF::new(PAD + 102.0, 52.0, w - 102.0, 44.0),
                32.0,
                TextWeight::Bold,
                TextAlign::Leading,
                fg
            );
            text!(
                &format!(
                    "{} · {}m work / {}m break",
                    if running { "Running" } else { "Paused" },
                    work_minutes,
                    break_minutes
                ),
                RectF::new(PAD + 102.0, 98.0, w - 102.0, 18.0),
                11.0,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2
            );

            // Control row: Start/Pause, Skip, Reset
            let cy_row = 154.0;
            let bw = (w - 16.0) / 3.0;
            for (idx, (lbl, act, prim)) in [
                (
                    if running { "Pause" } else { "Start" },
                    "focus:toggle",
                    true,
                ),
                ("Skip", "focus:skip", false),
                ("Reset", "focus:reset", false),
            ]
            .into_iter()
            .enumerate()
            {
                let r = RectF::new(PAD + idx as f32 * (bw + 8.0), cy_row, bw, 32.0);
                let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                let bg = if prim {
                    if hov {
                        lighten(phase_col, 0.14)
                    } else {
                        phase_col
                    }
                } else if hov {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                };
                draw_button_bg(&rt, r, bg, true);
                text!(
                    lbl,
                    r,
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    if prim {
                        ColorRgba::new(1.0, 1.0, 1.0, 1.0)
                    } else {
                        fg
                    }
                );
                st.buttons.push((lbl.into(), act.into(), r));
            }

            // Presets row
            let py = 204.0;
            let pw = (w - 18.0) / 4.0;
            for (idx, (lbl, wm, bm)) in [
                ("15/3", 15, 3),
                ("25/5", 25, 5),
                ("45/10", 45, 10),
                ("50/10", 50, 10),
            ]
            .into_iter()
            .enumerate()
            {
                let r = RectF::new(PAD + idx as f32 * (pw + 6.0), py, pw, 28.0);
                let cur = work_minutes == wm && break_minutes == bm;
                let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                let bg = if cur {
                    phase_col.with_alpha(0.22)
                } else if hov {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                };
                draw_button_bg(&rt, r, bg, true);
                text!(
                    lbl,
                    r,
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    if cur { phase_col } else { fg2 }
                );
                st.buttons
                    .push((lbl.into(), format!("focus:preset:{wm}:{bm}"), r));
            }
            buttons.push(("Focus settings…".into(), "settings:Widgets".into()));
        }
        Some(PopoverContent::RecentFiles { files }) => {
            text!(
                "Recent Files",
                RectF::new(PAD, 12.0, w - 100.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            if !files.is_empty() {
                let pill_txt = if files.len() == 1 {
                    "1 file".to_string()
                } else {
                    format!("{} files", files.len())
                };
                let pill_w = (st
                    .ctx
                    .measure_text(&pill_txt, &font, 11.0, TextWeight::SemiBold)
                    + 18.0)
                    .max(56.0);
                let pill = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
                draw_button_bg(&rt, pill, accent.with_alpha(0.16), true);
                text!(
                    &pill_txt,
                    pill,
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    accent
                );
            }
            let mut y = 44.0;
            if files.is_empty() {
                text!(
                    "No recent file shortcuts found.",
                    RectF::new(PAD, y, w, 28.0),
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
            }
            for (idx, f) in files.iter().take(8).enumerate() {
                let r = RectF::new(PAD, y, w, 36.0);
                let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                draw_button_bg(
                    &rt,
                    r,
                    if hov {
                        st.tokens.widget_card_hover
                    } else {
                        st.tokens.widget_card
                    },
                    false,
                );
                let ext_r = RectF::new(r.x + 7.0, r.y + 7.0, 38.0, 22.0);
                draw_button_bg(&rt, ext_r, accent.with_alpha(0.18), false);
                text!(
                    &f.ext,
                    ext_r,
                    9.5,
                    TextWeight::Bold,
                    TextAlign::Center,
                    accent
                );
                text!(
                    &f.name,
                    RectF::new(r.x + 52.0, r.y, r.width - 116.0, 36.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    &f.modified_label,
                    RectF::new(r.right() - 62.0, r.y, 54.0, 36.0),
                    10.5,
                    TextWeight::Normal,
                    TextAlign::Trailing,
                    fg2
                );
                st.buttons
                    .push((f.name.clone(), format!("rf:open:{idx}"), r));
                y += 42.0;
            }
            buttons.push((loc.get_or("Refresh", "Refresh").into(), "rf:refresh".into()));
            buttons.push(("Open folder".into(), "rf:folder".into()));
        }
        Some(PopoverContent::Clipboard {
            preview,
            char_count,
        }) => {
            text!(
                "Clipboard Preview",
                RectF::new(PAD, 12.0, w - 90.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let pill = RectF::new(PAD + w - 78.0, 12.0, 78.0, 22.0);
            draw_button_bg(&rt, pill, accent.with_alpha(0.16), true);
            text!(
                &format!("{char_count} chars"),
                pill,
                10.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                accent
            );
            let card_r = RectF::new(PAD, 44.0, w, 108.0);
            draw_button_bg(&rt, card_r, st.tokens.widget_card, false);
            // Up to five wrapped lines: the old single centred line cut most
            // copies after a few words, and "\n" in the empty hint never broke.
            let body = if preview.is_empty() {
                "Clipboard text is empty.\nCopy any text to inspect it, or open Win+V history."
            } else {
                preview.as_str()
            };
            let inner_w = card_r.width - 24.0;
            let lines = wrap_text_lines(&mut st.ctx, body, &font, 12.0, inner_w, 5);
            let line_h = 17.0;
            let block_h = line_h * lines.len() as f32;
            let mut ly = card_r.y + ((card_r.height - block_h) * 0.5).max(8.0);
            for l in &lines {
                text!(
                    l,
                    RectF::new(card_r.x + 12.0, ly, inner_w, line_h),
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    if preview.is_empty() { fg2 } else { fg }
                );
                ly += line_h;
            }
            buttons.push(("Win+V History".into(), "clip:history".into()));
            buttons.push(("Clear".into(), "clip:clear".into()));
            buttons.push((
                loc.get_or("Refresh", "Refresh").into(),
                "clip:refresh".into(),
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
            buttons.push((loc.get_or("Refresh", "Refresh").into(), "bt:refresh".into()));
            buttons.push((
                loc.get_or("BtSettings", "Bluetooth & devices").into(),
                "ms-settings:bluetooth".into(),
            ));
        }
        Some(PopoverContent::AiLimits {
            quotas,
            focused,
            ring_mode,
            refreshing,
            last_updated,
            show_all,
        }) => {
            let load_col = |q: &AiQuotaInfo, pct: f32| -> ColorRgba {
                if !q.configured {
                    fg2.with_alpha(0.36)
                } else if pct >= 85.0 {
                    st.tokens.danger
                } else if pct >= 65.0 {
                    st.tokens.warning
                } else {
                    q.provider.brand_color()
                }
            };
            let active_cnt = quotas.iter().filter(|q| q.configured).count();
            text!(
                loc.get_or("AiUsageQuotas", "AI Usage & Quotas"),
                RectF::new(PAD, 12.0, w - 148.0, 22.0),
                13.5,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg
            );
            let status_txt = if refreshing {
                "Refreshing…".to_string()
            } else {
                format!("{active_cnt}/{} · {last_updated}", quotas.len())
            };
            let status_col = if refreshing { accent } else { fg2 };
            let status_pill = RectF::new(PAD + w - 144.0, 12.0, 144.0, 22.0);
            draw_button_bg(
                &rt,
                status_pill,
                if refreshing {
                    accent.with_alpha(0.16)
                } else {
                    st.tokens.widget_card
                },
                true,
            );
            text!(
                &status_txt,
                RectF::new(
                    status_pill.x + 8.0,
                    status_pill.y,
                    status_pill.width - 16.0,
                    22.0
                ),
                10.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                status_col
            );

            // Segmented ring mode bar + Active / All 12 filter chip
            let mode_y = 40.0;
            let modes = [
                ("Highest", AiUsageRing::Highest, "ai:ring:Highest"),
                ("5h", AiUsageRing::Session, "ai:ring:Session"),
                ("7d", AiUsageRing::Weekly, "ai:ring:Weekly"),
            ];
            let mut mx = PAD;
            for (lbl, m, act) in modes {
                let cw = if lbl == "Highest" { 66.0 } else { 42.0 };
                let r = RectF::new(mx, mode_y, cw, 24.0);
                let active_chip = ring_mode == m;
                let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                let bg = if active_chip {
                    accent.with_alpha(0.24)
                } else if hov {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                };
                draw_button_bg(&rt, r, bg, true);
                text!(
                    lbl,
                    r,
                    11.0,
                    if active_chip {
                        TextWeight::SemiBold
                    } else {
                        TextWeight::Normal
                    },
                    TextAlign::Center,
                    if active_chip { accent } else { fg }
                );
                st.buttons.push((lbl.into(), act.into(), r));
                mx += cw + 6.0;
            }
            let filter_lbl = if show_all {
                "Showing All 12".to_string()
            } else {
                format!("Active ({active_cnt}) · All")
            };
            let fr = RectF::new(PAD + w - 122.0, mode_y, 122.0, 24.0);
            let fhov = st.hover.is_some_and(|(hx, hy)| fr.contains(hx, hy));
            draw_button_bg(
                &rt,
                fr,
                if show_all {
                    accent.with_alpha(0.20)
                } else if fhov {
                    st.tokens.widget_card_hover
                } else {
                    st.tokens.widget_card
                },
                true,
            );
            text!(
                &filter_lbl,
                fr,
                10.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                if show_all { accent } else { fg2 }
            );
            st.buttons.push((filter_lbl, "ai:toggle_all".into(), fr));

            let mut y = 74.0;

            // Focused provider hero card
            if let Some(fq) = focused.and_then(|fp| quotas.iter().find(|q| q.provider == fp)) {
                let hero = RectF::new(PAD, y, w, 104.0);
                let brand = fq.provider.brand_color();
                let f_pct = fq.ring_percent(ring_mode).clamp(0.0, 100.0);
                let r_col = load_col(fq, f_pct);
                draw_button_bg(&rt, hero, brand.with_alpha(0.10), false);
                let ring_cx = hero.x + 32.0;
                let ring_cy = hero.y + 42.0;
                draw_ring_meter(
                    &st.ctx.d2d_factory,
                    &rt,
                    ring_cx,
                    ring_cy,
                    20.0,
                    3.8,
                    if fq.known() { f_pct / 100.0 } else { 0.0 },
                    fg2.with_alpha(0.22),
                    r_col,
                );
                if let Some(b) =
                    crate::render::svg_icon::BrandIcon::for_ai_badge(fq.provider.badge_code())
                {
                    crate::render::svg_icon::draw_brand_icon(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(ring_cx - 10.0, ring_cy - 10.0, 20.0, 20.0),
                        b,
                        if fq.configured { brand } else { fg2 },
                    );
                } else {
                    text!(
                        fq.provider.badge_code(),
                        RectF::new(ring_cx - 18.0, ring_cy - 8.0, 36.0, 16.0),
                        11.0,
                        TextWeight::Bold,
                        TextAlign::Center,
                        if fq.configured { brand } else { fg2 }
                    );
                }
                let status_str = if fq.known() {
                    format!("{f_pct:.0}%")
                } else {
                    "—".into()
                };
                let left_x = hero.x + 64.0;
                let info_w = hero.width - 78.0;
                text!(
                    &format!("{} · {}", fq.provider.short_name(), fq.reset_countdown),
                    RectF::new(left_x, hero.y + 10.0, info_w - 46.0, 20.0),
                    12.5,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    &status_str,
                    RectF::new(left_x + info_w - 46.0, hero.y + 10.0, 46.0, 20.0),
                    13.0,
                    TextWeight::Bold,
                    TextAlign::Trailing,
                    r_col
                );

                let (lbl_a, lbl_b) = fq.bar_labels();
                // Pool names ("Gemini") need more room than "5h".
                let lbl_w = if lbl_a.len() > 2 { 44.0 } else { 22.0 };
                let mut bars = vec![(lbl_a, fq.session_used_pct.clamp(0.0, 100.0), r_col)];
                if !lbl_b.is_empty() {
                    bars.push((lbl_b, fq.weekly_used_pct.clamp(0.0, 100.0), accent));
                }
                if !fq.known() {
                    // No exact figure: explain instead of drawing empty bars.
                    bars.clear();
                    for (i, line) in fq.detail_lines.iter().take(3).enumerate() {
                        text!(
                            line,
                            RectF::new(left_x, hero.y + 36.0 + i as f32 * 19.0, info_w, 17.0),
                            10.5,
                            TextWeight::Normal,
                            TextAlign::Leading,
                            if i == 0 { fg } else { fg2 }
                        );
                    }
                }
                for (idx, (lbl, bpct, bcol)) in bars.into_iter().enumerate() {
                    let by = hero.y + 34.0 + idx as f32 * 22.0;
                    text!(
                        lbl,
                        RectF::new(left_x, by, lbl_w, 16.0),
                        10.5,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        fg2
                    );
                    let bar_x = left_x + lbl_w + 4.0;
                    let bar_w = (info_w - 44.0 - lbl_w).max(40.0);
                    draw_button_bg(
                        &rt,
                        RectF::new(bar_x, by + 5.0, bar_w, 6.0),
                        fg2.with_alpha(0.16),
                        true,
                    );
                    if fq.known() && bpct > 0.2 {
                        draw_button_bg(
                            &rt,
                            RectF::new(bar_x, by + 5.0, (bar_w * (bpct / 100.0)).max(6.0), 6.0),
                            bcol,
                            true,
                        );
                    }
                    text!(
                        &if fq.known() {
                            format!("{bpct:.0}%")
                        } else {
                            "—".into()
                        },
                        RectF::new(bar_x + bar_w + 4.0, by, 36.0, 16.0),
                        10.5,
                        TextWeight::SemiBold,
                        TextAlign::Trailing,
                        if fq.configured { fg } else { fg2 }
                    );
                }

                if let Some(detail) = fq.detail_lines.first().filter(|_| fq.known()) {
                    text!(
                        detail,
                        RectF::new(left_x, hero.y + 79.0, info_w, 16.0),
                        10.0,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        fg2
                    );
                }
                y += 114.0;
            }

            if show_all {
                let cols = 2usize;
                let gap = 8.0f32;
                let cw = (w - gap) * 0.5;
                let ch = 44.0f32;
                for (idx, q) in quotas.iter().take(12).enumerate() {
                    let col_i = (idx % cols) as f32;
                    let row_i = (idx / cols) as f32;
                    let r = RectF::new(PAD + col_i * (cw + gap), y + row_i * 52.0, cw, ch);
                    let is_foc = focused == Some(q.provider);
                    let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                    let brand = q.provider.brand_color();
                    let pct = q.ring_percent(ring_mode).clamp(0.0, 100.0);
                    let pcol = load_col(q, pct);
                    let bg = if is_foc {
                        brand.with_alpha(0.18)
                    } else if hov {
                        st.tokens.widget_card_hover
                    } else {
                        st.tokens.widget_card
                    };
                    draw_button_bg(&rt, r, bg, false);
                    // Provider logo where one is freely licensed, else the brand dot.
                    let mark_col = if q.configured {
                        brand
                    } else {
                        fg2.with_alpha(0.45)
                    };
                    if let Some(b) =
                        crate::render::svg_icon::BrandIcon::for_ai_badge(q.provider.badge_code())
                    {
                        crate::render::svg_icon::draw_brand_icon(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(r.x + 6.0, r.y + 7.5, 11.0, 11.0),
                            b,
                            mark_col,
                        );
                    } else {
                        draw_button_bg(
                            &rt,
                            RectF::new(r.x + 8.0, r.y + 11.0, 7.0, 7.0),
                            mark_col,
                            true,
                        );
                    }
                    text!(
                        q.provider.short_name(),
                        RectF::new(r.x + 20.0, r.y + 5.0, cw - 62.0, 17.0),
                        11.5,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        if q.configured { fg } else { fg2 }
                    );
                    text!(
                        &if q.known() {
                            format!("{pct:.0}%")
                        } else {
                            "—".into()
                        },
                        RectF::new(r.right() - 42.0, r.y + 5.0, 34.0, 17.0),
                        11.0,
                        TextWeight::Bold,
                        TextAlign::Trailing,
                        if q.configured { pcol } else { fg2 }
                    );
                    text!(
                        &q.reset_countdown,
                        RectF::new(r.x + 20.0, r.y + 21.0, cw - 28.0, 14.0),
                        9.5,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        fg2
                    );
                    draw_button_bg(
                        &rt,
                        RectF::new(r.x + 8.0, r.bottom() - 7.0, cw - 16.0, 3.5),
                        fg2.with_alpha(0.15),
                        true,
                    );
                    if q.known() && pct > 0.2 {
                        draw_button_bg(
                            &rt,
                            RectF::new(
                                r.x + 8.0,
                                r.bottom() - 7.0,
                                ((cw - 16.0) * (pct / 100.0)).max(4.0),
                                3.5,
                            ),
                            pcol,
                            true,
                        );
                    }
                    st.buttons.push((
                        q.provider.short_name().into(),
                        format!("ai:focus:{}", q.provider.widget_id()),
                        r,
                    ));
                }
            } else {
                let mut list: Vec<&AiQuotaInfo> = quotas.iter().filter(|q| q.configured).collect();
                list.sort_by(|a, b| {
                    b.ring_percent(ring_mode)
                        .partial_cmp(&a.ring_percent(ring_mode))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                let max_rows = if list.is_empty() {
                    list = quotas.iter().take(4).collect();
                    4
                } else {
                    6
                };
                for q in list.into_iter().take(max_rows) {
                    let r = RectF::new(PAD, y, w, 48.0);
                    let is_foc = focused == Some(q.provider);
                    let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                    let brand = q.provider.brand_color();
                    let pct = q.ring_percent(ring_mode).clamp(0.0, 100.0);
                    let pcol = load_col(q, pct);
                    let bg = if is_foc {
                        brand.with_alpha(0.18)
                    } else if hov {
                        st.tokens.widget_card_hover
                    } else {
                        st.tokens.widget_card
                    };
                    draw_button_bg(&rt, r, bg, false);
                    let mark_col = if q.configured {
                        brand
                    } else {
                        fg2.with_alpha(0.35)
                    };
                    if let Some(b) =
                        crate::render::svg_icon::BrandIcon::for_ai_badge(q.provider.badge_code())
                    {
                        crate::render::svg_icon::draw_brand_icon(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(r.x + 8.0, r.y + 9.0, 12.0, 12.0),
                            b,
                            mark_col,
                        );
                    } else {
                        draw_button_bg(
                            &rt,
                            RectF::new(r.x + 10.0, r.y + 12.0, 8.0, 8.0),
                            mark_col,
                            true,
                        );
                    }
                    let sub_info = if q.configured && !q.exact {
                        q.reset_countdown.clone()
                    } else if q.configured {
                        let (la, lb) = q.bar_labels();
                        if lb.is_empty() {
                            format!("{} · {la} {:.0}%", q.reset_countdown, q.session_used_pct)
                        } else {
                            format!(
                                "{} · {la} {:.0}% / {lb} {:.0}%",
                                q.reset_countdown, q.session_used_pct, q.weekly_used_pct
                            )
                        }
                    } else {
                        "Not configured locally".into()
                    };
                    text!(
                        &format!("{} — {}", q.provider.short_name(), sub_info),
                        RectF::new(r.x + 24.0, r.y + 6.0, w - 76.0, 19.0),
                        11.5,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        if q.configured { fg } else { fg2 }
                    );
                    text!(
                        &if q.known() {
                            format!("{pct:.0}%")
                        } else {
                            "—".into()
                        },
                        RectF::new(r.right() - 52.0, r.y + 6.0, 42.0, 19.0),
                        12.0,
                        TextWeight::Bold,
                        TextAlign::Trailing,
                        pcol
                    );
                    draw_button_bg(
                        &rt,
                        RectF::new(r.x + 10.0, r.y + 29.0, w - 20.0, 5.0),
                        fg2.with_alpha(0.16),
                        true,
                    );
                    if q.known() && pct > 0.2 {
                        draw_button_bg(
                            &rt,
                            RectF::new(
                                r.x + 10.0,
                                r.y + 29.0,
                                ((w - 20.0) * (pct / 100.0)).max(6.0),
                                5.0,
                            ),
                            pcol,
                            true,
                        );
                    }
                    if let Some(detail) = q.detail_lines.first() {
                        text!(
                            detail,
                            RectF::new(r.x + 10.0, r.y + 35.0, w - 20.0, 12.0),
                            9.0,
                            TextWeight::Normal,
                            TextAlign::Leading,
                            fg2
                        );
                    }
                    st.buttons.push((
                        q.provider.short_name().into(),
                        format!("ai:focus:{}", q.provider.widget_id()),
                        r,
                    ));
                    y += 56.0;
                }
            }

            buttons.push((
                if refreshing {
                    "Refreshing…".into()
                } else {
                    loc.get_or("Refresh", "Refresh").into()
                },
                "ai:refresh".into(),
            ));
            buttons.push((
                loc.get_or("AiWidgetSettings", "AI settings…").into(),
                "settings:Widgets".into(),
            ));
        }
        Some(PopoverContent::PowerToys {
            installed,
            awake_on,
        }) => {
            text!(
                loc.get_or("PowerToysHub", "PowerToys Hub"),
                RectF::new(PAD, 12.0, w - 120.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            {
                let pill_txt = if installed {
                    loc.get_or("PowerToysDetected", "Connected")
                } else {
                    loc.get_or("PowerToysMissing", "Not installed")
                };
                let pill_col = if installed {
                    st.tokens.success
                } else {
                    st.tokens.danger
                };
                let pill_w = (st
                    .ctx
                    .measure_text(pill_txt, &font, 11.0, TextWeight::SemiBold)
                    + 18.0)
                    .max(56.0);
                let pill = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
                draw_button_bg(&rt, pill, pill_col.with_alpha(0.16), true);
                text!(
                    pill_txt,
                    pill,
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    pill_col
                );
            }
            let cols = 2usize;
            let gap = 8.0f32;
            let tw = (w - gap) / 2.0;
            let th = 50.0f32;
            let tiles: [(&str, &str, GlyphKind, &str, bool); 8] = [
                (
                    "FancyZones",
                    "pt:fancyzones",
                    GlyphKind::TaskView,
                    "Win+Shift+`",
                    false,
                ),
                (
                    loc.get_or("ColorPicker", "Color Picker"),
                    "pt:colorpicker",
                    GlyphKind::Eyedropper,
                    "Win+Shift+C",
                    false,
                ),
                (
                    loc.get_or("PowerToysOcr", "Text Extractor"),
                    "pt:ocr",
                    GlyphKind::Note,
                    "Win+Shift+T",
                    false,
                ),
                (
                    loc.get_or("PowerToysRuler", "Screen Ruler"),
                    "pt:ruler",
                    GlyphKind::ShowDesktop,
                    "Win+Shift+M",
                    false,
                ),
                (
                    "Workspaces",
                    "pt:workspaces",
                    GlyphKind::Focus,
                    "Launch / Edit",
                    false,
                ),
                (
                    "Always on Top",
                    "pt:alwaysontop",
                    GlyphKind::Pin,
                    "Win+Ctrl+T",
                    false,
                ),
                (
                    loc.get_or("PowerToysAwake", "Always Awake"),
                    "pt:awake",
                    GlyphKind::Bolt,
                    if awake_on {
                        loc.get_or("PowerToysAwakeOn", "Active · Keep PC awake")
                    } else {
                        loc.get_or("PowerToysAwakeOff", "Keep PC & screen awake")
                    },
                    awake_on,
                ),
                (
                    loc.get_or("PowerToysApp", "PowerToys"),
                    "pt:settings",
                    GlyphKind::Settings,
                    "Dashboard",
                    false,
                ),
            ];
            for (idx, (label, act, gk, sub, active_tile)) in tiles.iter().enumerate() {
                let col = (idx % cols) as f32;
                let row = (idx / cols) as f32;
                let r = RectF::new(PAD + col * (tw + gap), 42.0 + row * (th + 8.0), tw, th);
                let hovered = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                let bg = if *active_tile {
                    st.tokens
                        .success
                        .with_alpha(if hovered { 0.30 } else { 0.22 })
                } else if hovered {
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
                    if *active_tile {
                        st.tokens.success
                    } else if installed {
                        accent
                    } else {
                        fg2
                    },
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
                    if *active_tile { st.tokens.success } else { fg2 }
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
        Some(PopoverContent::Crypto {
            tickers,
            last_updated,
        }) => {
            text!(
                "Crypto Markets",
                RectF::new(PAD, 12.0, w - 100.0, 22.0),
                13.5,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg
            );
            text!(
                &if last_updated.is_empty() {
                    "Binance 24h".into()
                } else {
                    last_updated
                },
                RectF::new(PAD + w - 100.0, 12.0, 100.0, 22.0),
                11.0,
                TextWeight::SemiBold,
                TextAlign::Trailing,
                fg2
            );
            let mut y = 44.0;
            if tickers.is_empty() {
                text!(
                    "Fetching live Binance tickers…",
                    RectF::new(PAD, y, w, 28.0),
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
            }
            for t in tickers.iter().take(6) {
                let r = RectF::new(PAD, y, w, 46.0);
                draw_button_bg(&rt, r, st.tokens.widget_card, false);
                let sym = t.symbol.trim_end_matches("USDT");
                let up = t.change_24h_pct >= 0.0;
                let col = if up {
                    st.tokens.success
                } else {
                    st.tokens.danger
                };
                let sym_r = RectF::new(r.x + 8.0, r.y + 10.0, 48.0, 26.0);
                draw_button_bg(&rt, sym_r, col.with_alpha(0.16), false);
                if let Some(b) = crate::render::svg_icon::BrandIcon::for_crypto(&t.symbol) {
                    // Coin logo + ticker.
                    crate::render::svg_icon::draw_brand_icon(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(sym_r.x + 5.0, sym_r.y + 6.0, 14.0, 14.0),
                        b,
                        col,
                    );
                    text!(
                        sym,
                        RectF::new(sym_r.x + 20.0, sym_r.y, sym_r.width - 22.0, sym_r.height),
                        10.0,
                        TextWeight::Bold,
                        TextAlign::Center,
                        col
                    );
                } else {
                    text!(sym, sym_r, 11.0, TextWeight::Bold, TextAlign::Center, col);
                }
                text!(
                    &crate::hardware::market::format_crypto_price(t.price),
                    RectF::new(r.x + 66.0, r.y + 6.0, w - 146.0, 20.0),
                    13.0,
                    TextWeight::Bold,
                    TextAlign::Leading,
                    fg
                );
                let rng = format!(
                    "24h L {} · H {}",
                    crate::hardware::market::format_crypto_price(t.low_24h),
                    crate::hardware::market::format_crypto_price(t.high_24h)
                );
                text!(
                    &rng,
                    RectF::new(r.x + 66.0, r.y + 25.0, w - 146.0, 15.0),
                    10.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
                let pct_r = RectF::new(r.right() - 72.0, r.y + 11.0, 62.0, 24.0);
                draw_button_bg(&rt, pct_r, col.with_alpha(0.18), true);
                text!(
                    &format!("{:+.2}%", t.change_24h_pct),
                    pct_r,
                    11.0,
                    TextWeight::Bold,
                    TextAlign::Center,
                    col
                );
                y += 52.0;
            }
            buttons.push((
                loc.get_or("Refresh", "Refresh").into(),
                "mkt:refresh".into(),
            ));
            buttons.push(("Crypto settings…".into(), "settings:Widgets".into()));
        }
        Some(PopoverContent::Currency {
            from,
            to,
            amount,
            rate,
            date,
        }) => {
            text!(
                "Currency Converter",
                RectF::new(PAD, 12.0, w - 90.0, 22.0),
                13.5,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg
            );
            text!(
                &if date.is_empty() {
                    "Frankfurter".into()
                } else {
                    date
                },
                RectF::new(PAD + w - 90.0, 12.0, 90.0, 22.0),
                11.0,
                TextWeight::SemiBold,
                TextAlign::Trailing,
                fg2
            );
            let hero = RectF::new(PAD, 44.0, w, 86.0);
            draw_button_bg(&rt, hero, st.tokens.widget_card, false);
            text!(
                &format!(
                    "{} {from} =",
                    crate::hardware::market::group_thousands(amount, 0)
                ),
                RectF::new(hero.x + 14.0, hero.y + 10.0, hero.width - 28.0, 18.0),
                12.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let val_s = rate
                .map(|r| {
                    format!(
                        "{} {to}",
                        crate::hardware::market::group_thousands(amount * r, 2)
                    )
                })
                .unwrap_or_else(|| "Fetching…".into());
            text!(
                &val_s,
                RectF::new(hero.x + 14.0, hero.y + 28.0, hero.width - 28.0, 32.0),
                24.0,
                TextWeight::Bold,
                TextAlign::Leading,
                accent
            );
            let sub_rate = rate
                .map(|r| {
                    let inv = if r > 0.000_01 { 1.0 / r } else { 0.0 };
                    format!("1 {from} = {r:.4} {to}  ·  1 {to} = {inv:.4} {from}")
                })
                .unwrap_or_else(|| "ECB daily reference rate".into());
            text!(
                &sub_rate,
                RectF::new(hero.x + 14.0, hero.y + 62.0, hero.width - 28.0, 16.0),
                10.5,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2
            );

            // Amount chips + Swap button
            let cy = 144.0;
            let cw = 50.0f32;
            for (idx, amt) in [1.0, 10.0, 100.0, 1000.0].into_iter().enumerate() {
                let r = RectF::new(PAD + idx as f32 * (cw + 6.0), cy, cw, 28.0);
                let active_amt = (amount - amt).abs() < 0.01;
                let hov = st.hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
                draw_button_bg(
                    &rt,
                    r,
                    if active_amt {
                        accent.with_alpha(0.22)
                    } else if hov {
                        st.tokens.widget_card_hover
                    } else {
                        st.tokens.widget_card
                    },
                    true,
                );
                let lbl = format!("{amt:.0}");
                text!(
                    &lbl,
                    r,
                    11.5,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    if active_amt { accent } else { fg }
                );
                st.buttons.push((lbl, format!("fx:amount:{amt}"), r));
            }
            let sw_r = RectF::new(PAD + w - 92.0, cy, 92.0, 28.0);
            let sw_hov = st.hover.is_some_and(|(hx, hy)| sw_r.contains(hx, hy));
            draw_button_bg(
                &rt,
                sw_r,
                if sw_hov {
                    lighten(accent, 0.14)
                } else {
                    accent
                },
                true,
            );
            text!(
                "Swap ⇄",
                sw_r,
                11.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                ColorRgba::new(1.0, 1.0, 1.0, 1.0)
            );
            st.buttons.push(("Swap".into(), "fx:swap".into(), sw_r));

            buttons.push((
                loc.get_or("Refresh", "Refresh").into(),
                "mkt:refresh".into(),
            ));
            buttons.push(("Currency settings…".into(), "settings:Widgets".into()));
        }
        Some(PopoverContent::GitHubActivity {
            username,
            summary,
            push_count,
            events,
        }) => {
            text!(
                "GitHub Activity",
                RectF::new(PAD, 12.0, w - 150.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            {
                let _ = push_count;
                let pill_txt = if username.is_empty() {
                    "Not set".to_string()
                } else {
                    format!("@{username}")
                };
                let pill_col = if username.is_empty() { fg2 } else { accent };
                let pill_w = (st
                    .ctx
                    .measure_text(&pill_txt, &font, 11.0, TextWeight::SemiBold)
                    + 18.0)
                    .clamp(56.0, 150.0);
                let pill = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
                draw_button_bg(&rt, pill, pill_col.with_alpha(0.16), true);
                text!(
                    &pill_txt,
                    pill,
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    pill_col
                );
            }
            let sub = if summary.is_empty() {
                if username.is_empty() {
                    "Configure GitHub username in Widgets settings."
                } else {
                    "Fetching recent public events…"
                }
            } else {
                summary.as_str()
            };
            text!(
                sub,
                RectF::new(PAD, 36.0, w, 18.0),
                11.0,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2
            );
            let mut y = 60.0;
            for ev in events.iter().take(6) {
                let r = RectF::new(PAD, y, w, 32.0);
                draw_button_bg(&rt, r, st.tokens.widget_card, false);
                let badge_col = if ev.kind == "PUSH" {
                    st.tokens.success
                } else if ev.kind == "PR" {
                    accent
                } else {
                    fg2
                };
                let br = RectF::new(r.x + 6.0, r.y + 6.0, 44.0, 20.0);
                draw_button_bg(&rt, br, badge_col.with_alpha(0.18), false);
                text!(
                    &ev.kind,
                    br,
                    9.5,
                    TextWeight::Bold,
                    TextAlign::Center,
                    badge_col
                );
                text!(
                    &ev.repo,
                    RectF::new(r.x + 58.0, r.y, r.width - 136.0, 32.0),
                    12.0,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    &ev.created_at,
                    RectF::new(r.right() - 78.0, r.y, 70.0, 32.0),
                    10.0,
                    TextWeight::Normal,
                    TextAlign::Trailing,
                    fg2
                );
                y += 38.0;
            }
            buttons.push((
                loc.get_or("Refresh", "Refresh").into(),
                "mkt:refresh".into(),
            ));
            if !username.is_empty() {
                buttons.push(("Open Profile".into(), "gh:profile".into()));
            }
            buttons.push(("Settings…".into(), "settings:Widgets".into()));
        }
        Some(PopoverContent::ColorPicker { history }) => {
            text!(
                "Color Picker",
                RectF::new(PAD, 12.0, w - 100.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            if !history.is_empty() {
                let pill_txt = format!("{} saved", history.len());
                let pill_w = (st
                    .ctx
                    .measure_text(&pill_txt, &font, 11.0, TextWeight::SemiBold)
                    + 18.0)
                    .max(56.0);
                let pill = RectF::new(PAD + w - pill_w, 12.0, pill_w, 22.0);
                draw_button_bg(&rt, pill, accent.with_alpha(0.16), true);
                text!(
                    &pill_txt,
                    pill,
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    accent
                );
            }
            let mut y = 44.0;
            if history.is_empty() {
                text!(
                    "No sampled colors yet. Click 'Sample (2s)' or ColorPicker.",
                    RectF::new(PAD, y, w, 28.0),
                    11.5,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
            }
            for (hex, cr, cg, cb) in history.iter().take(6) {
                let row = RectF::new(PAD, y, w, 38.0);
                let hov = st.hover.is_some_and(|(hx, hy)| row.contains(hx, hy));
                draw_button_bg(
                    &rt,
                    row,
                    if hov {
                        st.tokens.widget_card_hover
                    } else {
                        st.tokens.widget_card
                    },
                    false,
                );
                let sw_col = ColorRgba::new(
                    *cr as f32 / 255.0,
                    *cg as f32 / 255.0,
                    *cb as f32 / 255.0,
                    1.0,
                );
                draw_button_bg(
                    &rt,
                    RectF::new(row.x + 8.0, row.y + 7.0, 24.0, 24.0),
                    sw_col,
                    true,
                );
                text!(
                    hex,
                    RectF::new(row.x + 42.0, row.y, 92.0, 38.0),
                    12.5,
                    TextWeight::Bold,
                    TextAlign::Leading,
                    fg
                );
                text!(
                    &format!("rgb({cr}, {cg}, {cb}) · Copy"),
                    RectF::new(row.x + 130.0, row.y, row.width - 140.0, 38.0),
                    11.0,
                    TextWeight::Normal,
                    TextAlign::Trailing,
                    fg2
                );
                st.buttons
                    .push((hex.clone(), format!("cp:copy:{hex}"), row));
                y += 44.0;
            }
            buttons.push(("Pick from screen".into(), "cp:sample_2s".into()));
            buttons.push(("PowerToys Picker".into(), "pt:colorpicker".into()));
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
                RectF::new(PAD, 12.0, w - 84.0, 22.0),
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2
            );
            let badge_txt = if output.last_error.is_some() {
                "ERROR".to_string()
            } else if let Some(ref st_str) = output.state {
                st_str.to_ascii_uppercase()
            } else {
                format!("{interval_secs}s")
            };
            let badge_col = if output.last_error.is_some() || output.state.as_deref() == Some("err")
            {
                st.tokens.danger
            } else if output.state.as_deref() == Some("warn") {
                st.tokens.warning
            } else if output.state.as_deref() == Some("ok") {
                st.tokens.success
            } else {
                accent
            };
            let bp = RectF::new(PAD + w - 76.0, 12.0, 76.0, 22.0);
            draw_button_bg(&rt, bp, badge_col.with_alpha(0.18), true);
            text!(
                &badge_txt,
                bp,
                10.5,
                TextWeight::Bold,
                TextAlign::Center,
                badge_col
            );

            let out_card = RectF::new(PAD, 44.0, w, 104.0);
            draw_button_bg(&rt, out_card, st.tokens.widget_card, false);
            if command.trim().is_empty() {
                // Wrapped: as one line this hint was cut after a few words.
                let hint = loc.get_or(
                    "CustomScriptUnset",
                    "No command configured yet. Edit in Widgets settings or paste an AI-generated one-liner.",
                );
                let inner_w = out_card.width - 24.0;
                let lines = wrap_text_lines(&mut st.ctx, hint, &font, 12.0, inner_w, 4);
                let mut ly = out_card.y + 12.0;
                for l in &lines {
                    text!(
                        l,
                        RectF::new(out_card.x + 12.0, ly, inner_w, 18.0),
                        12.0,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        fg2
                    );
                    ly += 18.0;
                }
            } else {
                let p_txt = if output.last_error.is_some() && output.primary.is_empty() {
                    // Red "Waiting for output…" contradicted the ERROR badge.
                    "Script failed"
                } else if output.primary.is_empty() {
                    "Waiting for output…"
                } else {
                    output.primary.as_str()
                };
                text!(
                    p_txt,
                    RectF::new(
                        out_card.x + 12.0,
                        out_card.y + 10.0,
                        out_card.width - 24.0,
                        24.0
                    ),
                    14.5,
                    TextWeight::Bold,
                    TextAlign::Leading,
                    if output.last_error.is_some() {
                        st.tokens.danger
                    } else {
                        fg
                    }
                );
                let s_txt = output
                    .last_error
                    .as_deref()
                    .filter(|e| !e.is_empty())
                    .unwrap_or(if !output.secondary.is_empty() {
                        output.secondary.as_str()
                    } else {
                        output.tooltip.as_str()
                    });
                text!(
                    s_txt,
                    RectF::new(
                        out_card.x + 12.0,
                        out_card.y + 38.0,
                        out_card.width - 24.0,
                        34.0
                    ),
                    11.5,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2
                );
                if let Some(p) = output.progress.filter(|_| output.last_error.is_none()) {
                    let bar_w = out_card.width - 24.0;
                    let by = out_card.bottom() - 14.0;
                    draw_button_bg(
                        &rt,
                        RectF::new(out_card.x + 12.0, by, bar_w, 5.0),
                        fg2.with_alpha(0.16),
                        true,
                    );
                    draw_button_bg(
                        &rt,
                        RectF::new(
                            out_card.x + 12.0,
                            by,
                            (bar_w * p.clamp(0.0, 1.0)).max(5.0),
                            5.0,
                        ),
                        badge_col,
                        true,
                    );
                }
            }

            let cmd_box = RectF::new(PAD, 158.0, w, 46.0);
            draw_button_bg(&rt, cmd_box, st.tokens.widget_card, false);
            text!(
                &if command.trim().is_empty() {
                    "Tip: click 'Copy AI Prompt' below to generate a script".to_string()
                } else {
                    format!("> {}", command.trim())
                },
                RectF::new(
                    cmd_box.x + 10.0,
                    cmd_box.y + 6.0,
                    cmd_box.width - 20.0,
                    34.0
                ),
                10.5,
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
    if !buttons.is_empty() {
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

/// Renders any `PopoverContent` into a PNG via the real Direct2D popover painter.
#[allow(clippy::too_many_arguments)]
pub fn render_popover_png(
    out: &std::path::Path,
    id: &str,
    content: PopoverContent,
    settings: &AppSettings,
    tokens: &ThemeTokens,
    qs_wifi: Vec<crate::hardware::wifi::WifiNetwork>,
    qs_bt: Vec<crate::hardware::bluetooth_devices::BtDevice>,
    scale: f32,
) -> Result<(u32, u32), String> {
    let ctx = RenderContext::new().map_err(|e| format!("RenderContext: {e:?}"))?;
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut cfg = settings.clone();
    cfg.menu_surface.opacity = if tokens.is_dark { 0.94 } else { 0.96 };
    let mut st = Box::new(PopoverState {
        hwnd: HWND::default(),
        widget_id: id.to_string(),
        content: Some(content),
        tokens: tokens.clone(),
        settings: cfg.clone(),
        loc: Localization::new(&cfg.language),
        target: None,
        ctx,
        visible: true,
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
        qs_wifi,
        qs_bt,
        qs_rows: Vec::new(),
        qs_back: RectF::default(),
        qs_status: None,
        brightness_sliders: Vec::new(),
        brightness_drag: None,
    });
    let (w, h) = popover_size(&st);
    st.target = st
        .ctx
        .create_wic_target(w.ceil() as u32, h.ceil() as u32, scale);
    unsafe {
        paint(&mut st);
    }
    st.target
        .as_ref()
        .ok_or_else(|| "missing WIC target".to_string())?
        .save_wic_png(out)
}

/// Same sky colours as the dock tile: amber sun / storm, blue rain / snow.
fn sky_tint(tokens: &crate::theme::ThemeTokens, gk: GlyphKind) -> ColorRgba {
    match gk {
        GlyphKind::Weather | GlyphKind::CloudSun | GlyphKind::CloudBolt => tokens.warning,
        GlyphKind::CloudRain | GlyphKind::CloudSnow => ColorRgba::new(0.30, 0.60, 0.95, 1.0),
        _ => tokens.text_secondary,
    }
}

/// Greedy word wrap with measured widths; words longer than a line (paths, URLs)
/// are broken by character. The last kept line ends with "…" when text remains.
fn wrap_text_lines(
    ctx: &mut crate::render::engine::RenderContext,
    text: &str,
    font: &str,
    size: f32,
    width: f32,
    max_lines: usize,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut truncated = false;
    'outer: for para in text.lines() {
        let mut cur = String::new();
        for word in para.split_whitespace() {
            let cand = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if ctx.measure_text(&cand, font, size, TextWeight::Normal) <= width {
                cur = cand;
                continue;
            }
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                if lines.len() >= max_lines {
                    truncated = true;
                    break 'outer;
                }
            }
            // Break an over-long word by characters.
            let mut piece = String::new();
            for ch in word.chars() {
                piece.push(ch);
                if ctx.measure_text(&piece, font, size, TextWeight::Normal) > width {
                    piece.pop();
                    lines.push(std::mem::take(&mut piece));
                    if lines.len() >= max_lines {
                        truncated = true;
                        break 'outer;
                    }
                    piece.push(ch);
                }
            }
            cur = piece;
        }
        lines.push(cur);
        if lines.len() >= max_lines {
            truncated = true;
            break;
        }
    }
    let consumed: usize = lines.iter().map(|l| l.chars().count()).sum();
    if truncated
        && consumed
            < text
                .split_whitespace()
                .map(|w| w.chars().count())
                .sum::<usize>()
    {
        if let Some(last) = lines.last_mut() {
            while !last.is_empty()
                && ctx.measure_text(&format!("{last}…"), font, size, TextWeight::Normal) > width
            {
                last.pop();
            }
            last.push('…');
        }
    }
    lines
}
