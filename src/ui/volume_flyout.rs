use crate::config::{AppSettings, FlyoutPosition, SurfaceKind};
use crate::hardware::bluetooth_devices::{self, BtDevice};
use crate::hardware::wireless_battery::{WirelessDeviceBattery, WirelessDeviceKind};
use crate::layout::RectF;
use crate::media::{AudioCommand, AudioSnapshot};
use crate::platform::backdrop::{apply_window_backdrop, BackdropKind, CornerKind};
use crate::platform::monitors::MonitorInfoData;
use crate::platform::osd_suppress::{hide_native_volume_osd, show_native_volume_osd};
use crate::render::animation::TweenScalar;
use crate::render::engine::{
    d2d_color, d2d_rect, IconCache, RenderContext, TextAlign, TextWeight, WindowTarget,
};
use crate::render::primitives::{
    draw_button_bg, draw_flyout_surface, draw_glyph, draw_slider, slider_thumb_color, GlyphKind,
};
use crate::theme::ThemeTokens;
use crate::ui::window_base::{
    anchor_flyout_rect, compute_flyout_rect, create_popup_window, draw_text, hide_window,
    is_cursor_over_hwnd, register_class, show_window_topmost, window_scale,
};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ValidateRect, PAINTSTRUCT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetWindowLongPtrW, KillTimer, SetTimer, SetWindowLongPtrW, CREATESTRUCTW,
    GWLP_USERDATA, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE,
    WM_PAINT, WM_TIMER,
};

const VOL_CLASS: &str = "BBTaskbar_VolumeFlyout";
const TIMER_TICK: usize = 1;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

struct BtRowItem {
    name: String,
    address: Option<u64>,
    connected: bool,
    is_audio: bool,
    kind: WirelessDeviceKind,
    battery_pct: Option<u8>,
    is_low: bool,
}

struct VolumeState {
    hwnd: HWND,
    audio: AudioSnapshot,
    wireless: Vec<WirelessDeviceBattery>,
    bt_devices: Vec<BtDevice>,
    bt_expanded: bool,
    bt_status: Option<String>,
    bt_busy: bool,
    bt_tx: Sender<Vec<BtDevice>>,
    bt_rx: Receiver<Vec<BtDevice>>,
    tokens: ThemeTokens,
    settings: AppSettings,
    target: Option<WindowTarget>,
    ctx: RenderContext,
    audio_tx: Sender<AudioCommand>,
    expanded: bool,
    expand_anim: TweenScalar,
    visible: bool,
    hide_at: Option<Instant>,
    last_tick: Instant,
    base_rect: RectF,
    work_area_top: f32,
    anchored_top: bool,
    last_anchor: Option<RectF>,
    mute_rect: RectF,
    master_slider_rect: RectF,
    mic_mute_rect: RectF,
    mic_slider_rect: RectF,
    chevron_rect: RectF,
    session_rects: Vec<(u32, RectF, RectF)>, // pid, mute_rect, slider_rect
    dragging_pid: Option<Option<u32>>,       // Some(None) = master, Some(Some(pid)) = app
    dragging_mic: bool,
    hover: Option<(f32, f32)>,
    icons: IconCache,
    /// Output device list expanded under the device header.
    devices_open: bool,
    device_header_rect: RectF,
    device_rects: Vec<(String, RectF)>,
    bt_header_rect: RectF,
    bt_refresh_rect: RectF,
    /// Action button per BT row: (Some(bt_addr), connect_bool, rect) or (None, _, rect) for Windows Settings.
    bt_action_rects: Vec<(Option<u64>, bool, RectF)>,
    link_rects: Vec<(String, RectF)>,
}

pub struct VolumeFlyoutWindow {
    pub hwnd: HWND,
    state: Box<VolumeState>,
}

impl VolumeFlyoutWindow {
    pub fn new(
        settings: &AppSettings,
        tokens: &ThemeTokens,
        audio_tx: Sender<AudioCommand>,
    ) -> Option<Self> {
        register_class(VOL_CLASS, Some(wnd_proc));
        let ctx = RenderContext::new().ok()?;
        let (bt_tx, bt_rx) = mpsc::channel();
        let mut state = Box::new(VolumeState {
            hwnd: HWND::default(),
            audio: AudioSnapshot::default(),
            wireless: Vec::new(),
            bt_devices: Vec::new(),
            bt_expanded: false,
            bt_status: None,
            bt_busy: false,
            bt_tx,
            bt_rx,
            tokens: tokens.clone(),
            settings: settings.clone(),
            target: None,
            ctx,
            audio_tx,
            expanded: false,
            expand_anim: TweenScalar::new(0.0),
            visible: false,
            hide_at: None,
            last_tick: Instant::now(),
            base_rect: RectF::new(-4000.0, -4000.0, 356.0, HEAD_H),
            work_area_top: 0.0,
            anchored_top: false,
            last_anchor: None,
            mute_rect: RectF::default(),
            master_slider_rect: RectF::default(),
            mic_mute_rect: RectF::default(),
            mic_slider_rect: RectF::default(),
            chevron_rect: RectF::default(),
            session_rects: Vec::new(),
            dragging_pid: None,
            dragging_mic: false,
            hover: None,
            icons: IconCache::new(32),
            devices_open: false,
            device_header_rect: RectF::default(),
            device_rects: Vec::new(),
            bt_header_rect: RectF::default(),
            bt_refresh_rect: RectF::default(),
            bt_action_rects: Vec::new(),
            link_rects: Vec::new(),
        });
        let ptr = (&mut *state as *mut VolumeState) as isize;
        let hwnd = create_popup_window(
            VOL_CLASS,
            "BBTaskbar Volume Mixer",
            state.base_rect,
            true,
            false,
            ptr,
        )?;
        state.hwnd = hwnd;
        state.target = state.ctx.create_hwnd_target(hwnd, 320, 52);
        Some(Self { hwnd, state })
    }

