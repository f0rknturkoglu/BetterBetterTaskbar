use crate::platform::windows::query_process_path;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use windows::core::{w, GUID, HSTRING};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::Shell::{
    SHGetKnownFolderPath, Shell_NotifyIconW, KF_FLAG_DEFAULT, NIF_ICON, NIF_MESSAGE, NIF_TIP,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, FindWindowExW, FindWindowW, GetWindowTextW, GetWindowThreadProcessId,
    PostMessageW, ShowWindow, HWND_MESSAGE, SW_RESTORE, WM_CONTEXTMENU, WM_LBUTTONUP, WM_RBUTTONUP,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayAppItem {
    pub id: String,
    pub title: String,
    pub exe_path: String,
    pub exe_name: String,
    pub pid: u32,
    pub hwnd_raw: usize,
    pub u_id: u32,
    pub callback_msg: u32,
    pub notify_version: u32,
}

fn parse_braced_guid(s: &str) -> Option<GUID> {
    let hex: String = s.trim_matches(['{', '}']).split('-').collect();
    if hex.len() != 32 {
        return None;
    }
    let data1 = u32::from_str_radix(&hex[0..8], 16).ok()?;
    let data2 = u16::from_str_radix(&hex[8..12], 16).ok()?;
    let data3 = u16::from_str_radix(&hex[12..16], 16).ok()?;
    let mut data4 = [0u8; 8];
    for (i, slot) in data4.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[16 + i * 2..18 + i * 2], 16).ok()?;
    }
    Some(GUID::from_values(data1, data2, data3, data4))
}

/// Expands Windows Known Folder `{GUID}\...` prefixes (used in `NotifyIconSettings`)
/// and `%ENVVAR%` tokens into normal filesystem paths.
pub fn expand_known_folder_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"');
    let mut path = trimmed.to_string();

    if path.starts_with('{') && path.len() >= 38 && path.as_bytes()[37] == b'}' {
        let guid_str = &path[..38];
        let rest = path[38..].trim_start_matches(['\\', '/']);
        let resolved: Option<String> = parse_braced_guid(guid_str)
            .and_then(|guid| unsafe {
                let p = SHGetKnownFolderPath(&guid, KF_FLAG_DEFAULT, None).ok()?;
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const core::ffi::c_void));
                s
            })
            .or_else(|| {
                let upper = guid_str.to_ascii_uppercase();
                match upper.as_str() {
                    "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}" => {
                        std::env::var("ProgramFiles(x86)").ok()
                    }
                    "{6D809377-6AF0-444B-8957-A3773F02200E}"
                    | "{905E63B6-C1BF-494E-B29C-65B732D3D21A}" => {
                        std::env::var("ProgramFiles").ok()
                    }
                    "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}" => std::env::var("SystemRoot")
                        .ok()
                        .map(|r| format!("{r}\\System32")),
                    "{F38BF404-1D43-42F2-9305-67DE0B28FC23}" => std::env::var("SystemRoot").ok(),
                    _ => None,
                }
            });
        if let Some(base) = resolved {
            path = if rest.is_empty() {
                base
            } else {
                format!("{}\\{rest}", base.trim_end_matches(['\\', '/']))
            };
        }
    }

    // Expand any %VAR% environment placeholders
    let mut out = String::with_capacity(path.len());
    let mut chars = path.as_str();
    while let Some(start) = chars.find('%') {
        out.push_str(&chars[..start]);
        let after = &chars[start + 1..];
        if let Some(end) = after.find('%') {
            let var = &after[..end];
            if !var.is_empty() {
                if let Ok(val) = std::env::var(var) {
                    out.push_str(&val);
                    chars = &after[end + 1..];
                    continue;
                }
            }
            out.push('%');
            chars = after;
        } else {
            out.push('%');
            out.push_str(after);
            chars = "";
            break;
        }
    }
    out.push_str(chars);
    out
}

