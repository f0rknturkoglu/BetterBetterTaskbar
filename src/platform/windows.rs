use crate::config::{AppSettings, DockAppGroup, SecondaryAppScope};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::mpsc::Sender;
use std::sync::OnceLock;
use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumChildWindows, EnumWindows, GetAncestor, GetClassNameW,
    GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    PostMessageW, SetForegroundWindow, SetWindowLongW, SetWindowPos, ShowWindow, ASFW_ANY,
    GA_ROOTOWNER, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, WM_CLOSE,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

#[derive(Debug, Clone)]
pub struct TrackedWindow {
    pub hwnd_raw: usize,
    pub pid: u32,
    pub title: String,
    pub exe_path: String,
    pub exe_name: String,
    pub aumid: Option<String>,
    pub monitor_handle: usize,
    pub is_minimized: bool,
    pub is_maximized: bool,
    pub is_foreground: bool,
    pub on_current_desktop: bool,
    pub unread_count: u32,
    pub is_flashing: bool,
    pub is_topmost: bool,
    pub progress_pct: Option<f32>,
    pub progress_paused: bool,
}

#[derive(Debug, Clone)]
pub struct RunningAppGroup {
    pub key: String,
    pub display_name: String,
    pub exe_path: String,
    pub aumid: Option<String>,
    pub windows: Vec<TrackedWindow>,
    pub has_foreground: bool,
    pub badge_count: usize,
    pub unread_count: u32,
    pub has_flashing: bool,
    pub has_topmost: bool,
    pub progress_pct: Option<f32>,
    pub progress_paused: bool,
}

#[derive(Debug, Clone)]
pub enum WindowTrackerEvent {
    WindowsChanged,
    ForegroundChanged(usize),
}

static WIN_EVENT_TX: OnceLock<Sender<WindowTrackerEvent>> = OnceLock::new();

pub fn start_win_event_listener(tx: Sender<WindowTrackerEvent>) {
    let _ = WIN_EVENT_TX.set(tx);
    std::thread::Builder::new()
        .name("bt-winevent".into())
        .spawn(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let h1: HWINEVENTHOOK = SetWinEventHook(
                0x0003, // EVENT_SYSTEM_FOREGROUND
                0x0003,
                None,
                Some(win_event_proc),
                0,
                0,
                0,
            );
            let h2: HWINEVENTHOOK = SetWinEventHook(
                0x8000, // EVENT_OBJECT_CREATE
                0x800C, // EVENT_OBJECT_NAMECHANGE
                None,
                Some(win_event_proc),
                0,
                0,
                0,
            );
            let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
            while windows::Win32::UI::WindowsAndMessaging::GetMessageW(&mut msg, None, 0, 0)
                .as_bool()
            {
                let _ = windows::Win32::UI::WindowsAndMessaging::TranslateMessage(&msg);
                windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
            }
            if !h1.0.is_null() {
                let _ = UnhookWinEvent(h1);
            }
            if !h2.0.is_null() {
                let _ = UnhookWinEvent(h2);
            }
        })
        .ok();
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object != 0 {
        return; // OBJID_WINDOW only
    }
    if let Some(tx) = WIN_EVENT_TX.get() {
        if event == 0x0003 {
            let _ = tx.send(WindowTrackerEvent::ForegroundChanged(hwnd.0 as usize));
            crate::ui::window_base::wake_app();
        } else if matches!(event, 0x8000 | 0x8001 | 0x8002 | 0x8003 | 0x800C) {
            let _ = tx.send(WindowTrackerEvent::WindowsChanged);
            // These fire constantly system-wide: wake at most ~8x/s (the 1 s tick
            // picks up whatever falls between).
            static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let now = START
                .get_or_init(std::time::Instant::now)
                .elapsed()
                .as_millis() as u64
                + 1000;
            if now - LAST.load(std::sync::atomic::Ordering::Relaxed) >= 120 {
                LAST.store(now, std::sync::atomic::Ordering::Relaxed);
                crate::ui::window_base::wake_app();
            }
        }
    }
}

