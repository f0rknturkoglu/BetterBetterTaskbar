use crate::config::FlyoutPosition;
use crate::layout::RectF;
use crate::platform::monitors::MonitorInfoData;
use crate::render::engine::{d2d_color, d2d_rect, RenderContext, TextAlign, TextWeight};
use crate::theme::ColorRgba;
use windows::core::HSTRING;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
use windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP;
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, GetWindowRect, LoadCursorW, RegisterClassExW,
    SetWindowPos, ShowWindow, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST, IDC_ARROW,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WNDCLASSEXW, WNDPROC, WS_EX_ACCEPTFILES,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_APP_STATE_UPDATED: u32 = 0x8000 + 1;
pub const WM_APP_TRAY_CALLBACK: u32 = 0x8000 + 2;
/// A new audio-visualizer frame is ready (repaint only; no full state refresh).
pub const WM_APP_VIZ_FRAME: u32 = 0x8000 + 3;
/// Sent by a second `--settings` launch to the running instance's controller window.
pub const WM_APP_OPEN_SETTINGS: u32 = 0x8000 + 4;

pub fn register_class(class_name: &str, wnd_proc: WNDPROC) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let name_h = HSTRING::from(class_name);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: wnd_proc,
            hInstance: hinst.into(),
            hIcon: crate::platform::app_icon::load_app_hicon(32),
            hIconSm: crate::platform::app_icon::load_app_hicon(16),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH(std::ptr::null_mut()),
            lpszClassName: windows::core::PCWSTR(name_h.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
}

pub fn create_popup_window(
    class_name: &str,
    title: &str,
    rect: RectF,
    no_activate: bool,
    accept_files: bool,
    user_data: isize,
) -> Option<HWND> {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_h = HSTRING::from(class_name);
        let title_h = HSTRING::from(title);
        let mut ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        if no_activate {
            ex |= WS_EX_NOACTIVATE;
        }
        if accept_files {
            ex |= WS_EX_ACCEPTFILES;
        }
        let hwnd = CreateWindowExW(
            ex,
            &class_h,
            &title_h,
            WS_POPUP,
            rect.x.round() as i32,
            rect.y.round() as i32,
            rect.width.round().max(1.0) as i32,
            rect.height.round().max(1.0) as i32,
            None,
            None,
            hinst,
            Some(user_data as *const core::ffi::c_void),
        )
        .ok()?;
        if hwnd.0.is_null() {
            None
        } else {
            Some(hwnd)
        }
    }
}

pub fn show_window_topmost(hwnd: HWND, rect: RectF, activate: bool) {
    unsafe {
        let flags = if activate {
            SWP_SHOWWINDOW
        } else {
            SWP_NOACTIVATE | SWP_SHOWWINDOW
        };
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            rect.x.round() as i32,
            rect.y.round() as i32,
            rect.width.round().max(1.0) as i32,
            rect.height.round().max(1.0) as i32,
            flags,
        );
    }
}

/// Brings a window to the foreground *with keyboard focus*.
///
/// Windows refuses `SetForegroundWindow` from a process that does not own the current
/// foreground window (our hotkeys arrive through a low-level hook, so the keystroke
/// still belongs to the app underneath). Temporarily attaching to the foreground
/// thread's input queue makes the request legitimate; without this the launcher opened
/// visibly but typed text went to whatever app was focused before.
pub fn force_foreground(hwnd: HWND) {
    use windows::Win32::System::Threading::AttachThreadInput;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
    };
    unsafe {
        let fg = GetForegroundWindow();
        let me = GetCurrentThreadId();
        let fg_tid = if fg.0.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, None)
        };
        let attached = fg_tid != 0 && fg_tid != me && AttachThreadInput(me, fg_tid, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
        if attached {
            let _ = AttachThreadInput(me, fg_tid, false);
        }
    }
}

// ------------------------------------------------------------------------ app wake --
//
// UI windows and background threads queue actions on channels; the controller only
// drains them when its window gets WM_APP_STATE_UPDATED. Without a wake, a hotkey or a
// window-tracker event waited for the next 1 s tick.

static WAKE_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// Set while a wake message is in the queue (cleared by the controller).
pub static WAKE_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_wake_target(hwnd: HWND) {
    WAKE_HWND.store(hwnd.0 as isize, std::sync::atomic::Ordering::SeqCst);
}

