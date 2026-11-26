use crate::platform::windows::query_process_path;
use std::path::Path;
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, FindWindowExW, FindWindowW, GetWindowTextW, GetWindowThreadProcessId,
    PostMessageW, ShowWindow, SW_RESTORE, WM_LBUTTONUP, WM_RBUTTONUP,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayAppItem {
    pub id: String,
    pub title: String,
    pub exe_path: String,
    pub exe_name: String,
    pub pid: u32,
    pub hwnd_raw: usize,
}

/// Discovers background/tray-resident processes & Explorer tray notify windows safely without DLL injection.
pub fn discover_tray_apps(own_pid: u32) -> Vec<TrayAppItem> {
    let mut items = Vec::new();
    #[cfg(windows)]
    unsafe {
        let mut seen_pids = std::collections::HashSet::new();

        // Check Windows Shell_TrayWnd notification toolbar buttons or fallback to background user GUI processes
        let tray = FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default();
        if !tray.0.is_null() {
            struct Ctx<'a> {
                items: &'a mut Vec<TrayAppItem>,
                seen: &'a mut std::collections::HashSet<u32>,
                own_pid: u32,
            }
            let mut ctx = Ctx {
                items: &mut items,
                seen: &mut seen_pids,
                own_pid,
            };

            unsafe extern "system" fn enum_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
                let ctx = &mut *(lparam.0 as *mut Ctx<'_>);
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == 0 || pid == ctx.own_pid || ctx.seen.contains(&pid) {
                    return BOOL(1);
                }
                let mut buf = [0u16; 256];
                let len = GetWindowTextW(hwnd, &mut buf);
                if len > 0 {
                    let title = String::from_utf16_lossy(&buf[..len as usize]);
                    if !title.trim().is_empty() {
                        if let Some(exe_path) = query_process_path(pid) {
                            let exe_name = Path::new(&exe_path)
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                                .to_string();
                            if !exe_name.eq_ignore_ascii_case("explorer.exe") {
                                ctx.seen.insert(pid);
                                ctx.items.push(TrayAppItem {
                                    id: format!("path:{}", exe_path.to_ascii_lowercase()),
                                    title: readable_title(&title, &exe_name),
                                    exe_path,
                                    exe_name,
                                    pid,
                                    hwnd_raw: hwnd.0 as usize,
                                });
                            }
                        }
                    }
                }
                BOOL(1)
            }
            let _ = EnumChildWindows(
                tray,
                Some(enum_child),
                LPARAM(&mut ctx as *mut Ctx<'_> as isize),
            );
            let notify = FindWindowExW(tray, None, w!("TrayNotifyWnd"), None).unwrap_or_default();
            if !notify.0.is_null() {
                let _ = EnumChildWindows(
                    notify,
                    Some(enum_child),
                    LPARAM(&mut ctx as *mut Ctx<'_> as isize),
                );
            }
            let overflow = FindWindowW(w!("NotifyIconOverflowWindow"), None).unwrap_or_default();
            if !overflow.0.is_null() {
                let _ = EnumChildWindows(
                    overflow,
                    Some(enum_child),
                    LPARAM(&mut ctx as *mut Ctx<'_> as isize),
                );
            }
        }

        // Dynamically discover background tray-resident user processes (without a hardcoded app whitelist)
        struct HiddenCtx<'a> {
            items: &'a mut Vec<TrayAppItem>,
            seen: &'a mut std::collections::HashSet<u32>,
            own_pid: u32,
        }
        let mut hctx = HiddenCtx {
            items: &mut items,
            seen: &mut seen_pids,
            own_pid,
        };
        unsafe extern "system" fn enum_top(hwnd: HWND, lparam: LPARAM) -> BOOL {
            use windows::Win32::UI::WindowsAndMessaging::{
                GetWindowLongPtrW, IsWindowVisible, GWL_EXSTYLE, WS_EX_TOOLWINDOW,
            };
            let ctx = &mut *(lparam.0 as *mut HiddenCtx<'_>);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == ctx.own_pid || ctx.seen.contains(&pid) {
                return BOOL(1);
            }
            // Skip standard visible main windows (already on the taskbar) unless they use a tool/hidden tray helper window
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if IsWindowVisible(hwnd).as_bool() && (ex & WS_EX_TOOLWINDOW.0) == 0 {
                return BOOL(1);
            }
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, &mut buf);
            if len <= 0 {
                return BOOL(1);
            }
            let title = String::from_utf16_lossy(&buf[..len as usize]);
            if let Some(exe_path) = query_process_path(pid) {
                let lower = exe_path.to_ascii_lowercase();
                if lower.contains("\\windows\\") || lower.contains("system32") {
                    return BOOL(1);
                }
                let exe_name = Path::new(&exe_path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                let elow = exe_name.to_ascii_lowercase();
                if matches!(
                    elow.as_str(),
                    "explorer.exe"
                        | "svchost.exe"
                        | "runtimebroker.exe"
                        | "conhost.exe"
                        | "dllhost.exe"
                        | "applicationframehost.exe"
                        | "textinputhost.exe"
                        | "startmenuexperiencehost.exe"
                        | "searchhost.exe"
                        | "shellexperiencehost.exe"
                        | "ctfmon.exe"
                        | "backgroundtaskhost.exe"
                        | "sihost.exe"
                        | "smartscreen.exe"
                ) {
                    return BOOL(1);
                }
                ctx.seen.insert(pid);
                ctx.items.push(TrayAppItem {
                    id: format!("path:{lower}"),
                    title: readable_title(&title, &exe_name),
                    exe_path,
                    exe_name,
                    pid,
                    hwnd_raw: hwnd.0 as usize,
                });
            }
            BOOL(1)
        }
        let _ = windows::Win32::UI::WindowsAndMessaging::EnumWindows(
            Some(enum_top),
            LPARAM(&mut hctx as *mut HiddenCtx<'_> as isize),
        );
    }
    items.sort_by(|a, b| {
        a.title
            .to_ascii_lowercase()
            .cmp(&b.title.to_ascii_lowercase())
    });
    items
}

/// Window titles of hidden helper windows are often junk ("__wglDummyWindowFodder",
/// "Default IME", "MSCTFIME UI", GUIDs). Use the program name for those.
fn readable_title(title: &str, exe_name: &str) -> String {
    let t = title.trim();
    let low = t.to_ascii_lowercase();
    let junk = t.is_empty()
        || t.starts_with("__")
        || t.starts_with('{')
        || low.contains("dummy")
        || low.contains("fodder")
        || low.contains("default ime")
        || low.contains("msctfime")
        || low.contains("hidden")
        || low.ends_with("window")
        || low.contains("wnd")
        || t.len() > 40;
    if !junk {
        return t.to_string();
    }
    let stem = exe_name
        .rsplit_once('.')
        .map(|(a, _)| a)
        .unwrap_or(exe_name)
        .replace(['_', '-'], " ");
    let mut c = stem.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => t.to_string(),
    }
}

/// Opens a background app from the tray list: its main window comes to the front, or
/// minimizes when it already is in front (like a dock icon). Apps that only live in the
/// tray (no window) are started again, which makes single-instance apps (Steam,
/// Discord, ...) show their window. Never touches hidden helper windows.
pub fn activate_tray_app(pid: u32, exe_path: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW, IsIconic, IsWindowVisible,
        GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
    };
    struct Find {
        pid: u32,
        found: Option<HWND>,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let f = &mut *(l.0 as *mut Find);
        let mut p = 0u32;
        GetWindowThreadProcessId(h, Some(&mut p));
        if p != f.pid {
            return BOOL(1);
        }
        if !(IsWindowVisible(h).as_bool() || IsIconic(h).as_bool()) {
            return BOOL(1);
        }
        if GetWindow(h, GW_OWNER).is_ok_and(|o| !o.0.is_null()) {
            return BOOL(1);
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW.0 != 0 || GetWindowTextLengthW(h) == 0 {
            return BOOL(1);
        }
        f.found = Some(h);
        BOOL(0)
    }
    let mut f = Find { pid, found: None };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut f as *mut Find as isize));
    }
    if let Some(h) = f.found {
        crate::platform::windows::activate_or_toggle_window(h.0 as usize, true);
    } else if !exe_path.is_empty() {
        crate::platform::shell::open_url(exe_path);
    }
}