pub fn enumerate_taskbar_windows(own_pid: u32, check_virtual_desktop: bool) -> Vec<TrackedWindow> {
    unsafe {
        let fg = GetForegroundWindow();
        let vdm: Option<IVirtualDesktopManager> = if check_virtual_desktop {
            CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL).ok()
        } else {
            None
        };

        struct Ctx<'a> {
            own_pid: u32,
            fg: HWND,
            vdm: Option<&'a IVirtualDesktopManager>,
            out: Vec<TrackedWindow>,
        }

        let mut ctx = Ctx {
            own_pid,
            fg,
            vdm: vdm.as_ref(),
            out: Vec::new(),
        };

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut Ctx<'_>);
            if !is_alt_tab_taskbar_window(hwnd, ctx.own_pid) {
                return BOOL(1);
            }

            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == ctx.own_pid {
                return BOOL(1);
            }

            let title = read_window_title(hwnd);
            if title.is_empty() {
                return BOOL(1);
            }

            let mut exe_path = query_process_path(pid).unwrap_or_default();
            if exe_path.is_empty() {
                return BOOL(1);
            }
            let mut exe_name = Path::new(&exe_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();

            // Unwrap hosted UWP / Microsoft Store apps from ApplicationFrameHost.exe
            if exe_name.eq_ignore_ascii_case("ApplicationFrameHost.exe") {
                if let Some(child_pid) = resolve_uwp_child_pid(hwnd, pid) {
                    if let Some(child_path) = query_process_path(child_pid) {
                        pid = child_pid;
                        exe_path = child_path;
                        exe_name = Path::new(&exe_path)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_string();
                    }
                }
            }
            let aumid = query_process_aumid(pid);

            let on_current_desktop = if let Some(vdm) = ctx.vdm {
                vdm.IsWindowOnCurrentVirtualDesktop(hwnd)
                    .map(|b| b.as_bool())
                    .unwrap_or(true)
            } else {
                true
            };

            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let is_minimized = IsIconic(hwnd).as_bool();
            let is_maximized = IsZoomed(hwnd).as_bool();

            let unread_count = extract_unread_badge(&title);
            let is_topmost = (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0;
            let (progress_pct, progress_paused) = match extract_title_progress(&title) {
                Some((p, paused)) => (Some(p), paused),
                None => (None, false),
            };
            ctx.out.push(TrackedWindow {
                hwnd_raw: hwnd.0 as usize,
                pid,
                title,
                exe_path,
                exe_name,
                aumid,
                monitor_handle: mon.0 as usize,
                is_minimized,
                is_maximized,
                is_foreground: hwnd == ctx.fg,
                on_current_desktop,
                unread_count,
                is_flashing: false,
                is_topmost,
                progress_pct,
                progress_paused,
            });
            BOOL(1)
        }

        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut Ctx<'_> as isize));
        ctx.out
    }
}

unsafe fn is_alt_tab_taskbar_window(hwnd: HWND, own_pid: u32) -> bool {
    if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
        return false;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == own_pid {
        return false;
    }

    let mut cloaked: u32 = 0;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut core::ffi::c_void,
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
    {
        return false;
    }

    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
    let _ = style;

    if (ex & WS_EX_TOOLWINDOW.0) != 0 && (ex & WS_EX_APPWINDOW.0) == 0 {
        return false;
    }
    if (ex & WS_EX_NOACTIVATE.0) != 0 && (ex & WS_EX_APPWINDOW.0) == 0 {
        return false;
    }

    if (ex & WS_EX_APPWINDOW.0) == 0 {
        if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
            if !owner.0.is_null() && IsWindowVisible(owner).as_bool() {
                return false;
            }
        }
        let root = GetAncestor(hwnd, GA_ROOTOWNER);
        if root != hwnd && !root.0.is_null() && IsWindowVisible(root).as_bool() {
            return false;
        }
    }

    let mut cls = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut cls);
    if len > 0 {
        let cname = String::from_utf16_lossy(&cls[..len as usize]);
        if matches!(
            cname.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
                | "ApplicationManager_ImmersiveShellWindow"
        ) {
            return false;
        }
    }

    let mut rc = RECT::default();
    !(GetWindowRect(hwnd, &mut rc).is_ok()
        && ((rc.right - rc.left) <= 1 || (rc.bottom - rc.top) <= 1))
}

unsafe fn read_window_title(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len as usize) + 1];
    let copied = GetWindowTextW(hwnd, &mut buf);
    String::from_utf16_lossy(&buf[..copied.max(0) as usize])
}