/// Asks the controller to process queued events now (coalesced; callable from any thread).
pub fn wake_app() {
    use std::sync::atomic::Ordering;
    let h = WAKE_HWND.load(Ordering::SeqCst);
    if h != 0 && !WAKE_PENDING.swap(true, Ordering::AcqRel) {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                HWND(h as *mut core::ffi::c_void),
                WM_APP_STATE_UPDATED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

// ---------------------------------------------------------------- popup transitions --
//
// Short fade + slide for transient popups (Up Next, lock keys, notices). The window is
// made layered once and its constant alpha is stepped from a timer callback that only
// runs while a transition is in flight, so an idle popup costs nothing.

struct Fade {
    start: std::time::Instant,
    dur_ms: f32,
    from: f32,
    to: f32,
    hide_at_end: bool,
    /// Resting position (physical px); the slide offset is added to its y.
    x: i32,
    y: i32,
    dy: f32,
}

static FADES: std::sync::Mutex<Vec<(isize, Fade)>> = std::sync::Mutex::new(Vec::new());
static ALPHAS: std::sync::Mutex<Vec<(isize, f32)>> = std::sync::Mutex::new(Vec::new());
const FADE_TIMER_ID: usize = 0x7A01;

fn current_alpha(hwnd: HWND) -> f32 {
    ALPHAS
        .lock()
        .ok()
        .and_then(|v| {
            v.iter()
                .find(|(h, _)| *h == hwnd.0 as isize)
                .map(|(_, a)| *a)
        })
        .unwrap_or(1.0)
}

unsafe fn set_alpha(hwnd: HWND, a: f32) {
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE, LWA_ALPHA,
        WS_EX_LAYERED,
    };
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if ex & WS_EX_LAYERED.0 as isize == 0 {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
    }
    let a = a.clamp(0.0, 1.0);
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (a * 255.0).round() as u8, LWA_ALPHA);
    if let Ok(mut v) = ALPHAS.lock() {
        if let Some(e) = v.iter_mut().find(|(h, _)| *h == hwnd.0 as isize) {
            e.1 = a;
        } else {
            v.push((hwnd.0 as isize, a));
        }
    }
}

unsafe extern "system" fn fade_tick(hwnd: HWND, _msg: u32, id: usize, _time: u32) {
    use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SWP_NOSIZE, SWP_NOZORDER};
    let step = {
        let Ok(v) = FADES.lock() else { return };
        v.iter().find(|(h, _)| *h == hwnd.0 as isize).map(|(_, f)| {
            let t = (f.start.elapsed().as_secs_f32() * 1000.0 / f.dur_ms).min(1.0);
            let e = 1.0 - (1.0 - t).powi(3); // ease-out cubic
            (
                f.from + (f.to - f.from) * e,
                t >= 1.0,
                f.hide_at_end,
                f.x,
                f.y,
                f.dy,
            )
        })
    };
    let Some((a, done, hide_at_end, x, y, dy)) = step else {
        let _ = KillTimer(hwnd, id);
        return;
    };
    set_alpha(hwnd, a);
    let off = (dy * (1.0 - a)).round() as i32;
    let _ = SetWindowPos(
        hwnd,
        None,
        x,
        y + off,
        0,
        0,
        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
    );
    if done {
        let _ = KillTimer(hwnd, id);
        if let Ok(mut v) = FADES.lock() {
            v.retain(|(h, _)| *h != hwnd.0 as isize);
        }
        if hide_at_end {
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

unsafe fn start_fade(hwnd: HWND, f: Fade) {
    use windows::Win32::UI::WindowsAndMessaging::SetTimer;
    if let Ok(mut v) = FADES.lock() {
        v.retain(|(h, _)| *h != hwnd.0 as isize);
        v.push((hwnd.0 as isize, f));
    }
    SetTimer(hwnd, FADE_TIMER_ID, 8, Some(fade_tick));
}

fn is_fading_out(hwnd: HWND) -> bool {
    FADES.lock().ok().is_some_and(|v| {
        v.iter()
            .any(|(h, f)| *h == hwnd.0 as isize && f.hide_at_end)
    })
}

/// Shows a popup with a quick fade-in and an 8px rise. Re-showing a popup that is
/// already up just moves it (no flicker); one that is fading out turns around smoothly.
pub fn show_window_animated(hwnd: HWND, rect: RectF, activate: bool) {
    show_window_animated_dir(hwnd, rect, activate, 8.0, 140.0);
}

/// [`show_window_animated`] with an explicit slide (`dy` physical px; negative = the
/// popup drops in from above, for top-edge docks) and duration.
pub fn show_window_animated_dir(hwnd: HWND, rect: RectF, activate: bool, dy: f32, dur_ms: f32) {
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
        let visible = IsWindowVisible(hwnd).as_bool();
        if visible && !is_fading_out(hwnd) {
            if let Ok(mut v) = FADES.lock() {
                v.retain(|(h, _)| *h != hwnd.0 as isize);
            }
            set_alpha(hwnd, 1.0);
            show_window_topmost(hwnd, rect, activate);
            return;
        }
        let from = if visible { current_alpha(hwnd) } else { 0.0 };
        set_alpha(hwnd, from);
        let off = (dy * (1.0 - from)).round();
        show_window_topmost(
            hwnd,
            RectF::new(rect.x, rect.y + off, rect.width, rect.height),
            activate,
        );
        start_fade(
            hwnd,
            Fade {
                start: std::time::Instant::now(),
                dur_ms,
                from,
                to: 1.0,
                hide_at_end: false,
                x: rect.x.round() as i32,
                y: rect.y.round() as i32,
                dy,
            },
        );
    }
}

/// Fades a popup out (and lets it sink 6px) before hiding it.
pub fn hide_window_animated(hwnd: HWND) {
    hide_window_animated_dir(hwnd, 6.0);
}

/// [`hide_window_animated`] sliding `dy` physical px (negative = upward).
pub fn hide_window_animated_dir(hwnd: HWND, dy: f32) {
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
        if !IsWindowVisible(hwnd).as_bool() || is_fading_out(hwnd) {
            return;
        }
        let mut rc = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rc);
        start_fade(
            hwnd,
            Fade {
                start: std::time::Instant::now(),
                dur_ms: 110.0,
                from: current_alpha(hwnd),
                to: 0.0,
                hide_at_end: true,
                x: rc.left,
                y: rc.top,
                dy,
            },
        );
    }
}

