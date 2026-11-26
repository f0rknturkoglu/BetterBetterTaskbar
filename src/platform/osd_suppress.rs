use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GetWindowLongW, SetWindowLongW, ShowWindow, GWL_EXSTYLE, SW_HIDE,
    SW_SHOWNOACTIVATE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
};

static NATIVE_OSD_HWND: AtomicIsize = AtomicIsize::new(0);
static NATIVE_OSD_ORIG_EXSTYLE: AtomicIsize = AtomicIsize::new(0);

/// Suppresses the native Windows Volume OSD window cleanly and allows guaranteed restoration.
pub fn hide_native_volume_osd() {
    unsafe {
        let mut target = HWND(NATIVE_OSD_HWND.load(Ordering::SeqCst) as *mut core::ffi::c_void);
        if target.0.is_null() {
            target = find_native_volume_osd_hwnd().unwrap_or_default();
            if !target.0.is_null() {
                NATIVE_OSD_HWND.store(target.0 as isize, Ordering::SeqCst);
                let orig = GetWindowLongW(target, GWL_EXSTYLE);
                NATIVE_OSD_ORIG_EXSTYLE.store(orig as isize, Ordering::SeqCst);
            }
        }
        if !target.0.is_null() {
            let orig = NATIVE_OSD_ORIG_EXSTYLE.load(Ordering::SeqCst) as i32;
            SetWindowLongW(
                target,
                GWL_EXSTYLE,
                orig | (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) as i32,
            );
            let _ = ShowWindow(target, SW_HIDE);
        }
    }
}

pub fn show_native_volume_osd() {
    unsafe {
        let raw = NATIVE_OSD_HWND.swap(0, Ordering::SeqCst);
        if raw != 0 {
            let target = HWND(raw as *mut core::ffi::c_void);
            let orig = NATIVE_OSD_ORIG_EXSTYLE.load(Ordering::SeqCst) as i32;
            SetWindowLongW(target, GWL_EXSTYLE, orig);
            let _ = ShowWindow(target, SW_SHOWNOACTIVATE);
        }
    }
}

unsafe fn find_native_volume_osd_hwnd() -> Option<HWND> {
    let mut found: HWND = HWND::default();

    unsafe extern "system" fn enum_hosts(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let mut cls = [0u16; 64];
        let len = windows::Win32::UI::WindowsAndMessaging::GetClassNameW(hwnd, &mut cls);
        if len > 0 && String::from_utf16_lossy(&cls[..len as usize]) == "NativeHWNDHost" {
            let child = FindWindowExW(hwnd, None, w!("DirectUIHWND"), None).unwrap_or_default();
            if !child.0.is_null() {
                let ptr = lparam.0 as *mut HWND;
                *ptr = hwnd;
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    let _ = EnumWindows(Some(enum_hosts), LPARAM(&mut found as *mut HWND as isize));
    if found.0.is_null() {
        None
    } else {
        Some(found)
    }
}