pub fn query_process_path(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if ok && size > 0 {
            Some(String::from_utf16_lossy(&buf[..size as usize]))
        } else {
            None
        }
    }
}

pub fn query_process_aumid(pid: u32) -> Option<String> {
    type GetAumidFn =
        unsafe extern "system" fn(windows::Win32::Foundation::HANDLE, *mut u32, *mut u16) -> i32;
    unsafe {
        let k32 = GetModuleHandleW(w!("kernel32.dll")).ok()?;
        let proc_ptr = GetProcAddress(k32, windows::core::s!("GetApplicationUserModelId"))?;
        let get_aumid: GetAumidFn = std::mem::transmute(proc_ptr);
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let res = get_aumid(handle, &mut len, buf.as_mut_ptr());
        let _ = CloseHandle(handle);
        if res == 0 && len > 1 {
            Some(String::from_utf16_lossy(&buf[..(len as usize - 1)]))
        } else {
            None
        }
    }
}

unsafe fn resolve_uwp_child_pid(host_hwnd: HWND, host_pid: u32) -> Option<u32> {
    struct ChildCtx {
        host_pid: u32,
        found: Option<u32>,
    }
    unsafe extern "system" fn cb(child: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut ChildCtx);
        let mut cpid = 0u32;
        GetWindowThreadProcessId(child, Some(&mut cpid));
        if cpid == 0 || cpid == ctx.host_pid {
            return BOOL(1);
        }
        let mut cls = [0u16; 64];
        let len = GetClassNameW(child, &mut cls);
        if len > 0 && String::from_utf16_lossy(&cls[..len as usize]) == "Windows.UI.Core.CoreWindow"
        {
            ctx.found = Some(cpid);
            return BOOL(0);
        }
        if ctx.found.is_none() {
            ctx.found = Some(cpid);
        }
        BOOL(1)
    }
    let mut cctx = ChildCtx {
        host_pid,
        found: None,
    };
    let _ = EnumChildWindows(
        host_hwnd,
        Some(cb),
        LPARAM(&mut cctx as *mut ChildCtx as isize),
    );
    cctx.found
}

pub fn activate_or_toggle_window(hwnd_raw: usize, allow_minimize: bool) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        let fg = GetForegroundWindow();
        if allow_minimize && fg == hwnd && !IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
            return;
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn close_window(hwnd_raw: usize) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if IsWindow(hwnd).as_bool() {
            let _ = PostMessageW(
                hwnd,
                WM_CLOSE,
                windows::Win32::Foundation::WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

pub fn launch_app(path_or_target: &str) {
    launch_app_with_args(path_or_target, "");
}

pub fn launch_app_with_args(path_or_target: &str, args: &str) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::Shell::ShellExecuteW;
        if path_or_target.starts_with("shell:") {
            let arg = HSTRING::from(path_or_target);
            let _ = ShellExecuteW(None, w!("open"), w!("explorer.exe"), &arg, None, SW_SHOW);
        } else if args.trim().is_empty() {
            let target = HSTRING::from(path_or_target);
            let _ = ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOW);
        } else {
            let target = HSTRING::from(path_or_target);
            let arg_h = HSTRING::from(args);
            let _ = ShellExecuteW(None, w!("open"), &target, &arg_h, None, SW_SHOW);
        }
    }
}

pub fn open_file_location(exe_path: &str) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::Shell::ShellExecuteW;
        let arg = HSTRING::from(format!("/select,\"{exe_path}\""));
        let _ = ShellExecuteW(None, w!("open"), w!("explorer.exe"), &arg, None, SW_SHOW);
    }
}

pub fn terminate_process_by_pid(pid: u32) -> bool {
    #[cfg(windows)]
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid) else {
            return false;
        };
        let ok = TerminateProcess(handle, 1).is_ok();
        let _ = CloseHandle(handle);
        ok
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        false
    }
}

pub fn toggle_maximize_window(hwnd_raw: usize) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if IsWindow(hwnd).as_bool() {
            let cmd = if IsZoomed(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_MAXIMIZE
            };
            let _ = ShowWindow(hwnd, cmd);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

pub fn is_window_topmost(hwnd_raw: usize) -> bool {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0
    }
}