/// Filters out Windows internal host processes, crashpad handlers, and webview helpers
/// so only real desktop/tray applications appear in Background apps.
pub fn is_helper_or_system_exe(exe_path_lower: &str, exe_name_lower: &str) -> bool {
    if exe_path_lower.contains("\\windows\\")
        || exe_path_lower.contains("\\system32\\")
        || exe_path_lower.contains("\\syswow64\\")
    {
        return true;
    }
    if matches!(
        exe_name_lower,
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
            | "werfault.exe"
            | "fontdrvhost.exe"
            | "lockapp.exe"
            | "msedgewebview2.exe"
            | "steamwebhelper.exe"
            | "crashpad_handler.exe"
            | "chrome_crashpad_handler.exe"
            | "nvcontainer.exe"
            | "gamebar.exe"
            | "phoneexperiencehost.exe"
            | "widgets.exe"
            | "widgetservice.exe"
            | "taskhostw.exe"
            | "audiodg.exe"
            | "spoolsv.exe"
    ) {
        return true;
    }
    exe_name_lower.contains("crashpad")
        || exe_name_lower.contains("crashhandler")
        || exe_name_lower.contains("crashreporter")
        || exe_name_lower.contains("webview2")
        || exe_name_lower.contains("webhelper")
        || exe_name_lower.contains("elevation_service")
        || exe_name_lower.contains("software_reporter")
}

/// Normalizes multi-line or status-suffixed tray tooltips (e.g. "Steam - synchronizing").
pub fn clean_tray_title(tooltip: &str, exe_name: &str) -> String {
    let first_line = tooltip.lines().next().unwrap_or(tooltip).trim();
    let base = first_line
        .split_once(" - ")
        .map(|(head, _)| head.trim())
        .filter(|head| head.chars().count() >= 3)
        .unwrap_or(first_line);
    readable_title(base, exe_name)
}

/// Deduplicates tray items by normalized executable path (or id when path is empty),
/// keeping the first occurrence and sorting alphabetically by title.
pub fn dedupe_tray_items(items: Vec<TrayAppItem>) -> Vec<TrayAppItem> {
    let mut seen = HashSet::new();
    let mut unique = Vec::with_capacity(items.len());
    for item in items {
        let key = if item.exe_path.is_empty() {
            item.id.to_ascii_lowercase()
        } else {
            item.exe_path.to_ascii_lowercase()
        };
        if seen.insert(key) {
            unique.push(item);
        }
    }
    unique.sort_by(|a, b| {
        a.title
            .to_ascii_lowercase()
            .cmp(&b.title.to_ascii_lowercase())
    });
    unique
}

unsafe fn enumerate_running_processes(own_pid: u32) -> HashMap<String, (u32, String)> {
    let mut map: HashMap<String, (u32, String)> = HashMap::new();
    let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
        return map;
    };
    let mut pe = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if Process32FirstW(snap, &mut pe).is_ok() {
        loop {
            let pid = pe.th32ProcessID;
            if pid > 4 && pid != own_pid {
                if let Some(exe_path) = query_process_path(pid) {
                    let lower = exe_path.to_ascii_lowercase();
                    map.entry(lower)
                        .and_modify(|(existing_pid, _)| {
                            if pid < *existing_pid {
                                *existing_pid = pid;
                            }
                        })
                        .or_insert((pid, exe_path));
                }
            }
            if Process32NextW(snap, &mut pe).is_err() {
                break;
            }
        }
    }
    let _ = CloseHandle(snap);
    map
}

unsafe fn reg_read_string(hkey: HKEY, name: &windows::core::PCWSTR) -> Option<String> {
    let mut typ = REG_VALUE_TYPE::default();
    let mut bytes = 0u32;
    if RegQueryValueExW(hkey, *name, None, Some(&mut typ), None, Some(&mut bytes)).is_err()
        || bytes < 2
    {
        return None;
    }
    if typ != REG_SZ && typ != REG_EXPAND_SZ {
        return None;
    }
    let mut buf = vec![0u16; (bytes as usize).div_ceil(2) + 1];
    let mut actual = (buf.len() * 2) as u32;
    if RegQueryValueExW(
        hkey,
        *name,
        None,
        Some(&mut typ),
        Some(buf.as_mut_ptr() as *mut u8),
        Some(&mut actual),
    )
    .is_err()
    {
        return None;
    }
    let u16_len = (actual as usize / 2).min(buf.len());
    let nul = buf[..u16_len]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(u16_len);
    let s = String::from_utf16_lossy(&buf[..nul]).trim().to_string();
    (!s.is_empty()).then_some(s)
}

