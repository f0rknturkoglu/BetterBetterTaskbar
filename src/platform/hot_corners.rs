//! Screen hot corners.
//!
//! A low-level mouse hook on its own thread watches for the pointer resting in a
//! *hard* screen corner (one the cursor cannot move past, i.e. not shared with a
//! neighbouring monitor). It is event-driven: no polling, and the hook is only
//! installed while at least one corner has an action, so an idle desktop costs nothing.
//! The hook itself only compares a few integers; the action runs on the UI thread.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetCursorPos, GetMessageW, KillTimer, PeekMessageW,
    PostThreadMessageW, SetTimer, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HHOOK,
    MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, WH_MOUSE_LL, WM_APP, WM_MOUSEMOVE, WM_QUIT, WM_TIMER,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    fn bit(self) -> u8 {
        match self {
            Corner::TopLeft => 1,
            Corner::TopRight => 2,
            Corner::BottomLeft => 4,
            Corner::BottomRight => 8,
        }
    }
}

/// How close (physical px) the pointer must be to the exact corner pixel.
const ZONE: i32 = 3;
/// The pointer must leave this far before the same corner can fire again.
const REARM: i32 = 40;
/// Resting time before the action fires (filters fly-by flicks toward a close button).
const DWELL_MS: u32 = 220;
const WM_APP_RECONFIG: u32 = WM_APP + 71;

struct HardCorner {
    corner: Corner,
    x: i32,
    y: i32,
    /// Outward direction of the corner (-1 / +1 per axis).
    dx: i32,
    dy: i32,
}

#[derive(Default)]
struct Tracking {
    /// Corner being rested in: (index into CORNERS, already fired).
    current: Option<(usize, bool)>,
    timer: usize,
}

static ARMED: AtomicBool = AtomicBool::new(false);
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
static CORNERS: Mutex<Vec<HardCorner>> = Mutex::new(Vec::new());
static TRACK: Mutex<Tracking> = Mutex::new(Tracking {
    current: None,
    timer: 0,
});
static SENDER: Mutex<Option<Sender<Corner>>> = Mutex::new(None);

pub struct HotCornerWorker {
    thread_id: u32,
}