pub fn toggle_window_always_on_top(hwnd_raw: usize) -> bool {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let next_topmost = (ex & WS_EX_TOPMOST.0) == 0;
        let insert_after = if next_topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let new_ex = if next_topmost {
            ex | WS_EX_TOPMOST.0
        } else {
            ex & !WS_EX_TOPMOST.0
        };
        let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, new_ex as i32);
        next_topmost
    }
}

pub fn snap_window_half(hwnd_raw: usize, work_area: crate::layout::RectF, left: bool) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let half_w = (work_area.width * 0.5).round() as i32;
        let x = if left {
            work_area.x.round() as i32
        } else {
            work_area.x.round() as i32 + half_w
        };
        let y = work_area.y.round() as i32;
        let h = work_area.height.round() as i32;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = SetWindowPos(hwnd, None, x, y, half_w, h, SWP_NOZORDER);
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn move_window_to_rect(hwnd_raw: usize, target_work_area: crate::layout::RectF) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        let mut rc = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rc);
        let cur_w = (rc.right - rc.left).max(320) as f32;
        let cur_h = (rc.bottom - rc.top).max(240) as f32;
        let w = cur_w.min(target_work_area.width).round() as i32;
        let h = cur_h.min(target_work_area.height).round() as i32;
        let x = (target_work_area.x + (target_work_area.width - w as f32) * 0.5).round() as i32;
        let y = (target_work_area.y + (target_work_area.height - h as f32) * 0.5).round() as i32;
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER);
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn minimize_window(hwnd_raw: usize) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if IsWindow(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        }
    }
}

pub fn is_window_maximized(hwnd_raw: usize) -> bool {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        IsWindow(hwnd).as_bool() && IsZoomed(hwnd).as_bool()
    }
}

pub fn center_window_in_rect(hwnd_raw: usize, work_area: crate::layout::RectF) {
    move_window_to_rect(hwnd_raw, work_area);
}

pub fn cycle_app_window(windows: &[TrackedWindow], forward: bool) {
    if windows.len() <= 1 {
        return;
    }
    let cur = windows.iter().position(|w| w.is_foreground).unwrap_or(0);
    let next = if forward {
        (cur + 1) % windows.len()
    } else {
        (cur + windows.len() - 1) % windows.len()
    };
    activate_or_toggle_window(windows[next].hwnd_raw, false);
}

/// Returns true when any non-minimized window on the current virtual desktop overlaps `target_rect_phys`
/// on the given monitor bounds (used for Smart Auto-Hide).
pub fn does_any_window_overlap_rect(
    windows: &[TrackedWindow],
    target_rect_phys: crate::layout::RectF,
    monitor_bounds: crate::layout::RectF,
) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    for w in windows {
        if w.is_minimized || !w.on_current_desktop {
            continue;
        }
        let mut rc = RECT::default();
        let hwnd = HWND(w.hwnd_raw as *mut core::ffi::c_void);
        if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() {
            continue;
        }
        if rc.right <= rc.left || rc.bottom <= rc.top {
            continue;
        }
        let win_rect = crate::layout::RectF::new(
            rc.left as f32,
            rc.top as f32,
            (rc.right - rc.left) as f32,
            (rc.bottom - rc.top) as f32,
        );
        let cx = win_rect.x + win_rect.width * 0.5;
        let cy = win_rect.y + win_rect.height * 0.5;
        if w.is_maximized && monitor_bounds.contains(cx, cy) {
            return true;
        }
        if crate::layout::autohide::rects_overlap(win_rect, target_rect_phys)
            && crate::layout::autohide::rects_overlap(win_rect, monitor_bounds)
        {
            return true;
        }
    }
    false
}

/// True when the visible frame of any non-minimized window on the current virtual
/// desktop intersects `target_rect_phys`. Uses the DWM frame bounds (not the window
/// rect, which includes invisible resize borders that overlap a reserved AppBar).
pub fn does_any_window_cover_rect(
    windows: &[TrackedWindow],
    target_rect_phys: crate::layout::RectF,
) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    for w in windows {
        if w.is_minimized || !w.on_current_desktop {
            continue;
        }
        let hwnd = HWND(w.hwnd_raw as *mut core::ffi::c_void);
        let mut rc = RECT::default();
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                continue;
            }
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut rc as *mut RECT as *mut core::ffi::c_void,
                std::mem::size_of::<RECT>() as u32,
            )
            .is_err()
            {
                continue;
            }
        }
        if rc.right <= rc.left || rc.bottom <= rc.top {
            continue;
        }
        let win = crate::layout::RectF::new(
            rc.left as f32,
            rc.top as f32,
            (rc.right - rc.left) as f32,
            (rc.bottom - rc.top) as f32,
        );
        if crate::layout::autohide::rects_overlap(win, target_rect_phys) {
            return true;
        }
    }
    false
}