pub fn restore_tray_app_window(hwnd_raw: usize) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if !hwnd.0.is_null() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = PostMessageW(hwnd, WM_LBUTTONUP, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn open_tray_app_context_menu(hwnd_raw: usize) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if !hwnd.0.is_null() {
            let _ = PostMessageW(hwnd, WM_RBUTTONUP, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn terminate_process_by_pid(pid: u32) -> bool {
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let ok = TerminateProcess(handle, 0).is_ok();
            let _ = windows::Win32::Foundation::CloseHandle(handle);
            return ok;
        }
    }
    false
}

/// Registers BetterTaskbar's own system tray icon cleanly (honors `tray_icon_hide`).
pub struct OwnTrayIcon {
    hwnd: HWND,
    added: bool,
}

impl OwnTrayIcon {
    pub fn new(hwnd: HWND, callback_msg: u32, hide: bool) -> Self {
        let mut s = Self { hwnd, added: false };
        if !hide {
            s.add_or_update("BetterBetterTaskBar (BBTaskbar)", callback_msg);
        }
        s
    }

    pub fn add_or_update(&mut self, tooltip: &str, callback_msg: u32) {
        unsafe {
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: callback_msg,
                hIcon: crate::platform::app_icon::load_app_hicon(16),
                ..Default::default()
            };
            let wide: Vec<u16> = tooltip.encode_utf16().take(127).collect();
            nid.szTip[..wide.len()].copy_from_slice(&wide);
            let cmd = if self.added { NIM_MODIFY } else { NIM_ADD };
            if Shell_NotifyIconW(cmd, &nid).as_bool() {
                self.added = true;
            }
        }
    }

    pub fn remove(&mut self) {
        if self.added {
            unsafe {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: self.hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.added = false;
        }
    }
}

impl Drop for OwnTrayIcon {
    fn drop(&mut self) {
        self.remove();
    }
}