impl HotCornerWorker {
    pub fn start(tx: Sender<Corner>) -> Self {
        if let Ok(mut s) = SENDER.lock() {
            *s = Some(tx);
        }
        let (tid_tx, tid_rx) = std::sync::mpsc::channel::<u32>();
        std::thread::Builder::new()
            .name("bt-hotcorners".into())
            .spawn(move || unsafe {
                let tid = windows::Win32::System::Threading::GetCurrentThreadId();
                // Create the message queue before anyone can post to this thread
                // (PostThreadMessage to a thread without a queue is silently dropped).
                let mut probe = MSG::default();
                let _ = PeekMessageW(&mut probe, None, 0, 0, PM_NOREMOVE);
                THREAD_ID.store(tid, Ordering::SeqCst);
                let _ = tid_tx.send(tid);
                let mut hook = HHOOK::default();
                // configure() may already have armed us before the queue existed.
                if ARMED.load(Ordering::SeqCst) {
                    hook = SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse_proc), None, 0)
                        .unwrap_or_default();
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    match msg.message {
                        WM_APP_RECONFIG => {
                            let want = ARMED.load(Ordering::SeqCst);
                            if want && hook.0.is_null() {
                                hook = SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse_proc), None, 0)
                                    .unwrap_or_default();
                            } else if !want && !hook.0.is_null() {
                                let _ = UnhookWindowsHookEx(hook);
                                hook = HHOOK::default();
                                reset_tracking();
                            }
                        }
                        WM_TIMER => on_dwell_elapsed(),
                        _ => {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }
                if !hook.0.is_null() {
                    let _ = UnhookWindowsHookEx(hook);
                }
            })
            .ok();
        let thread_id = tid_rx.recv().unwrap_or(0);
        Self { thread_id }
    }

    /// Arms the corners that have an action. `monitors` are physical-pixel bounds.
    /// `mask` uses one bit per [`Corner`]; 0 removes the hook entirely.
    pub fn configure(&self, monitors: &[crate::layout::RectF], mask: u8) {
        let mut list = Vec::new();
        if mask != 0 {
            let inside = |x: i32, y: i32| {
                monitors.iter().any(|m| {
                    x >= m.x.round() as i32
                        && x < m.right().round() as i32
                        && y >= m.y.round() as i32
                        && y < m.bottom().round() as i32
                })
            };
            for m in monitors {
                let (l, t) = (m.x.round() as i32, m.y.round() as i32);
                let (r, b) = (m.right().round() as i32 - 1, m.bottom().round() as i32 - 1);
                // A corner is "hard" when the cursor cannot slide past it onto another
                // display in either outward direction.
                for (corner, x, y, dx, dy) in [
                    (Corner::TopLeft, l, t, -1, -1),
                    (Corner::TopRight, r, t, 1, -1),
                    (Corner::BottomLeft, l, b, -1, 1),
                    (Corner::BottomRight, r, b, 1, 1),
                ] {
                    if mask & corner.bit() != 0 && !inside(x + dx, y) && !inside(x, y + dy) {
                        list.push(HardCorner {
                            corner,
                            x,
                            y,
                            dx,
                            dy,
                        });
                    }
                }
            }
        }
        let armed = !list.is_empty();
        if let Ok(mut c) = CORNERS.lock() {
            *c = list;
        }
        let was = ARMED.swap(armed, Ordering::SeqCst);
        if was != armed && self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_APP_RECONFIG, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for HotCornerWorker {
    fn drop(&mut self) {
        if self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn reset_tracking() {
    if let Ok(mut t) = TRACK.lock() {
        if t.timer != 0 {
            unsafe {
                let _ = KillTimer(None, t.timer);
            }
        }
        *t = Tracking::default();
    }
}

/// Index of the hard corner whose zone contains `pt`, and the distance to the nearest
/// tracked corner (for re-arming).
fn locate(pt: POINT) -> (Option<usize>, i32) {
    let Ok(c) = CORNERS.lock() else {
        return (None, i32::MAX);
    };
    let mut nearest = i32::MAX;
    let mut hit = None;
    for (i, hc) in c.iter().enumerate() {
        // Distance *inward* from the corner on each axis. Low-level hooks see the
        // position before the cursor is clamped, so pushing into a corner reports
        // points beyond it (negative inward distance): those count as in the zone.
        let ix = (hc.x - pt.x) * hc.dx;
        let iy = (hc.y - pt.y) * hc.dy;
        let d = ix.max(iy).max(0);
        nearest = nearest.min(d);
        if ix <= ZONE && iy <= ZONE {
            hit = Some(i);
        }
    }
    (hit, nearest)
}

unsafe extern "system" fn ll_mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && wparam.0 as u32 == WM_MOUSEMOVE && ARMED.load(Ordering::Relaxed) {
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        let (hit, nearest) = locate(info.pt);
        if let Ok(mut t) = TRACK.lock() {
            match (hit, t.current) {
                (Some(i), Some((cur, _))) if cur == i => {}
                (Some(i), _) => {
                    if t.timer != 0 {
                        let _ = KillTimer(None, t.timer);
                    }
                    t.current = Some((i, false));
                    t.timer = SetTimer(None, 0, DWELL_MS, None);
                }
                (None, Some(_)) if nearest > REARM => {
                    if t.timer != 0 {
                        let _ = KillTimer(None, t.timer);
                    }
                    *t = Tracking::default();
                }
                _ => {}
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

fn button_down() -> bool {
    unsafe {
        [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
            .iter()
            .any(|vk| (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0)
    }
}

fn on_dwell_elapsed() {
    let fire = {
        let Ok(mut t) = TRACK.lock() else { return };
        if t.timer != 0 {
            unsafe {
                let _ = KillTimer(None, t.timer);
            }
            t.timer = 0;
        }
        let Some((idx, fired)) = t.current else {
            return;
        };
        if fired {
            return;
        }
        // Still resting there, and not in the middle of a drag (window snapping).
        let mut pt = POINT::default();
        let still = unsafe { GetCursorPos(&mut pt).is_ok() } && locate(pt).0 == Some(idx);
        if !still {
            t.current = None;
            return;
        }
        if button_down() {
            // Dragging into the corner (window snap, selection): check again shortly.
            t.timer = unsafe { SetTimer(None, 0, DWELL_MS, None) };
            return;
        }
        t.current = Some((idx, true));
        CORNERS
            .lock()
            .ok()
            .and_then(|c| c.get(idx).map(|hc| hc.corner))
    };
    if let Some(corner) = fire {
        if let Ok(s) = SENDER.lock() {
            if let Some(tx) = s.as_ref() {
                let _ = tx.send(corner);
            }
        }
        crate::ui::window_base::wake_app();
    }
}
