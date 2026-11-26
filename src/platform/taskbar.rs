use crate::config::DockEdge;
use crate::layout::RectF;
use crate::platform::recovery::{
    restore_native_taskbars, spawn_watchdog_process, taskbar_journal_path,
    write_taskbar_journal_to, ABS_AUTOHIDE,
};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETSTATE, ABM_NEW, ABM_QUERYPOS,
    ABM_REMOVE, ABM_SETPOS, ABM_SETSTATE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, IsWindowVisible, ShowWindow, SW_HIDE,
};

static NATIVE_TASKBAR_HIDDEN: AtomicBool = AtomicBool::new(false);

pub struct TaskbarReplacementSession;

impl TaskbarReplacementSession {
    /// Safely journals the native Windows taskbar state, spawns the detached watchdog, and hides Explorer taskbars.
    pub fn begin(auto_restart: bool) {
        if NATIVE_TASKBAR_HIDDEN.swap(true, Ordering::SeqCst) {
            return;
        }
        unsafe {
            let primary = FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default();
            if primary.0.is_null() {
                NATIVE_TASKBAR_HIDDEN.store(false, Ordering::SeqCst);
                return;
            }

            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: primary,
                ..Default::default()
            };
            let current_state = SHAppBarMessage(ABM_GETSTATE, &mut abd) as u32;
            let _ = write_taskbar_journal_to(&taskbar_journal_path(), current_state);
            spawn_watchdog_process(auto_restart);

            Self::hide_native_windows(primary);
        }
    }

    /// Re-hides Explorer taskbars if Explorer restarted or popped back above BetterTaskbar.
    pub fn enforce_hidden() {
        if !NATIVE_TASKBAR_HIDDEN.load(Ordering::SeqCst) {
            return;
        }
        unsafe {
            let primary = FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default();
            if !primary.0.is_null() && IsWindowVisible(primary).as_bool() {
                Self::hide_native_windows(primary);
            }
        }
    }

    unsafe fn hide_native_windows(primary: HWND) {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: primary,
            lParam: LPARAM(ABS_AUTOHIDE as isize),
            ..Default::default()
        };
        SHAppBarMessage(ABM_SETSTATE, &mut abd);
        let _ = ShowWindow(primary, SW_HIDE);

        unsafe extern "system" fn hide_secondary(hwnd: HWND, _: LPARAM) -> BOOL {
            let mut cls = [0u16; 64];
            let len = GetClassNameW(hwnd, &mut cls);
            if len > 0 && String::from_utf16_lossy(&cls[..len as usize]) == "Shell_SecondaryTrayWnd"
            {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            BOOL(1)
        }
        let _ = EnumWindows(Some(hide_secondary), LPARAM(0));
    }

    pub fn end() {
        if !NATIVE_TASKBAR_HIDDEN.swap(false, Ordering::SeqCst) {
            return;
        }
        restore_native_taskbars();
    }

    pub fn is_hidden() -> bool {
        NATIVE_TASKBAR_HIDDEN.load(Ordering::SeqCst)
    }
}

pub struct AppBarRegistration {
    hwnd: HWND,
    registered: bool,
}

impl AppBarRegistration {
    pub fn new(hwnd: HWND) -> Self {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: 0x0400 + 42,
            ..Default::default()
        };
        let ok = unsafe { SHAppBarMessage(ABM_NEW, &mut abd) } != 0;
        Self {
            hwnd,
            registered: ok,
        }
    }

    pub fn set_position(&self, edge: DockEdge, rect: RectF) {
        if !self.registered {
            return;
        }
        let u_edge = match edge {
            DockEdge::Bottom => ABE_BOTTOM,
            DockEdge::Top => ABE_TOP,
            DockEdge::Left => ABE_LEFT,
            DockEdge::Right => ABE_RIGHT,
        };
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uEdge: u_edge,
            rc: RECT {
                left: rect.x.round() as i32,
                top: rect.y.round() as i32,
                right: rect.right().round() as i32,
                bottom: rect.bottom().round() as i32,
            },
            ..Default::default()
        };
        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            SHAppBarMessage(ABM_SETPOS, &mut abd);
        }
    }
}

impl Drop for AppBarRegistration {
    fn drop(&mut self) {
        if self.registered {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                ..Default::default()
            };
            unsafe {
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
            self.registered = false;
        }
    }
}