unsafe fn discover_notify_icon_registry_apps(
    running: &HashMap<String, (u32, String)>,
    seen_paths: &mut HashSet<String>,
) -> Vec<TrayAppItem> {
    let mut items = Vec::new();
    let mut root = HKEY::default();
    if RegOpenKeyExW(
        HKEY_CURRENT_USER,
        w!("Control Panel\\NotifyIconSettings"),
        0,
        KEY_READ,
        &mut root,
    )
    .is_err()
    {
        return items;
    }

    let mut idx = 0u32;
    let mut name_buf = [0u16; 256];
    loop {
        let mut name_len = name_buf.len() as u32;
        if RegEnumKeyExW(
            root,
            idx,
            windows::core::PWSTR(name_buf.as_mut_ptr()),
            &mut name_len,
            None,
            windows::core::PWSTR::null(),
            None,
            None,
        )
        .is_err()
        {
            break;
        }
        idx += 1;
        let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let mut sub_key = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(&sub_name), 0, KEY_READ, &mut sub_key).is_ok() {
            if let Some(raw_exe) = reg_read_string(sub_key, &w!("ExecutablePath")) {
                let expanded = expand_known_folder_path(&raw_exe);
                let lower = expanded.to_ascii_lowercase();
                if let Some(&(pid, ref actual_path)) = running.get(&lower) {
                    let exe_name = Path::new(actual_path)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_string();
                    let elow = exe_name.to_ascii_lowercase();
                    if !is_helper_or_system_exe(&lower, &elow) && seen_paths.insert(lower.clone()) {
                        let tooltip =
                            reg_read_string(sub_key, &w!("InitialTooltip")).unwrap_or_default();
                        let hwnd_raw = find_app_hidden_hwnd(pid);
                        items.push(TrayAppItem {
                            id: format!("path:{lower}"),
                            title: clean_tray_title(&tooltip, &exe_name),
                            exe_path: actual_path.clone(),
                            exe_name,
                            pid,
                            hwnd_raw,
                            u_id: 0,
                            callback_msg: 0,
                            notify_version: 0,
                        });
                    }
                }
            }
            let _ = RegCloseKey(sub_key);
        }
    }
    let _ = RegCloseKey(root);
    items
}