pub fn evaluate_dynamic_surface_state_ex(
    windows: &[TrackedWindow],
    monitor_handle: usize,
    energy_saver: bool,
    fullscreen_active: bool,
    foreground_exe: &str,
) -> crate::config::DynamicSurfaceState {
    if energy_saver {
        return crate::config::DynamicSurfaceState::BatterySaver;
    }
    if fullscreen_active {
        return crate::config::DynamicSurfaceState::FullscreenGame;
    }
    let fg_low = foreground_exe.trim().to_ascii_lowercase();
    if fg_low == "startmenuexperiencehost.exe"
        || fg_low == "searchhost.exe"
        || fg_low == "shellexperiencehost.exe"
    {
        return crate::config::DynamicSurfaceState::StartMenuOpen;
    }
    evaluate_dynamic_surface_state(windows, monitor_handle, false)
}

pub fn evaluate_dynamic_surface_state(
    windows: &[TrackedWindow],
    monitor_handle: usize,
    energy_saver: bool,
) -> crate::config::DynamicSurfaceState {
    if energy_saver {
        return crate::config::DynamicSurfaceState::BatterySaver;
    }
    let mut has_normal = false;
    for w in windows {
        if w.is_minimized || (monitor_handle != 0 && w.monitor_handle != monitor_handle) {
            continue;
        }
        if w.is_maximized {
            return crate::config::DynamicSurfaceState::MaximizedWindow;
        }
        has_normal = true;
    }
    if has_normal {
        crate::config::DynamicSurfaceState::NormalWindow
    } else {
        crate::config::DynamicSurfaceState::Desktop
    }
}

/// Extracts unread message counts from titles like "(3) Discord", "Telegram (12)", "[4] Slack".
pub fn extract_unread_badge(title: &str) -> u32 {
    let bytes = title.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'(' || b == b'[' {
            let close = if b == b'(' { b')' } else { b']' };
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end > start && end < bytes.len() && bytes[end] == close {
                if let Ok(n) = title[start..end].parse::<u32>() {
                    if n > 0 && n < 10_000 {
                        return n;
                    }
                }
            }
        }
        i += 1;
    }
    0
}

/// Extracts active transfer/build progress `(0.01..=0.99, paused)` from window titles such as
/// "Downloading 45% - Browser", "[72%] Building", or "68% (Paused)".
pub fn extract_title_progress(title: &str) -> Option<(f32, bool)> {
    let low = title.to_ascii_lowercase();
    let paused = low.contains("paused") || low.contains("duraklat");
    let bytes = title.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'%' && idx > 0 {
            let mut start = idx;
            while start > 0 && bytes[start - 1].is_ascii_digit() {
                start -= 1;
            }
            if start < idx {
                if let Ok(pct) = title[start..idx].parse::<u32>() {
                    if (1..=99).contains(&pct) {
                        return Some((pct as f32 / 100.0, paused));
                    }
                }
            }
        }
    }
    None
}

/// Parses Windows Explorer VirtualDesktops binary registry blobs (`VirtualDesktopIDs`
/// and `CurrentVirtualDesktop`, 16-byte GUIDs) into 1-based `(current_index, total_count)`.
pub fn parse_virtual_desktop_registry(ids_bytes: &[u8], current_bytes: &[u8]) -> (u32, u32) {
    let total = (ids_bytes.len() / 16) as u32;
    if total == 0 {
        return (1, 1);
    }
    let idx = if current_bytes.len() >= 16 {
        let cur = &current_bytes[..16];
        ids_bytes
            .as_chunks::<16>()
            .0
            .iter()
            .position(|chunk| chunk == cur)
            .map(|i| i as u32 + 1)
            .unwrap_or(1)
    } else {
        1
    };
    (idx, total)
}