    pub fn update_audio(
        &mut self,
        snap: &AudioSnapshot,
        settings: &AppSettings,
        tokens: &ThemeTokens,
    ) {
        self.state.audio = snap.clone();
        // Our own loopback/visualizer session is noise in the mixer.
        let own_pid = std::process::id();
        self.state.audio.app_sessions.retain(|a| a.pid != own_pid);
        self.state.settings = settings.clone();
        self.state.tokens = tokens.clone();
        if !settings.volume_control_enabled {
            show_native_volume_osd();
        }
        if self.state.visible
            && self.state.expanded
            && self.state.dragging_pid.is_none()
            && !self.state.dragging_mic
        {
            unsafe {
                fit_window(&mut self.state, self.hwnd);
            }
        }
        if self.state.visible {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn update_wireless(&mut self, wireless: &[WirelessDeviceBattery]) {
        self.state.wireless = wireless.to_vec();
        if self.state.visible
            && self.state.expanded
            && self.state.dragging_pid.is_none()
            && !self.state.dragging_mic
        {
            unsafe {
                fit_window(&mut self.state, self.hwnd);
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn refresh_bluetooth(&mut self, wireless: &[WirelessDeviceBattery]) {
        self.state.wireless = wireless.to_vec();
        spawn_bt_refresh(&self.state);
    }

    pub fn show(
        &mut self,
        start_expanded: bool,
        monitors: &[MonitorInfoData],
        media_flyout_rect: Option<RectF>,
        anchor: Option<RectF>,
    ) {
        if !self.state.settings.volume_control_enabled {
            return;
        }
        hide_native_volume_osd();

        let mon = monitors
            .get(self.state.settings.flyout_selected_monitor)
            .or_else(|| monitors.first())
            .cloned()
            .unwrap_or(MonitorInfoData {
                index: 0,
                device_name: String::new(),
                is_primary: true,
                bounds: RectF::new(0.0, 0.0, 1920.0, 1080.0),
                work_area: RectF::new(0.0, 0.0, 1920.0, 1032.0),
                dpi: 96,
            });
        self.state.work_area_top = mon.work_area.y;

        self.state.expanded = start_expanded && self.state.settings.volume_mixer_enabled;
        let w = media_flyout_rect
            .filter(|_| self.state.settings.volume_control_above_media_flyout)
            .map(|r| r.width / mon.scale_factor())
            .unwrap_or(356.0);
        let h = current_height(&self.state);
        let pos = if self.state.settings.volume_control_above_media_flyout {
            self.state.settings.flyout_position
        } else {
            FlyoutPosition::BottomCenter
        };
        let above = if self.state.settings.volume_control_above_media_flyout {
            media_flyout_rect
        } else {
            None
        };
        self.state.last_anchor = anchor;
        self.state.anchored_top = anchor.is_some_and(|a| {
            crate::ui::window_base::effective_anchor_edge(a, monitors, self.state.settings.edge)
                == crate::config::DockEdge::Top
        });
        let rect = match (above, anchor) {
            (Some(_), _) | (None, None) => compute_flyout_rect(pos, &mon, w, h, 16.0, above),
            (None, Some(a)) => anchor_flyout_rect(a, monitors, self.state.settings.edge, w, h),
        };
        self.state.base_rect = rect;
        self.state.visible = true;
        self.state.hide_at = Some(
            Instant::now()
                + Duration::from_millis(self.state.settings.volume_control_duration_ms as u64),
        );
        self.state.last_tick = Instant::now();

        if let Some(ref mut t) = self.state.target {
            t.resize(w as u32, h as u32);
        }
        let backdrop = if self.state.settings.volume_mixer_acrylic_enabled {
            BackdropKind::Acrylic
        } else {
            BackdropKind::Mica
        };
        apply_window_backdrop(
            self.hwnd,
            backdrop,
            self.state.tokens.is_dark,
            CornerKind::Round,
        );
        show_window_topmost(self.hwnd, rect, false);
        crate::ui::window_base::light_dismiss_watch(self.hwnd, anchor);
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
            SetTimer(self.hwnd, TIMER_TICK, 50, None);
        }
    }

    /// Keeps an open OSD up a little longer (repeated volume key presses).
    pub fn bump(&mut self) {
        self.state.hide_at = Some(
            Instant::now()
                + Duration::from_millis(self.state.settings.volume_control_duration_ms as u64),
        );
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn is_visible(&self) -> bool {
        self.state.visible
    }

    pub fn current_anchor(&self) -> Option<RectF> {
        self.state.last_anchor
    }

    pub fn hide(&mut self) {
        self.state.visible = false;
        crate::ui::window_base::light_dismiss_unwatch(self.hwnd);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TICK);
        }
        hide_window(self.hwnd);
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut VolumeState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        m if m == crate::ui::window_base::WM_APP_LIGHT_DISMISS => {
            if st.visible {
                st.visible = false;
                let _ = KillTimer(hwnd, TIMER_TICK);
                hide_window(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_TICK => {
            let mut bt_updated = false;
            while let Ok(devs) = st.bt_rx.try_recv() {
                st.bt_devices = devs;
                st.bt_busy = false;
                st.bt_status = None;
                bt_updated = true;
            }
            if bt_updated && st.visible {
                fit_window(st, hwnd);
                let _ = InvalidateRect(hwnd, None, false);
            }
            let now = Instant::now();
            let dt = (now - st.last_tick).as_secs_f32() * 1000.0;
            st.last_tick = now;
            if st.expand_anim.step(dt) {
                let _ = InvalidateRect(hwnd, None, false);
            }
            if is_cursor_over_hwnd(hwnd)
                || st.dragging_pid.is_some()
                || st.dragging_mic
                || st.bt_busy
            {
                st.hide_at = Some(
                    now + Duration::from_millis(st.settings.volume_control_duration_ms as u64),
                );
                return LRESULT(0);
            }
            if let Some(deadline) = st.hide_at {
                if now >= deadline {
                    let _ = KillTimer(hwnd, TIMER_TICK);
                    st.visible = false;
                    hide_window(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / crate::ui::window_base::window_scale(hwnd);
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32
                / crate::ui::window_base::window_scale(hwnd);
            SetCapture(hwnd);
            if st.master_slider_rect.contains(px, py) {
                st.dragging_pid = Some(None);
                let frac =
                    ((px - st.master_slider_rect.x) / st.master_slider_rect.width).clamp(0.0, 1.0);
                let _ = st.audio_tx.send(AudioCommand::SetMasterVolume(frac));
            } else if st.mic_slider_rect.contains(px, py) {
                st.dragging_mic = true;
                let frac = ((px - st.mic_slider_rect.x) / st.mic_slider_rect.width).clamp(0.0, 1.0);
                let _ = st.audio_tx.send(AudioCommand::SetMicVolume(frac));
            } else {
                for &(pid, _, srect) in &st.session_rects {
                    if srect.contains(px, py) {
                        st.dragging_pid = Some(Some(pid));
                        let frac = ((px - srect.x) / srect.width).clamp(0.0, 1.0);
                        let _ = st
                            .audio_tx
                            .send(AudioCommand::SetSessionVolume { pid, volume: frac });
                        break;
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            st.hover = None;
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / crate::ui::window_base::window_scale(hwnd);
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32
                / crate::ui::window_base::window_scale(hwnd);
            if st.hover.is_none() {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            st.hover = Some((px, py));
            let _ = InvalidateRect(hwnd, None, false);
            if st.dragging_mic {
                let frac = ((px - st.mic_slider_rect.x) / st.mic_slider_rect.width).clamp(0.0, 1.0);
                let _ = st.audio_tx.send(AudioCommand::SetMicVolume(frac));
            } else if let Some(target_pid) = st.dragging_pid {
                match target_pid {
                    None => {
                        let frac = ((px - st.master_slider_rect.x) / st.master_slider_rect.width)
                            .clamp(0.0, 1.0);
                        let _ = st.audio_tx.send(AudioCommand::SetMasterVolume(frac));
                    }
                    Some(pid) => {
                        if let Some(&(_, _, srect)) = st.session_rects.iter().find(|r| r.0 == pid) {
                            let frac = ((px - srect.x) / srect.width).clamp(0.0, 1.0);
                            let _ = st
                                .audio_tx
                                .send(AudioCommand::SetSessionVolume { pid, volume: frac });
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let was_dragging = st.dragging_pid.take().is_some() || st.dragging_mic;
            st.dragging_mic = false;
            if was_dragging {
                return LRESULT(0);
            }
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / crate::ui::window_base::window_scale(hwnd);
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32
                / crate::ui::window_base::window_scale(hwnd);

            if st.mute_rect.contains(px, py) {
                let _ = st.audio_tx.send(AudioCommand::ToggleMasterMute);
            } else if st.mic_mute_rect.contains(px, py) {
                let _ = st.audio_tx.send(AudioCommand::ToggleMicMute);
            } else if st.settings.volume_mixer_enabled && st.chevron_rect.contains(px, py) {
                st.expanded = !st.expanded;
                st.devices_open = false;
                st.expand_anim.start(
                    if st.expanded { 1.0 } else { 0.0 },
                    180,
                    st.settings.flyout_animation_easing,
                );
                fit_window(st, hwnd);
            } else if st.device_header_rect.contains(px, py) {
                st.devices_open = !st.devices_open;
                fit_window(st, hwnd);
            } else if st.bt_refresh_rect.contains(px, py) {
                if !st.bt_busy {
                    st.bt_status = Some("Refreshing…".into());
                    spawn_bt_refresh(st);
                    let _ = InvalidateRect(hwnd, None, false);
                }
            } else if st.bt_header_rect.contains(px, py) {
                st.bt_expanded = !st.bt_expanded;
                fit_window(st, hwnd);
            } else if let Some((addr_opt, connect, _)) = st
                .bt_action_rects
                .iter()
                .find(|(_, _, r)| r.contains(px, py))
                .cloned()
            {
                match addr_opt {
                    Some(addr) if !st.bt_busy => {
                        st.bt_busy = true;
                        st.bt_status = Some(
                            if connect {
                                "Connecting…"
                            } else {
                                "Disconnecting…"
                            }
                            .into(),
                        );
                        let bt_tx = st.bt_tx.clone();
                        let audio_tx = st.audio_tx.clone();
                        let _ = std::thread::Builder::new()
                            .name("bt-vol-toggle".into())
                            .spawn(move || {
                                let _ = bluetooth_devices::set_audio_connected(addr, connect);
                                std::thread::sleep(Duration::from_millis(1200));
                                let _ = bt_tx.send(bluetooth_devices::list_paired());
                                let _ = audio_tx.send(AudioCommand::Refresh);
                                crate::ui::window_base::wake_app();
                            });
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    Some(_) => {}
                    None => crate::platform::shell::open_url("ms-settings:bluetooth"),
                }
            } else if let Some((id, _)) = st
                .device_rects
                .iter()
                .find(|(_, r)| r.contains(px, py))
                .cloned()
            {
                let _ = st.audio_tx.send(AudioCommand::SetDefaultDevice(id.clone()));
                for d in st.audio.output_devices.iter_mut() {
                    d.is_default = d.id == id;
                }
                st.devices_open = false;
                fit_window(st, hwnd);
            } else if let Some((uri, _)) = st
                .link_rects
                .iter()
                .find(|(_, r)| r.contains(px, py))
                .cloned()
            {
                crate::platform::shell::open_url(&uri);
            } else {
                for &(pid, mrect, _) in &st.session_rects {
                    if mrect.contains(px, py) {
                        let _ = st.audio_tx.send(AudioCommand::ToggleSessionMute { pid });
                        break;
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
            // Wheel over an app row adjusts that app; anywhere else the master volume.
            let over_app = st.hover.and_then(|(x, y)| {
                st.session_rects
                    .iter()
                    .find(|(_, icon, slider)| {
                        y >= icon.y.min(slider.y) - 6.0 && y <= slider.bottom() + 6.0 && x >= icon.x
                    })
                    .map(|(pid, _, _)| *pid)
            });
            if let Some(pid) = over_app {
                let _ = st.audio_tx.send(AudioCommand::NudgeSessionVolume {
                    pid,
                    notches: delta,
                });
            } else {
                let _ = st.audio_tx.send(AudioCommand::NudgeMasterVolume(delta));
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint_volume(st);
            let _ = EndPaint(hwnd, &ps);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Height of the master-volume row.
const HEAD_H: f32 = 56.0;
/// Height of one per-app mixer row.
const ROW_H: f32 = 48.0;
const MAX_ROWS: usize = 5;
/// Output-device header and device list rows.
const DEV_H: f32 = 44.0;
const DEV_ROW: f32 = 34.0;
const MAX_DEVICES: usize = 6;
/// Bluetooth & Wireless section inside expanded flyout.
const BT_HEAD_H: f32 = 28.0;
const BT_ROW_H: f32 = 40.0;
/// Microphone toggle + volume bar above Master volume.
const MIC_H: f32 = 46.0;
/// Footer with links to Windows sound/Bluetooth settings.
const FOOT_H: f32 = 36.0;

fn spawn_bt_refresh(st: &VolumeState) {
    let tx = st.bt_tx.clone();
    let _ = std::thread::Builder::new()
        .name("bt-vol-list".into())
        .spawn(move || {
            let devs = bluetooth_devices::list_paired();
            let _ = tx.send(devs);
        });
}

fn match_wireless_battery<'a>(
    name: &str,
    wireless: &'a [WirelessDeviceBattery],
) -> Option<&'a WirelessDeviceBattery> {
    let low = name.to_lowercase();
    wireless.iter().find(|b| {
        let bl = b.name.to_lowercase();
        !bl.is_empty() && (bl.contains(&low) || low.contains(&bl))
    })
}

fn merged_bt_rows(bt_devices: &[BtDevice], wireless: &[WirelessDeviceBattery]) -> Vec<BtRowItem> {
    let mut rows = Vec::new();
    for d in bt_devices {
        let bat = match_wireless_battery(&d.name, wireless);
        rows.push(BtRowItem {
            name: d.name.clone(),
            address: Some(d.address),
            connected: d.connected,
            is_audio: d.is_audio,
            kind: d.kind,
            battery_pct: bat.map(|b| b.percent),
            is_low: bat.is_some_and(|b| b.is_low),
        });
    }
    for b in wireless {
        let bl = b.name.to_lowercase();
        let already = bt_devices.iter().any(|d| {
            let dl = d.name.to_lowercase();
            !dl.is_empty() && (dl.contains(&bl) || bl.contains(&dl))
        });
        if !already {
            rows.push(BtRowItem {
                name: b.name.clone(),
                address: None,
                connected: true,
                is_audio: false,
                kind: b.kind,
                battery_pct: Some(b.percent),
                is_low: b.is_low,
            });
        }
    }
    rows
}

fn bt_visible_count(st: &VolumeState) -> usize {
    let total = merged_bt_rows(&st.bt_devices, &st.wireless).len();
    if total == 0 {
        1
    } else if st.bt_expanded {
        total.min(6)
    } else {
        total.min(2)
    }
}

fn bt_section_h(st: &VolumeState) -> f32 {
    BT_HEAD_H + bt_visible_count(st) as f32 * BT_ROW_H + 6.0
}

fn device_list_h(st: &VolumeState) -> f32 {
    if st.devices_open {
        st.audio.output_devices.len().min(MAX_DEVICES) as f32 * DEV_ROW + 6.0
    } else {
        0.0
    }
}

fn current_height(st: &VolumeState) -> f32 {
    if st.expanded && st.settings.volume_mixer_enabled {
        let rows = st.audio.app_sessions.len().clamp(1, MAX_ROWS) as f32;
        4.0 + DEV_H
            + device_list_h(st)
            + bt_section_h(st)
            + rows * ROW_H
            + 6.0
            + MIC_H
            + HEAD_H
            + FOOT_H
    } else {
        HEAD_H
    }
}

/// Grows/shrinks the window (anchored at its bottom edge) to fit the content.
unsafe fn fit_window(st: &mut VolumeState, hwnd: HWND) {
    let sc = window_scale(hwnd);
    let new_h = current_height(st);
    let dy = new_h * sc - st.base_rect.height;
    if dy.abs() < 0.5 {
        return;
    }
    if !st.anchored_top {
        st.base_rect.y = (st.base_rect.y - dy).max(st.work_area_top + 8.0 * sc);
    }
    st.base_rect.height = new_h * sc;
    if let Some(ref mut t) = st.target {
        t.resize((st.base_rect.width / sc) as u32, new_h as u32);
    }
    show_window_topmost(hwnd, st.base_rect, false);
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe fn paint_volume(st: &mut VolumeState) {
    let Some(ref mut target) = st.target else {
        return;
    };
    let Some(rt) = target.rt() else {
        return;
    };
    let sz = rt.GetSize();
    rt.BeginDraw();
    rt.Clear(Some(&d2d_color(crate::theme::ColorRgba::new(
        0.0, 0.0, 0.0, 0.0,
    ))));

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
    let hover = st.hover;
    let is_hover = |r: RectF| hover.is_some_and(|(x, y)| r.contains(x, y));
    let hover_bg = st.tokens.widget_card_hover;
    let thumb = slider_thumb_color(st.tokens.is_dark);
    let track = st.tokens.text_secondary.with_alpha(0.28);
    let fg = st.tokens.text_primary;
    let fg2 = st.tokens.text_secondary;
    let expanded = st.expanded && st.settings.volume_mixer_enabled;
    let base_y = if expanded {
        sz.height - HEAD_H - FOOT_H
    } else {
        sz.height - HEAD_H
    };

    st.session_rects.clear();
    st.device_rects.clear();
    st.bt_action_rects.clear();
    st.link_rects.clear();
    st.device_header_rect = RectF::default();
    st.bt_header_rect = RectF::default();
    st.bt_refresh_rect = RectF::default();
    st.mic_mute_rect = RectF::default();
    st.mic_slider_rect = RectF::default();

    if expanded {
        // ---- Output device -------------------------------------------------------
        let mut y = 4.0;
        let header = RectF::new(6.0, y, sz.width - 12.0, DEV_H - 4.0);
        st.device_header_rect = header;
        if is_hover(header) || st.devices_open {
            draw_button_bg(&rt, header, hover_bg, false);
        }
        draw_glyph(
            &st.ctx.d2d_factory,
            &rt,
            RectF::new(
                header.x + 10.0,
                header.y + (header.height - 18.0) * 0.5,
                18.0,
                18.0,
            ),
            GlyphKind::Speaker,
            fg,
        );
        let default_name = st
            .audio
            .output_devices
            .iter()
            .find(|d| d.is_default)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "Output device".into());
        draw_text(
            &mut st.ctx,
            &rt,
            "Output",
            RectF::new(header.x + 38.0, header.y + 2.0, header.width - 70.0, 15.0),
            &font,
            10.0,
            TextWeight::Normal,
            TextAlign::Leading,
            fg2,
        );
        draw_text(
            &mut st.ctx,
            &rt,
            &default_name,
            RectF::new(header.x + 38.0, header.y + 16.0, header.width - 70.0, 19.0),
            &font,
            12.5,
            TextWeight::SemiBold,
            TextAlign::Leading,
            fg,
        );
        draw_glyph(
            &st.ctx.d2d_factory,
            &rt,
            RectF::new(
                header.right() - 28.0,
                header.y + (header.height - 16.0) * 0.5,
                16.0,
                16.0,
            ),
            if st.devices_open {
                GlyphKind::ChevronUp
            } else {
                GlyphKind::ChevronDown
            },
            fg2,
        );
        y += DEV_H;

        if st.devices_open {
            let devices = st.audio.output_devices.clone();
            for d in devices.iter().take(MAX_DEVICES) {
                let r = RectF::new(14.0, y, sz.width - 28.0, DEV_ROW - 2.0);
                if is_hover(r) {
                    draw_button_bg(&rt, r, hover_bg, false);
                }
                // Radio indicator: filled for the default device.
                let cx = r.x + 16.0;
                let cy = r.y + r.height * 0.5;
                if let Ok(br) = rt.CreateSolidColorBrush(
                    &d2d_color(if d.is_default {
                        st.tokens.accent
                    } else {
                        fg2.with_alpha(0.7)
                    }),
                    None,
                ) {
                    let e = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy },
                        radiusX: 6.5,
                        radiusY: 6.5,
                    };
                    if d.is_default {
                        rt.FillEllipse(&e, &br);
                        br.SetColor(&d2d_color(crate::theme::ColorRgba::new(1.0, 1.0, 1.0, 1.0)));
                        let dot = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: 2.5,
                            radiusY: 2.5,
                        };
                        rt.FillEllipse(&dot, &br);
                    } else {
                        rt.DrawEllipse(&e, &br, 1.2, None);
                    }
                }
                draw_text(
                    &mut st.ctx,
                    &rt,
                    &d.name,
                    RectF::new(r.x + 32.0, r.y, r.width - 40.0, r.height),
                    &font,
                    12.0,
                    if d.is_default {
                        TextWeight::SemiBold
                    } else {
                        TextWeight::Normal
                    },
                    TextAlign::Leading,
                    fg,
                );
                st.device_rects.push((d.id.clone(), r));
                y += DEV_ROW;
            }
            y += 6.0;
        }

        // ---- Bluetooth & Wireless ----------------------------------------------
        let all_bt = merged_bt_rows(&st.bt_devices, &st.wireless);
        let bt_count = all_bt.len();
        let bt_head = RectF::new(10.0, y, sz.width - 52.0, BT_HEAD_H);
        if bt_count > 2 {
            st.bt_header_rect = bt_head;
            if is_hover(bt_head) {
                draw_button_bg(&rt, bt_head, hover_bg, false);
            }
        }
        draw_glyph(
            &st.ctx.d2d_factory,
            &rt,
            RectF::new(14.0, y + (BT_HEAD_H - 14.0) * 0.5, 14.0, 14.0),
            GlyphKind::Bluetooth,
            st.tokens.accent,
        );
        let bt_title = if bt_count > 0 {
            format!("Bluetooth & Wireless ({bt_count})")
        } else {
            "Bluetooth & Wireless".to_string()
        };
        draw_text(
            &mut st.ctx,
            &rt,
            &bt_title,
            RectF::new(34.0, y, sz.width - 140.0, BT_HEAD_H),
            &font,
            11.0,
            TextWeight::SemiBold,
            TextAlign::Leading,
            fg2,
        );
        if let Some(ref msg_txt) = st.bt_status {
            draw_text(
                &mut st.ctx,
                &rt,
                msg_txt,
                RectF::new(sz.width - 150.0, y, 108.0, BT_HEAD_H),
                &font,
                10.5,
                TextWeight::Normal,
                TextAlign::Trailing,
                st.tokens.accent,
            );
        } else if bt_count > 2 {
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(sz.width - 62.0, y + (BT_HEAD_H - 12.0) * 0.5, 12.0, 12.0),
                if st.bt_expanded {
                    GlyphKind::ChevronUp
                } else {
                    GlyphKind::ChevronDown
                },
                fg2,
            );
        }
        let refresh_r = RectF::new(sz.width - 36.0, y + 2.0, 24.0, 24.0);
        st.bt_refresh_rect = refresh_r;
        if is_hover(refresh_r) {
            draw_button_bg(&rt, refresh_r, hover_bg, true);
        }
        draw_glyph(
            &st.ctx.d2d_factory,
            &rt,
            RectF::new(refresh_r.x + 5.0, refresh_r.y + 5.0, 14.0, 14.0),
            GlyphKind::Reset,
            fg2,
        );
        y += BT_HEAD_H;

        let shown_bt = if st.bt_expanded { 6 } else { 2 };
        if all_bt.is_empty() {
            let row = RectF::new(8.0, y, sz.width - 16.0, BT_ROW_H - 4.0);
            draw_button_bg(&rt, row, st.tokens.widget_card, false);
            draw_text(
                &mut st.ctx,
                &rt,
                "No paired Bluetooth audio devices",
                RectF::new(row.x + 12.0, row.y, row.width - 96.0, row.height),
                &font,
                11.5,
                TextWeight::Normal,
                TextAlign::Leading,
                fg2,
            );
            let act_r = RectF::new(
                row.right() - 78.0,
                row.y + (row.height - 24.0) * 0.5,
                70.0,
                24.0,
            );
            let hov = is_hover(act_r);
            draw_button_bg(
                &rt,
                act_r,
                if hov {
                    hover_bg
                } else {
                    st.tokens.text_secondary.with_alpha(0.12)
                },
                false,
            );
            draw_text(
                &mut st.ctx,
                &rt,
                "Settings",
                act_r,
                &font,
                10.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            st.bt_action_rects.push((None, false, act_r));
            y += BT_ROW_H;
        } else {
            for dev in all_bt.iter().take(shown_bt) {
                let row = RectF::new(8.0, y, sz.width - 16.0, BT_ROW_H - 4.0);
                let row_bg = if dev.connected {
                    st.tokens.accent.with_alpha(0.09)
                } else {
                    st.tokens.widget_card
                };
                draw_button_bg(&rt, row, row_bg, false);
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(row.x + 10.0, row.y + (row.height - 18.0) * 0.5, 18.0, 18.0),
                    crate::widgets::wireless_glyph(dev.kind),
                    if dev.connected { st.tokens.accent } else { fg2 },
                );
                let act_w = if dev.is_audio && dev.address.is_some() && dev.connected {
                    78.0
                } else {
                    68.0
                };
                let act_r = RectF::new(
                    row.right() - act_w - 6.0,
                    row.y + (row.height - 24.0) * 0.5,
                    act_w,
                    24.0,
                );
                let bat_w = if dev.battery_pct.is_some() { 42.0 } else { 0.0 };
                let text_w = (act_r.x - (row.x + 36.0) - bat_w - 8.0).max(40.0);
                draw_text(
                    &mut st.ctx,
                    &rt,
                    &dev.name,
                    RectF::new(row.x + 36.0, row.y + 3.0, text_w, 16.0),
                    &font,
                    11.5,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg,
                );
                let state_lbl = if dev.connected { "Connected" } else { "Paired" };
                let sub = match dev.battery_pct {
                    Some(pct) => format!("{state_lbl} · {pct}%"),
                    None => state_lbl.to_string(),
                };
                draw_text(
                    &mut st.ctx,
                    &rt,
                    &sub,
                    RectF::new(row.x + 36.0, row.y + 19.0, text_w, 14.0),
                    &font,
                    10.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    if dev.is_low { st.tokens.danger } else { fg2 },
                );
                if let Some(pct) = dev.battery_pct {
                    let bat_r = RectF::new(
                        act_r.x - bat_w - 4.0,
                        row.y + (row.height - 20.0) * 0.5,
                        bat_w,
                        20.0,
                    );
                    let bcol = crate::widgets::wireless_ring_color(&st.tokens, pct, dev.is_low);
                    draw_button_bg(&rt, bat_r, bcol.with_alpha(0.18), false);
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        &format!("{pct}%"),
                        bat_r,
                        &font,
                        10.5,
                        TextWeight::SemiBold,
                        TextAlign::Center,
                        bcol,
                    );
                }
                let hov = is_hover(act_r);
                let (act_lbl, connect_next, act_bg, act_fg) =
                    if dev.is_audio && dev.address.is_some() {
                        if dev.connected {
                            (
                                "Disconnect",
                                false,
                                st.tokens.danger.with_alpha(if hov { 0.28 } else { 0.18 }),
                                st.tokens.danger,
                            )
                        } else {
                            (
                                "Connect",
                                true,
                                st.tokens.accent.with_alpha(if hov { 0.30 } else { 0.20 }),
                                st.tokens.accent,
                            )
                        }
                    } else {
                        (
                            "Settings",
                            false,
                            if hov {
                                hover_bg
                            } else {
                                st.tokens.text_secondary.with_alpha(0.12)
                            },
                            fg,
                        )
                    };
                draw_button_bg(&rt, act_r, act_bg, false);
                draw_text(
                    &mut st.ctx,
                    &rt,
                    act_lbl,
                    act_r,
                    &font,
                    10.5,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    act_fg,
                );
                st.bt_action_rects.push((
                    dev.address.filter(|_| dev.is_audio),
                    connect_next,
                    act_r,
                ));
                y += BT_ROW_H;
            }
        }
        y += 6.0;

        // ---- Per-app mixer ------------------------------------------------------
        if st.audio.app_sessions.is_empty() {
            draw_text(
                &mut st.ctx,
                &rt,
                "No apps are playing audio",
                RectF::new(14.0, y, sz.width - 28.0, ROW_H),
                &font,
                12.0,
                TextWeight::Normal,
                TextAlign::Center,
                fg2,
            );
        }
        let sessions = st.audio.app_sessions.clone();
        for (idx, app) in sessions.iter().take(MAX_ROWS).enumerate() {
            let ry = y + idx as f32 * ROW_H;
            let row = RectF::new(6.0, ry, sz.width - 12.0, ROW_H - 2.0);
            let active = st.settings.volume_mixer_highlight_active_apps && app.is_active;
            if active {
                draw_button_bg(&rt, row, st.tokens.accent.with_alpha(0.08), false);
            }
            let isz = 26.0;
            let mrect = RectF::new(14.0, ry + (ROW_H - 2.0 - isz) * 0.5, isz, isz);
            let hit = RectF::new(mrect.x - 5.0, mrect.y - 5.0, isz + 10.0, isz + 10.0);
            if is_hover(hit) {
                draw_button_bg(&rt, hit, hover_bg, false);
            }
            let opacity = if app.muted { 0.35 } else { 1.0 };
            let mut drew_icon = false;
            if !app.exe_path.is_empty() {
                if let Some(px) = st.icons.get_or_load_exe_icon(&app.exe_path, None).cloned() {
                    let key = format!("icon:{}", app.exe_path.to_ascii_lowercase());
                    if let Some(bmp) =
                        target.upload_bgra_bitmap(&key, px.width, px.height, &px.bgra_premul)
                    {
                        rt.DrawBitmap(
                            &bmp,
                            Some(&d2d_rect(mrect.x, mrect.y, isz, isz)),
                            opacity,
                            windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                        drew_icon = true;
                    }
                }
            }
            if !drew_icon {
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(mrect.x + 3.0, mrect.y + 3.0, 20.0, 20.0),
                    GlyphKind::Speaker,
                    fg2.with_alpha(opacity),
                );
            }
            if app.muted {
                let b = RectF::new(mrect.right() - 10.0, mrect.bottom() - 10.0, 14.0, 14.0);
                draw_button_bg(&rt, b, st.tokens.danger, true);
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(b.x + 2.0, b.y + 2.0, 10.0, 10.0),
                    GlyphKind::Close,
                    crate::theme::ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                );
            }
            let col_x = 52.0;
            let col_w = sz.width - col_x - 16.0;
            let mut name = app.display_name.clone();
            if let Some(first) = name.chars().next() {
                name = first.to_uppercase().collect::<String>() + &name[first.len_utf8()..];
            }
            draw_text(
                &mut st.ctx,
                &rt,
                &name,
                RectF::new(col_x + 8.0, ry + 4.0, col_w - 48.0, 17.0),
                &font,
                12.0,
                if active {
                    TextWeight::SemiBold
                } else {
                    TextWeight::Normal
                },
                TextAlign::Leading,
                fg,
            );
            let app_pct = if app.muted {
                "Muted".to_string()
            } else {
                format!("{}", (app.volume * 100.0).round() as i32)
            };
            draw_text(
                &mut st.ctx,
                &rt,
                &app_pct,
                RectF::new(sz.width - 16.0 - 44.0, ry + 4.0, 44.0, 17.0),
                &font,
                11.0,
                TextWeight::Normal,
                TextAlign::Trailing,
                fg2,
            );
            let srect = RectF::new(col_x, ry + 21.0, col_w, 20.0);
            draw_slider(
                &rt,
                srect,
                if app.muted { 0.0 } else { app.volume },
                track,
                if active {
                    st.tokens.accent
                } else {
                    st.tokens.accent.with_alpha(0.75)
                },
                thumb,
            );
            st.session_rects.push((app.pid, hit, srect));
        }

        let mic_y = base_y - MIC_H;
        if let Ok(sep) = rt.CreateSolidColorBrush(&d2d_color(st.tokens.border_rim), None) {
            rt.DrawLine(
                D2D_POINT_2F {
                    x: 0.0,
                    y: mic_y - 0.5,
                },
                D2D_POINT_2F {
                    x: sz.width,
                    y: mic_y - 0.5,
                },
                &sep,
                1.0,
                None,
            );
            rt.DrawLine(
                D2D_POINT_2F {
                    x: 0.0,
                    y: base_y - 0.5,
                },
                D2D_POINT_2F {
                    x: sz.width,
                    y: base_y - 0.5,
                },
                &sep,
                1.0,
                None,
            );
        }

        // ---- Microphone bar ----------------------------------------------------
        st.mic_mute_rect = RectF::new(12.0, mic_y + (MIC_H - 32.0) * 0.5, 32.0, 32.0);
        if is_hover(st.mic_mute_rect) || st.audio.mic_muted {
            let bg = if st.audio.mic_muted {
                st.tokens.danger.with_alpha(if is_hover(st.mic_mute_rect) {
                    0.28
                } else {
                    0.18
                })
            } else {
                hover_bg
            };
            draw_button_bg(&rt, st.mic_mute_rect, bg, true);
        }
        draw_glyph(
            &st.ctx.d2d_factory,
            &rt,
            RectF::new(
                st.mic_mute_rect.x + 8.0,
                st.mic_mute_rect.y + 8.0,
                16.0,
                16.0,
            ),
            if st.audio.mic_muted {
                GlyphKind::MicOff
            } else {
                GlyphKind::Mic
            },
            if st.audio.mic_muted {
                st.tokens.danger
            } else {
                st.tokens.success
            },
        );
        let mic_name = if st.audio.default_input_name.trim().is_empty() {
            "Microphone"
        } else {
            st.audio.default_input_name.as_str()
        };
        let mic_x = 52.0;
        let mic_w = sz.width - mic_x - 16.0;
        draw_text(
            &mut st.ctx,
            &rt,
            mic_name,
            RectF::new(mic_x + 4.0, mic_y + 3.0, mic_w - 48.0, 16.0),
            &font,
            11.0,
            TextWeight::SemiBold,
            TextAlign::Leading,
            fg,
        );
        let mic_lbl = if st.audio.mic_muted {
            "Muted".to_string()
        } else {
            format!("{}%", (st.audio.mic_volume * 100.0).round() as i32)
        };
        draw_text(
            &mut st.ctx,
            &rt,
            &mic_lbl,
            RectF::new(sz.width - 16.0 - 44.0, mic_y + 3.0, 44.0, 16.0),
            &font,
            10.5,
            TextWeight::SemiBold,
            TextAlign::Trailing,
            if st.audio.mic_muted {
                st.tokens.danger
            } else {
                fg2
            },
        );
        st.mic_slider_rect = RectF::new(mic_x, mic_y + 20.0, mic_w, 20.0);
        draw_slider(
            &rt,
            st.mic_slider_rect,
            if st.audio.mic_muted {
                0.0
            } else {
                st.audio.mic_volume
            },
            track,
            if st.audio.mic_muted {
                st.tokens.danger
            } else {
                st.tokens.success
            },
            thumb,
        );
    }

    // ---- Master row --------------------------------------------------------------
    st.mute_rect = RectF::new(10.0, base_y + (HEAD_H - 36.0) * 0.5, 36.0, 36.0);
    if is_hover(st.mute_rect) {
        draw_button_bg(&rt, st.mute_rect, hover_bg, true);
    }
    let vol = st.audio.master_volume;
    let glyph = if st.audio.master_muted || vol < 0.01 {
        GlyphKind::Muted
    } else if vol < 0.5 {
        GlyphKind::SpeakerLow
    } else {
        GlyphKind::Speaker
    };
    draw_glyph(
        &st.ctx.d2d_factory,
        &rt,
        RectF::new(st.mute_rect.x + 8.0, st.mute_rect.y + 8.0, 20.0, 20.0),
        glyph,
        if st.audio.master_muted {
            st.tokens.danger
        } else {
            fg
        },
    );
    let right_pad = if st.settings.volume_mixer_enabled {
        86.0
    } else {
        50.0
    };
    st.master_slider_rect = RectF::new(
        50.0,
        base_y + (HEAD_H - 22.0) * 0.5,
        (sz.width - 50.0 - right_pad).max(60.0),
        22.0,
    );
    draw_slider(
        &rt,
        st.master_slider_rect,
        if st.audio.master_muted { 0.0 } else { vol },
        track,
        st.tokens.accent,
        thumb,
    );
    draw_text(
        &mut st.ctx,
        &rt,
        &format!("{}", (vol * 100.0).round() as i32),
        RectF::new(st.master_slider_rect.right() + 4.0, base_y, 34.0, HEAD_H),
        &font,
        14.0,
        TextWeight::SemiBold,
        TextAlign::Center,
        fg,
    );
    if st.settings.volume_mixer_enabled {
        st.chevron_rect = RectF::new(sz.width - 44.0, base_y + (HEAD_H - 32.0) * 0.5, 32.0, 32.0);
        if is_hover(st.chevron_rect) || st.expanded {
            draw_button_bg(&rt, st.chevron_rect, hover_bg, false);
        }
        draw_glyph(
            &st.ctx.d2d_factory,
            &rt,
            RectF::new(st.chevron_rect.x + 8.0, st.chevron_rect.y + 8.0, 16.0, 16.0),
            if st.expanded {
                GlyphKind::ChevronDown
            } else {
                GlyphKind::ChevronUp
            },
            fg,
        );
    } else {
        st.chevron_rect = RectF::default();
    }

    // ---- Footer links --------------------------------------------------------------
    if expanded {
        let fy = sz.height - FOOT_H;
        let links = [
            ("Sound", "ms-settings:sound"),
            ("App mixer", "ms-settings:apps-volume"),
            ("Bluetooth", "ms-settings:bluetooth"),
        ];
        let mut x = 10.0;
        for (label, uri) in links {
            let w = st.ctx.measure_text(label, &font, 11.5, TextWeight::Normal) + 16.0;
            let r = RectF::new(x, fy + 4.0, w, FOOT_H - 8.0);
            if is_hover(r) {
                draw_button_bg(&rt, r, hover_bg, false);
            }
            draw_text(
                &mut st.ctx,
                &rt,
                label,
                r,
                &font,
                11.5,
                TextWeight::Normal,
                TextAlign::Center,
                st.tokens.accent,
            );
            st.link_rects.push((uri.to_string(), r));
            x += w + 4.0;
        }
    }

    let _ = rt.EndDraw(None, None);
}

/// Renders the expanded Audio / Bluetooth / Mic flyout directly to a PNG via Direct2D.
pub fn render_volume_flyout_png(
    out: &std::path::Path,
    audio: AudioSnapshot,
    wireless: Vec<WirelessDeviceBattery>,
    bt_devices: Vec<BtDevice>,
    settings: &AppSettings,
    tokens: &ThemeTokens,
    scale: f32,
) -> Result<(u32, u32), String> {
    let ctx = RenderContext::new().map_err(|e| format!("RenderContext: {e:?}"))?;
    let (audio_tx, _arx) = mpsc::channel();
    let (bt_tx, bt_rx) = mpsc::channel();
    let mut cfg = settings.clone();
    cfg.volume_mixer_enabled = true;
    cfg.menu_surface.opacity = if tokens.is_dark { 0.94 } else { 0.96 };
    let mut st = Box::new(VolumeState {
        hwnd: HWND::default(),
        audio,
        wireless,
        bt_devices,
        bt_expanded: false,
        bt_status: None,
        bt_busy: false,
        bt_tx,
        bt_rx,
        tokens: tokens.clone(),
        settings: cfg,
        target: None,
        ctx,
        audio_tx,
        expanded: true,
        expand_anim: TweenScalar::new(1.0),
        visible: true,
        hide_at: None,
        last_tick: Instant::now(),
        base_rect: RectF::new(0.0, 0.0, 356.0, HEAD_H),
        work_area_top: 0.0,
        anchored_top: false,
        last_anchor: None,
        mute_rect: RectF::default(),
        master_slider_rect: RectF::default(),
        mic_mute_rect: RectF::default(),
        mic_slider_rect: RectF::default(),
        chevron_rect: RectF::default(),
        session_rects: Vec::new(),
        dragging_pid: None,
        dragging_mic: false,
        hover: None,
        icons: IconCache::new(32),
        devices_open: false,
        device_header_rect: RectF::default(),
        device_rects: Vec::new(),
        bt_header_rect: RectF::default(),
        bt_refresh_rect: RectF::default(),
        bt_action_rects: Vec::new(),
        link_rects: Vec::new(),
    });
    let w = 356u32;
    let h = current_height(&st).ceil() as u32;
    st.base_rect = RectF::new(0.0, 0.0, w as f32, h as f32);
    st.target = st.ctx.create_wic_target(w, h, scale);
    unsafe {
        paint_volume(&mut st);
    }
    st.target
        .as_ref()
        .ok_or_else(|| "missing WIC target".to_string())?
        .save_wic_png(out)
}