/// Discovers running background & system-tray apps safely without DLL injection.
pub fn discover_tray_apps(own_pid: u32) -> Vec<TrayAppItem> {
    let mut items = Vec::new();
    #[cfg(windows)]
    unsafe {
        let mut seen_paths = HashSet::new();
        let running = enumerate_running_processes(own_pid);

        // 1) Authoritative Windows 11 system-tray registry (`NotifyIconSettings`) matched
        //    against currently running processes (captures Steam, PowerToys, Spotify, etc.).
        items.extend(discover_notify_icon_registry_apps(
            &running,
            &mut seen_paths,
        ));

        // 2) Explorer NotifyIcon children (when accessible).
        let tray = FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default();
        if !tray.0.is_null() {
            struct Ctx<'a> {
                items: &'a mut Vec<TrayAppItem>,
                seen: &'a mut HashSet<String>,
                own_pid: u32,
            }
            let mut ctx = Ctx {
                items: &mut items,
                seen: &mut seen_paths,
                own_pid,
            };

            unsafe extern "system" fn enum_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
                let ctx = &mut *(lparam.0 as *mut Ctx<'_>);
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == 0 || pid == ctx.own_pid {
                    return BOOL(1);
                }
                let mut buf = [0u16; 256];
                let len = GetWindowTextW(hwnd, &mut buf);
                if len > 0 {
                    let title = String::from_utf16_lossy(&buf[..len as usize]);
                    if !title.trim().is_empty() {
                        if let Some(exe_path) = query_process_path(pid) {
                            let lower = exe_path.to_ascii_lowercase();
                            let exe_name = Path::new(&exe_path)
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                                .to_string();
                            let elow = exe_name.to_ascii_lowercase();
                            if !is_helper_or_system_exe(&lower, &elow)
                                && ctx.seen.insert(lower.clone())
                            {
                                ctx.items.push(TrayAppItem {
                                    id: format!("path:{lower}"),
                                    title: clean_tray_title(&title, &exe_name),
                                    exe_path,
                                    exe_name,
                                    pid,
                                    hwnd_raw: hwnd.0 as usize,
                                    u_id: 0,
                                    callback_msg: 0,
                                    notify_version: 0,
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

        // 3) Collect executables that already own a normal visible top-level window so
        //    multi-process Electron/desktop apps don't dump their hidden helper windows.
        let mut visible_main_paths = HashSet::new();
        {
            struct VisCtx<'a> {
                paths: &'a mut HashSet<String>,
                own_pid: u32,
            }
            let mut vctx = VisCtx {
                paths: &mut visible_main_paths,
                own_pid,
            };
            unsafe extern "system" fn enum_vis(hwnd: HWND, lparam: LPARAM) -> BOOL {
                use windows::Win32::UI::WindowsAndMessaging::{
                    GetWindowLongPtrW, GetWindowTextLengthW, IsWindowVisible, GWL_EXSTYLE,
                    WS_EX_TOOLWINDOW,
                };
                let ctx = &mut *(lparam.0 as *mut VisCtx<'_>);
                if !IsWindowVisible(hwnd).as_bool() {
                    return BOOL(1);
                }
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                if (ex & WS_EX_TOOLWINDOW.0) != 0 || GetWindowTextLengthW(hwnd) == 0 {
                    return BOOL(1);
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid != 0 && pid != ctx.own_pid {
                    if let Some(p) = query_process_path(pid) {
                        ctx.paths.insert(p.to_ascii_lowercase());
                    }
                }
                BOOL(1)
            }
            let _ = windows::Win32::UI::WindowsAndMessaging::EnumWindows(
                Some(enum_vis),
                LPARAM(&mut vctx as *mut VisCtx<'_> as isize),
            );
        }

        // 4) Fallback discovery for hidden/tool-window tray apps not listed above.
        struct HiddenCtx<'a> {
            items: &'a mut Vec<TrayAppItem>,
            seen: &'a mut HashSet<String>,
            visible_main: &'a HashSet<String>,
            own_pid: u32,
        }
        let mut hctx = HiddenCtx {
            items: &mut items,
            seen: &mut seen_paths,
            visible_main: &visible_main_paths,
            own_pid,
        };
        unsafe extern "system" fn enum_top(hwnd: HWND, lparam: LPARAM) -> BOOL {
            use windows::Win32::UI::WindowsAndMessaging::{
                GetWindowLongPtrW, IsWindowVisible, GWL_EXSTYLE, WS_EX_TOOLWINDOW,
            };
            let ctx = &mut *(lparam.0 as *mut HiddenCtx<'_>);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == ctx.own_pid {
                return BOOL(1);
            }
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
                if ctx.seen.contains(&lower) || ctx.visible_main.contains(&lower) {
                    return BOOL(1);
                }
                let exe_name = Path::new(&exe_path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                let elow = exe_name.to_ascii_lowercase();
                if is_helper_or_system_exe(&lower, &elow) {
                    return BOOL(1);
                }
                ctx.seen.insert(lower.clone());
                ctx.items.push(TrayAppItem {
                    id: format!("path:{lower}"),
                    title: clean_tray_title(&title, &exe_name),
                    exe_path,
                    exe_name,
                    pid,
                    hwnd_raw: hwnd.0 as usize,
                    u_id: 0,
                    callback_msg: 0,
                    notify_version: 0,
                });
            }
            BOOL(1)
        }
        let _ = windows::Win32::UI::WindowsAndMessaging::EnumWindows(
            Some(enum_top),
            LPARAM(&mut hctx as *mut HiddenCtx<'_> as isize),
        );

        // 5) Enrich discovered tray apps with live Explorer ToolbarWindow32 callback metadata
        //    (owner HWND, uID, uCallbackMessage) via read-only cross-process TB_GETBUTTON query.
        let native_icons = read_explorer_toolbar_tray_icons();
        if !native_icons.is_empty() {
            for item in &mut items {
                if let Some(m) = native_icons.iter().find(|n| {
                    n.pid == item.pid
                        || (!item.exe_path.is_empty()
                            && n.exe_lower == item.exe_path.to_ascii_lowercase())
                }) {
                    item.hwnd_raw = m.hwnd_raw;
                    item.u_id = m.u_id;
                    item.callback_msg = m.callback_msg;
                    item.notify_version = m.notify_version;
                }
            }
        }
    }
    dedupe_tray_items(items)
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

/// Best-effort lookup of a message-only or hidden top-level HWND owned by `pid`
/// (most tray hosts create a message-only/hidden window to receive shell callbacks).
pub fn find_app_hidden_hwnd(pid: u32) -> usize {
    if pid == 0 {
        return 0;
    }
    unsafe {
        // 1. Check message-only windows first (most reliable tray message hosts).
        let mut child = FindWindowExW(HWND_MESSAGE, None, None, None).unwrap_or_default();
        let mut guard = 0;
        while !child.0.is_null() && guard < 1024 {
            guard += 1;
            let mut wpid: u32 = 0;
            let _ = GetWindowThreadProcessId(child, Some(&mut wpid));
            if wpid == pid {
                return child.0 as usize;
            }
            child = FindWindowExW(HWND_MESSAGE, child, None, None).unwrap_or_default();
        }
        // 2. Fall back to top-level windows belonging to the PID.
        let mut top = FindWindowExW(None, None, None, None).unwrap_or_default();
        guard = 0;
        while !top.0.is_null() && guard < 1024 {
            guard += 1;
            let mut wpid: u32 = 0;
            let _ = GetWindowThreadProcessId(top, Some(&mut wpid));
            if wpid == pid {
                return top.0 as usize;
            }
            top = FindWindowExW(None, top, None, None).unwrap_or_default();
        }
    }
    0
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

#[derive(Debug, Clone)]
struct NativeTrayIconMeta {
    pid: u32,
    exe_lower: String,
    hwnd_raw: usize,
    u_id: u32,
    callback_msg: u32,
    notify_version: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TbButton64 {
    i_bitmap: i32,
    id_command: i32,
    fs_state: u8,
    fs_style: u8,
    b_reserved: [u8; 6],
    dw_data: usize,
    i_string: isize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TrayData64 {
    hwnd: u64,
    u_id: u32,
    u_callback_message: u32,
    reserved: [u32; 2],
    hicon: u64,
}

/// Safely reads Explorer's `ToolbarWindow32` notification area buttons (main + overflow)
/// using read-only `OpenProcess` + `VirtualAllocEx` + `ReadProcessMemory` (no DLL injection).
unsafe fn read_explorer_toolbar_tray_icons() -> Vec<NativeTrayIconMeta> {
    use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows::Win32::System::Memory::{
        VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, PAGE_READWRITE,
    };
    use windows::Win32::System::Threading::{
        PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
    };
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

    const TB_GETBUTTON: u32 = 0x0417;
    const TB_BUTTONCOUNT: u32 = 0x0418;

    let mut out = Vec::new();
    let mut toolbars: Vec<HWND> = Vec::new();

    let tray = FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default();
    if !tray.0.is_null() {
        let notify = FindWindowExW(tray, None, w!("TrayNotifyWnd"), None).unwrap_or_default();
        if !notify.0.is_null() {
            let sys_pager = FindWindowExW(notify, None, w!("SysPager"), None).unwrap_or_default();
            let parent = if !sys_pager.0.is_null() {
                sys_pager
            } else {
                notify
            };
            let tb = FindWindowExW(parent, None, w!("ToolbarWindow32"), None).unwrap_or_default();
            if !tb.0.is_null() {
                toolbars.push(tb);
            }
        }
    }
    let overflow = FindWindowW(w!("NotifyIconOverflowWindow"), None).unwrap_or_default();
    if !overflow.0.is_null() {
        let tb = FindWindowExW(overflow, None, w!("ToolbarWindow32"), None).unwrap_or_default();
        if !tb.0.is_null() {
            toolbars.push(tb);
        }
    }

    for tb in toolbars {
        let count = SendMessageW(tb, TB_BUTTONCOUNT, WPARAM(0), LPARAM(0)).0 as usize;
        if count == 0 || count > 256 {
            continue;
        }
        let mut explorer_pid = 0u32;
        GetWindowThreadProcessId(tb, Some(&mut explorer_pid));
        if explorer_pid == 0 {
            continue;
        }
        let Ok(proc_handle) = OpenProcess(
            PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE,
            false,
            explorer_pid,
        ) else {
            continue;
        };
        let remote_buf = VirtualAllocEx(
            proc_handle,
            None,
            std::mem::size_of::<TbButton64>(),
            MEM_COMMIT,
            PAGE_READWRITE,
        );
        if remote_buf.is_null() {
            let _ = CloseHandle(proc_handle);
            continue;
        }

        for idx in 0..count {
            let ok =
                SendMessageW(tb, TB_GETBUTTON, WPARAM(idx), LPARAM(remote_buf as isize)).0 != 0;
            if !ok {
                continue;
            }
            let mut btn = TbButton64::default();
            let mut read_bytes = 0usize;
            if ReadProcessMemory(
                proc_handle,
                remote_buf,
                &mut btn as *mut TbButton64 as *mut core::ffi::c_void,
                std::mem::size_of::<TbButton64>(),
                Some(&mut read_bytes),
            )
            .is_err()
                || btn.dw_data == 0
            {
                continue;
            }
            let mut td = TrayData64::default();
            if ReadProcessMemory(
                proc_handle,
                btn.dw_data as *const core::ffi::c_void,
                &mut td as *mut TrayData64 as *mut core::ffi::c_void,
                std::mem::size_of::<TrayData64>(),
                Some(&mut read_bytes),
            )
            .is_err()
                || td.hwnd == 0
            {
                continue;
            }
            let owner_hwnd = HWND(td.hwnd as usize as *mut core::ffi::c_void);
            let mut pid = 0u32;
            GetWindowThreadProcessId(owner_hwnd, Some(&mut pid));
            if pid == 0 {
                continue;
            }
            let exe_lower = query_process_path(pid)
                .map(|p| p.to_ascii_lowercase())
                .unwrap_or_default();
            out.push(NativeTrayIconMeta {
                pid,
                exe_lower,
                hwnd_raw: td.hwnd as usize,
                u_id: td.u_id,
                callback_msg: td.u_callback_message,
                notify_version: 4,
            });
        }

        let _ = VirtualFreeEx(proc_handle, remote_buf, 0, MEM_RELEASE);
        let _ = CloseHandle(proc_handle);
    }

    out
}

/// Sends a real Win32 shell notification area right-click callback (`uCallbackMessage`)
/// directly to the tray host HWND so apps like Steam/Discord/VPN open their native menu.
pub fn trigger_native_tray_context_menu(item: &TrayAppItem, x: i32, y: i32) -> bool {
    if item.hwnd_raw == 0 || item.callback_msg == 0 {
        return false;
    }
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, SetForegroundWindow,
        };
        let hwnd = HWND(item.hwnd_raw as *mut core::ffi::c_void);
        if hwnd.0.is_null() {
            return false;
        }
        if item.pid != 0 {
            let _ = AllowSetForegroundWindow(item.pid);
        }
        let _ = SetForegroundWindow(hwnd);
        if item.notify_version >= 4 {
            let packed_xy = ((y as u16 as usize) << 16) | (x as u16 as usize);
            let _ = PostMessageW(
                hwnd,
                item.callback_msg,
                WPARAM(packed_xy),
                LPARAM(((item.u_id as isize) << 16) | (WM_RBUTTONUP as isize)),
            );
            let _ = PostMessageW(
                hwnd,
                item.callback_msg,
                WPARAM(packed_xy),
                LPARAM(((item.u_id as isize) << 16) | (WM_CONTEXTMENU as isize)),
            );
        } else {
            let _ = PostMessageW(
                hwnd,
                item.callback_msg,
                WPARAM(item.u_id as usize),
                LPARAM(WM_RBUTTONUP as isize),
            );
            let _ = PostMessageW(
                hwnd,
                item.callback_msg,
                WPARAM(item.u_id as usize),
                LPARAM(WM_CONTEXTMENU as isize),
            );
        }
        true
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y);
        false
    }
}

pub fn open_tray_app_context_menu(hwnd_raw: usize) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if !hwnd.0.is_null() {
            let _ = PostMessageW(hwnd, WM_RBUTTONUP, WPARAM(0), LPARAM(0));
            let _ = PostMessageW(hwnd, WM_CONTEXTMENU, WPARAM(hwnd.0 as usize), LPARAM(0));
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