/// Reads the live active Windows virtual desktop index and total count from the registry.
pub fn query_virtual_desktop_state() -> (u32, u32) {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY};

    let read_bin = |subkey: &str, value: &str| -> Vec<u8> {
        let mut sz: u32 = 0;
        let sub_h = HSTRING::from(subkey);
        let val_h = HSTRING::from(value);
        unsafe {
            let r1 = RegGetValueW(
                HKEY_CURRENT_USER,
                &sub_h,
                &val_h,
                RRF_RT_REG_BINARY,
                None,
                None,
                Some(&mut sz),
            );
            if r1.is_err() || sz == 0 || sz > 4096 {
                return Vec::new();
            }
            let mut buf = vec![0u8; sz as usize];
            let r2 = RegGetValueW(
                HKEY_CURRENT_USER,
                &sub_h,
                &val_h,
                RRF_RT_REG_BINARY,
                None,
                Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
                Some(&mut sz),
            );
            if r2.is_ok() {
                buf.truncate(sz as usize);
                buf
            } else {
                Vec::new()
            }
        }
    };

    let base_key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";
    let ids = read_bin(base_key, "VirtualDesktopIDs");
    let mut current = read_bin(base_key, "CurrentVirtualDesktop");
    if current.len() < 16 {
        for sid in 1..=8u32 {
            let sess_key = format!(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{sid}\VirtualDesktops"
            );
            let candidate = read_bin(&sess_key, "CurrentVirtualDesktop");
            if candidate.len() >= 16 {
                current = candidate;
                break;
            }
        }
    }
    parse_virtual_desktop_registry(&ids, &current)
}

pub fn project_running_apps(
    windows: &[TrackedWindow],
    settings: &AppSettings,
    monitor_filter: Option<usize>,
) -> Vec<RunningAppGroup> {
    let mut groups: BTreeMap<String, RunningAppGroup> = BTreeMap::new();
    for w in windows {
        if settings.current_desktop_only && !w.on_current_desktop {
            continue;
        }
        if let Some(mon) = monitor_filter {
            if settings.secondary_apps == SecondaryAppScope::CurrentMonitorOnly
                && w.monitor_handle != mon
            {
                continue;
            }
        }
        let key = if settings.group_app_windows {
            w.exe_path.to_ascii_lowercase()
        } else {
            format!("{}#{}", w.exe_path.to_ascii_lowercase(), w.hwnd_raw)
        };
        let entry = groups.entry(key.clone()).or_insert_with(|| {
            let display = if settings.group_app_windows {
                Path::new(&w.exe_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&w.exe_name)
                    .to_string()
            } else {
                w.title.clone()
            };
            RunningAppGroup {
                key,
                display_name: display,
                exe_path: w.exe_path.clone(),
                aumid: w.aumid.clone(),
                windows: Vec::new(),
                has_foreground: false,
                badge_count: 0,
                unread_count: 0,
                has_flashing: false,
                has_topmost: false,
                progress_pct: None,
                progress_paused: false,
            }
        });
        if w.is_foreground {
            entry.has_foreground = true;
        }
        if w.is_flashing {
            entry.has_flashing = true;
        }
        if w.is_topmost {
            entry.has_topmost = true;
        }
        if let Some(p) = w.progress_pct {
            let cur = entry.progress_pct.unwrap_or(0.0);
            if p >= cur {
                entry.progress_pct = Some(p);
                entry.progress_paused = w.progress_paused;
            }
        }
        entry.unread_count = entry.unread_count.saturating_add(w.unread_count);
        entry.windows.push(w.clone());
        entry.badge_count = entry.windows.len();
    }

    // Order pinned first according to settings.pin_order, then remaining running apps
    let mut ordered = Vec::new();
    let mut used = HashSet::new();
    for pin in &settings.pin_order {
        let k = pin.to_ascii_lowercase();
        let matching_keys: Vec<String> = groups
            .keys()
            .filter(|gk| *gk == &k || gk.starts_with(&format!("{k}#")))
            .cloned()
            .collect();
        for mk in matching_keys {
            if let Some(g) = groups.remove(&mk) {
                used.insert(mk);
                ordered.push(g);
            }
        }
    }
    for (k, g) in groups {
        if !used.contains(&k) {
            ordered.push(g);
        }
    }
    ordered
}

pub fn group_for_exe<'a>(groups: &'a [DockAppGroup], exe_path: &str) -> Option<&'a DockAppGroup> {
    let lower = exe_path.to_ascii_lowercase();
    groups.iter().find(|g| {
        g.executable_paths
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&lower))
    })
}