pub fn hide_window(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn is_cursor_over_hwnd(hwnd: HWND) -> bool {
    unsafe {
        let mut pt = POINT::default();
        let mut rc = RECT::default();
        if GetCursorPos(&mut pt).is_ok() && GetWindowRect(hwnd, &mut rc).is_ok() {
            return pt.x >= rc.left && pt.x <= rc.right && pt.y >= rc.top && pt.y <= rc.bottom;
        }
    }
    false
}

pub use crate::render::engine::window_scale;

/// DPI scale of the monitor under a screen point (physical pixels).
pub fn scale_at_point(x: f32, y: f32) -> f32 {
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let mon = MonitorFromPoint(
            POINT {
                x: x as i32,
                y: y as i32,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let (mut dx, mut dy) = (96u32, 96u32);
        if let Some(d) = crate::platform::monitors::dpi_override() {
            return d as f32 / 96.0;
        }
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0 {
            dx as f32 / 96.0
        } else {
            1.0
        }
    }
}

/// Places a flyout. `w`/`h`/`margin` are DIPs; the returned rect is in physical pixels
/// (ready for SetWindowPos) and accounts for the monitor's DPI scale.
pub fn compute_flyout_rect(
    pos: FlyoutPosition,
    mon: &MonitorInfoData,
    w: f32,
    h: f32,
    margin: f32,
    above_rect: Option<RectF>,
) -> RectF {
    let s = mon.scale_factor();
    let (w, h, margin) = (w * s, h * s, margin * s);
    if let Some(ref_rc) = above_rect {
        let y = if pos.is_top() {
            ref_rc.bottom() + 8.0 * s
        } else {
            ref_rc.y - h - 8.0 * s
        };
        return RectF::new(ref_rc.x, y, w, h);
    }
    let b = mon.work_area;
    let x = match pos {
        FlyoutPosition::BottomLeft | FlyoutPosition::TopLeft => b.x + margin,
        FlyoutPosition::BottomCenter | FlyoutPosition::TopCenter => b.x + (b.width - w) * 0.5,
        FlyoutPosition::BottomRight | FlyoutPosition::TopRight => b.right() - w - margin,
    };
    let y = if pos.is_top() {
        b.y + margin
    } else {
        b.bottom() - h - margin
    };
    RectF::new(x.round(), y.round(), w, h)
}

/// Places a flyout next to the dock item it belongs to: centred on the item and
/// pushed off the dock edge, clamped so it never leaves the monitor.
/// Resolves the edge of the bar that owns `anchor`.
/// When a secondary Top Status Bar sits near the top of a monitor while the primary dock sits
/// at the bottom (or left/right), `anchor` is pinned to the top edge rather than `settings.edge`.
pub fn effective_anchor_edge(
    anchor: RectF,
    monitors: &[MonitorInfoData],
    edge: crate::config::DockEdge,
) -> crate::config::DockEdge {
    use crate::config::DockEdge;
    if edge == DockEdge::Top {
        return DockEdge::Top;
    }
    let cx = anchor.x + anchor.width * 0.5;
    let cy = anchor.y + anchor.height * 0.5;
    let sc = scale_at_point(cx, cy);
    let b = monitors
        .iter()
        .find(|m| m.bounds.contains(cx, cy))
        .or_else(|| monitors.first())
        .map(|m| m.bounds)
        .unwrap_or(RectF::new(0.0, 0.0, 1920.0, 1080.0));
    if (anchor.y - b.y) <= 72.0 * sc
        && anchor.height <= 80.0 * sc
        && (anchor.bottom() - b.y) < (b.bottom() - anchor.y)
    {
        DockEdge::Top
    } else {
        edge
    }
}

pub fn anchor_flyout_rect(
    anchor: RectF,
    monitors: &[MonitorInfoData],
    edge: crate::config::DockEdge,
    w: f32,
    h: f32,
) -> RectF {
    use crate::config::DockEdge;
    let eff = effective_anchor_edge(anchor, monitors, edge);
    let cx = anchor.x + anchor.width * 0.5;
    let cy = anchor.y + anchor.height * 0.5;
    let sc = scale_at_point(cx, cy);
    let (w, h) = (w * sc, h * sc);
    let b = monitors
        .iter()
        .find(|m| m.bounds.contains(cx, cy))
        .or_else(|| monitors.first())
        .map(|m| m.bounds)
        .unwrap_or(RectF::new(0.0, 0.0, 1920.0, 1080.0));
    let gap = if eff == DockEdge::Top {
        8.0 * sc
    } else {
        10.0 * sc
    };
    let margin = 8.0 * sc;
    let clamp_x = |x: f32| x.clamp(b.x + margin, (b.right() - w - margin).max(b.x + margin));
    let clamp_y = |y: f32| y.clamp(b.y + margin, (b.bottom() - h - margin).max(b.y + margin));
    let (x, y) = match eff {
        DockEdge::Bottom => {
            let pref_y = anchor.y - h - gap;
            let y = if pref_y < b.y + margin && anchor.bottom() + gap + h <= b.bottom() - margin {
                anchor.bottom() + gap
            } else {
                clamp_y(pref_y)
            };
            (clamp_x(cx - w * 0.5), y)
        }
        DockEdge::Top => {
            let min_y = anchor.bottom() + gap;
            let max_y = (b.bottom() - h - margin).max(min_y);
            (clamp_x(cx - w * 0.5), min_y.min(max_y))
        }
        DockEdge::Left => (clamp_x(anchor.right() + gap), clamp_y(cy - h * 0.5)),
        DockEdge::Right => (clamp_x(anchor.x - w - gap), clamp_y(cy - h * 0.5)),
    };
    RectF::new(x.round(), y.round(), w, h)
}

/// # Safety
/// `rt` must be a valid Direct2D render target on the UI thread.
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_text(
    ctx: &mut RenderContext,
    rt: &ID2D1RenderTarget,
    text: &str,
    rect: RectF,
    font: &str,
    size: f32,
    weight: TextWeight,
    align: TextAlign,
    color: ColorRgba,
) {
    if text.is_empty() || rect.width <= 1.0 || rect.height <= 1.0 {
        return;
    }
    let Some(fmt) = ctx.text_format(font, size, weight, align).cloned() else {
        return;
    };
    let Ok(brush) = rt.CreateSolidColorBrush(&d2d_color(color), None) else {
        return;
    };
    let wide: Vec<u16> = text.encode_utf16().collect();
    rt.DrawText(
        &wide,
        &fmt,
        &d2d_rect(rect.x, rect.y, rect.width, rect.height),
        &brush,
        D2D1_DRAW_TEXT_OPTIONS_CLIP,
        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
    );
}

pub fn default_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

// ------------------------------------------------------------------- light dismiss --
//
// Popups (widget popovers, tray, stacks, media / volume flyouts) close when the user
// clicks anywhere outside them, like Windows flyouts. Focus loss alone is not enough:
// our dock never takes focus, and a popup that failed to grab focus never loses it.
// A low-level mouse hook on its own thread is installed only while a popup is open;
// on a button press outside every registered popup (and outside the popup's own
// anchor, whose click the dock already treats as a toggle) it posts
// `WM_APP_LIGHT_DISMISS` to the popup.

/// Posted to a popup that should close because the user clicked elsewhere.
pub const WM_APP_LIGHT_DISMISS: u32 = 0x8000 + 93;
const WM_APP_LD_RECONFIG: u32 = 0x8000 + 94;

struct DismissEntry {
    hwnd: isize,
    /// Physical-pixel rect whose clicks do not dismiss (the opening dock slot).
    exclude: Option<RectF>,
}

static LD_ENTRIES: std::sync::Mutex<Vec<DismissEntry>> = std::sync::Mutex::new(Vec::new());
static LD_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static LD_ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn ld_thread() -> u32 {
    use std::sync::atomic::Ordering;
    let tid = LD_THREAD.load(Ordering::SeqCst);
    if tid != 0 {
        return tid;
    }
    let (tx, rx) = std::sync::mpsc::channel::<u32>();
    let _ = std::thread::Builder::new()
        .name("bt-lightdismiss".into())
        .spawn(move || unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{
                DispatchMessageW, GetMessageW, PeekMessageW, SetWindowsHookExW,
                UnhookWindowsHookEx, HHOOK, MSG, PM_NOREMOVE, WH_MOUSE_LL,
            };
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // create the queue
            let _ = tx.send(windows::Win32::System::Threading::GetCurrentThreadId());
            let mut hook = HHOOK::default();
            loop {
                let want = LD_ARMED.load(Ordering::SeqCst);
                if want && hook.0.is_null() {
                    hook = SetWindowsHookExW(WH_MOUSE_LL, Some(ld_mouse_proc), None, 0)
                        .unwrap_or_default();
                } else if !want && !hook.0.is_null() {
                    let _ = UnhookWindowsHookEx(hook);
                    hook = HHOOK::default();
                }
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    break;
                }
                if msg.message != WM_APP_LD_RECONFIG {
                    DispatchMessageW(&msg);
                }
            }
            if !hook.0.is_null() {
                let _ = UnhookWindowsHookEx(hook);
            }
        });
    let tid = rx.recv().unwrap_or(0);
    LD_THREAD.store(tid, Ordering::SeqCst);
    tid
}

fn ld_rearm() {
    use std::sync::atomic::Ordering;
    let want = LD_ENTRIES.lock().map(|v| !v.is_empty()).unwrap_or(false);
    if LD_ARMED.swap(want, Ordering::SeqCst) != want {
        let tid = ld_thread();
        if tid != 0 {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    tid,
                    WM_APP_LD_RECONFIG,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

/// Close `hwnd` (via `WM_APP_LIGHT_DISMISS`) on the next click outside it. `exclude`
/// is a physical-pixel rect (usually the dock slot that opened it) that does not count.
pub fn light_dismiss_watch(hwnd: HWND, exclude: Option<RectF>) {
    if let Ok(mut v) = LD_ENTRIES.lock() {
        v.retain(|e| e.hwnd != hwnd.0 as isize);
        v.push(DismissEntry {
            hwnd: hwnd.0 as isize,
            exclude,
        });
    }
    ld_rearm();
}

/// Stop watching `hwnd` (it was closed some other way).
pub fn light_dismiss_unwatch(hwnd: HWND) {
    if let Ok(mut v) = LD_ENTRIES.lock() {
        v.retain(|e| e.hwnd != hwnd.0 as isize);
    }
    ld_rearm();
}

unsafe extern "system" fn ld_mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, IsWindowVisible, PostMessageW, MSLLHOOKSTRUCT, WM_LBUTTONDOWN,
        WM_MBUTTONDOWN, WM_RBUTTONDOWN,
    };
    let m = wparam.0 as u32;
    if code >= 0 && (m == WM_LBUTTONDOWN || m == WM_RBUTTONDOWN || m == WM_MBUTTONDOWN) {
        let pt = (*(lparam.0 as *const MSLLHOOKSTRUCT)).pt;
        let (x, y) = (pt.x as f32, pt.y as f32);
        let mut changed = false;
        if let Ok(mut v) = LD_ENTRIES.lock() {
            // A click inside any open popup (e.g. a popover over a flyout) keeps all.
            let inside_any = v.iter().any(|e| {
                let h = HWND(e.hwnd as *mut core::ffi::c_void);
                let mut rc = RECT::default();
                IsWindowVisible(h).as_bool()
                    && GetWindowRect(h, &mut rc).is_ok()
                    && pt.x >= rc.left
                    && pt.x < rc.right
                    && pt.y >= rc.top
                    && pt.y < rc.bottom
            });
            v.retain(|e| {
                let h = HWND(e.hwnd as *mut core::ffi::c_void);
                if !IsWindowVisible(h).as_bool() {
                    changed = true;
                    return false; // closed some other way: forget it
                }
                if inside_any || e.exclude.is_some_and(|r| r.contains(x, y)) {
                    return true;
                }
                let _ = PostMessageW(h, WM_APP_LIGHT_DISMISS, WPARAM(0), LPARAM(0));
                changed = true;
                false
            });
        }
        if changed {
            // Re-arming from inside the hook is fine: it only posts a message.
            ld_rearm();
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}
