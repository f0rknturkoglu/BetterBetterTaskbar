use std::path::Path;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_SZ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_A, VK_CONTROL, VK_D,
    VK_F4, VK_LEFT, VK_LWIN, VK_N, VK_RIGHT, VK_S, VK_SHIFT, VK_TAB, VK_V,
};
use windows::Win32::UI::Shell::{
    SHEmptyRecycleBinW, SHFileOperationW, SHQueryRecycleBinW, ShellExecuteW, FOF_ALLOWUNDO,
    FOF_NOCONFIRMATION, FOF_SILENT, FO_DELETE, SHERB_NOPROGRESSUI, SHFILEOPSTRUCTW, SHQUERYRBINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsWindowVisible, PostMessageW, SW_SHOW, WM_CLOSE,
};

pub fn open_windows_start() {
    send_key_combo(&[VK_LWIN.0]);
}

pub fn open_windows_search() {
    send_key_combo(&[VK_LWIN.0, VK_S.0]);
}

pub fn open_task_view() {
    send_key_combo(&[VK_LWIN.0, VK_TAB.0]);
}

pub fn switch_virtual_desktop(next: bool) {
    let dir = if next { VK_RIGHT.0 } else { VK_LEFT.0 };
    send_key_combo(&[VK_LWIN.0, VK_CONTROL.0, dir]);
}

pub fn new_virtual_desktop() {
    send_key_combo(&[VK_LWIN.0, VK_CONTROL.0, VK_D.0]);
}

pub fn close_virtual_desktop() {
    send_key_combo(&[VK_LWIN.0, VK_CONTROL.0, VK_F4.0]);
}

pub fn toggle_show_desktop() {
    send_key_combo(&[VK_LWIN.0, VK_D.0]);
}

pub fn open_notifications_center() {
    send_key_combo(&[VK_LWIN.0, VK_N.0]);
}

/// Windows 11 Quick Settings panel (Win+A).
pub fn open_windows_quick_settings() {
    send_key_combo(&[VK_LWIN.0, VK_A.0]);
}

pub fn is_on_screen_keyboard_open() -> bool {
    unsafe {
        FindWindowW(w!("OSKMainClass"), None)
            .is_ok_and(|h| !h.0.is_null() && IsWindowVisible(h).as_bool())
    }
}

pub fn toggle_on_screen_keyboard() {
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("OSKMainClass"), None) {
            if !hwnd.0.is_null() && IsWindowVisible(hwnd).as_bool() {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                return;
            }
        }
        let _ = ShellExecuteW(None, w!("open"), w!("osk.exe"), None, None, SW_SHOW);
    }
}

pub fn open_touch_keyboard() {
    unsafe {
        let _ = ShellExecuteW(None, w!("open"), w!("TabTip.exe"), None, None, SW_SHOW);
    }
}

pub fn lock_workstation() {
    unsafe {
        let _ = windows::Win32::System::Shutdown::LockWorkStation();
    }
}

#[derive(Debug, Clone)]
pub struct RecentFileEntry {
    pub name: String,
    pub path: String,
    pub ext: String,
    pub modified_label: String,
}

pub fn list_recent_files(limit: usize) -> Vec<RecentFileEntry> {
    let Ok(appdata) = std::env::var("APPDATA") else {
        return Vec::new();
    };
    let dir = std::path::PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Recent");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let now = std::time::SystemTime::now();
    let mut rows: Vec<(std::time::SystemTime, RecentFileEntry)> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(stripped) = fname.strip_suffix(".lnk") else {
            continue;
        };
        if stripped.is_empty() || stripped.starts_with('.') {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        let age_secs = now.duration_since(mtime).map(|d| d.as_secs()).unwrap_or(0);
        let modified_label = if age_secs < 60 {
            "Just now".into()
        } else if age_secs < 3600 {
            format!("{}m ago", age_secs / 60)
        } else if age_secs < 86_400 {
            format!("{}h ago", age_secs / 3600)
        } else {
            format!("{}d ago", age_secs / 86_400)
        };
        let ext = Path::new(stripped)
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.chars().take(4).collect::<String>().to_ascii_uppercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "FILE".into());
        rows.push((
            mtime,
            RecentFileEntry {
                name: stripped.to_string(),
                path: p.to_string_lossy().into_owned(),
                ext,
                modified_label,
            },
        ));
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    rows.into_iter().take(limit).map(|(_, e)| e).collect()
}

pub fn open_recent_files_folder() {
    if let Ok(appdata) = std::env::var("APPDATA") {
        let recent = format!("{appdata}\\Microsoft\\Windows\\Recent");
        open_folder(&recent);
    }
}

pub fn open_clipboard_history() {
    send_key_combo(&[VK_LWIN.0, VK_V.0]);
}

pub fn clear_clipboard() -> bool {
    use windows::Win32::System::DataExchange::EmptyClipboard;
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let ok = EmptyClipboard().is_ok();
        let _ = CloseClipboard();
        ok
    }
}

pub fn open_snipping_tool() {
    send_key_combo(&[VK_LWIN.0, VK_SHIFT.0, VK_S.0]);
}

pub fn open_snipping_tool_app() {
    open_url("ms-screenclip:");
}

pub fn open_screenshots_folder() {
    if let Ok(up) = std::env::var("USERPROFILE") {
        let shots = std::path::PathBuf::from(&up)
            .join("Pictures")
            .join("Screenshots");
        if shots.is_dir() {
            open_folder(&shots.to_string_lossy());
        } else {
            open_folder(&format!("{up}\\Pictures"));
        }
    }
}

/// Samples the pixel color under the cursor, formats `#RRGGBB`, copies it to the clipboard,
/// and returns `(hex, r, g, b)`.
pub fn sample_cursor_pixel_hex() -> Option<(String, u8, u8, u8)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        let hdc = GetDC(None);
        if hdc.0.is_null() {
            return None;
        }
        let color = GetPixel(hdc, pt.x, pt.y);
        let _ = ReleaseDC(None, hdc);
        if color.0 == 0xFFFF_FFFF {
            return None;
        }
        let r = (color.0 & 0xFF) as u8;
        let g = ((color.0 >> 8) & 0xFF) as u8;
        let b = ((color.0 >> 16) & 0xFF) as u8;
        let hex = format!("#{r:02X}{g:02X}{b:02X}");
        let _ = write_clipboard_text(&hex);
        Some((hex, r, g, b))
    }
}

pub fn sleep_workstation() {
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            w!("rundll32.exe"),
            w!("powrprof.dll,SetSuspendState 0,1,0"),
            None,
            SW_SHOW,
        );
    }
}

pub fn restart_workstation() {
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            w!("shutdown.exe"),
            w!("/r /t 0"),
            None,
            SW_SHOW,
        );
    }
}

pub fn shutdown_workstation() {
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            w!("shutdown.exe"),
            w!("/s /t 0"),
            None,
            SW_SHOW,
        );
    }
}

pub fn launch_app_with_arg(exe_path: &str, arg_path: &str) {
    unsafe {
        let exe = HSTRING::from(exe_path);
        let arg = HSTRING::from(format!("\"{arg_path}\""));
        let _ = ShellExecuteW(None, w!("open"), &exe, &arg, None, SW_SHOW);
    }
}

pub fn open_url(url: &str) {
    unsafe {
        let u = HSTRING::from(url);
        let _ = ShellExecuteW(None, w!("open"), &u, None, None, SW_SHOW);
    }
}

/// Registers or removes a Per-User Windows Task Scheduler `ONLOGON` task (`BetterTaskbar_AutoStart`)
/// so BetterTaskbar launches reliably on reboot/login alongside or independently of `HKCU\Run`.
pub fn set_scheduled_task_autostart(enabled: bool) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if enabled {
            let Ok(exe) = std::env::current_exe() else {
                return false;
            };
            let tr = format!("\"{}\"", exe.to_string_lossy());
            std::process::Command::new("schtasks.exe")
                .args([
                    "/Create",
                    "/TN",
                    "BetterTaskbar_AutoStart",
                    "/TR",
                    &tr,
                    "/SC",
                    "ONLOGON",
                    "/RL",
                    "LIMITED",
                    "/F",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .is_ok_and(|s| s.success())
        } else {
            std::process::Command::new("schtasks.exe")
                .args(["/Delete", "/TN", "BetterTaskbar_AutoStart", "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .is_ok_and(|s| s.success())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        false
    }
}

pub fn is_scheduled_task_installed() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("schtasks.exe")
            .args(["/Query", "/TN", "BetterTaskbar_AutoStart"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(not(windows))]
    false
}

/// Puts plain text on the clipboard (CF_UNICODETEXT).
pub fn write_clipboard_text(text: &str) -> bool {
    use windows::Win32::Foundation::GlobalFree;
    use windows::Win32::System::DataExchange::{EmptyClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GMEM_MOVEABLE};
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let mut ok = false;
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
                let _ = GlobalUnlock(h);
                // The clipboard owns the memory once SetClipboardData succeeds.
                ok = SetClipboardData(13, HANDLE(h.0)).is_ok();
            }
            if !ok {
                let _ = GlobalFree(h);
            }
        }
        let _ = CloseClipboard();
        ok
    }
}

/// Safely reads up to `max_chars` of collapsed UTF-16 text from CF_UNICODETEXT clipboard.
pub fn read_clipboard_preview(max_chars: usize) -> String {
    unsafe {
        if OpenClipboard(None).is_err() {
            return String::new();
        }
        let mut out = String::new();
        // CF_UNICODETEXT == 13
        if let Ok(HANDLE(raw)) = GetClipboardData(13) {
            if !raw.is_null() {
                let ptr = GlobalLock(HGLOBAL(raw)) as *const u16;
                if !ptr.is_null() {
                    let mut units = Vec::with_capacity(256);
                    for i in 0..256usize {
                        let ch = *ptr.add(i);
                        if ch == 0 {
                            break;
                        }
                        units.push(ch);
                    }
                    let _ = GlobalUnlock(HGLOBAL(raw));
                    let raw_text = String::from_utf16_lossy(&units);
                    let collapsed: String =
                        raw_text.split_whitespace().collect::<Vec<_>>().join(" ");
                    let count = collapsed.chars().count();
                    if count > max_chars && max_chars > 1 {
                        out = collapsed.chars().take(max_chars - 1).collect();
                        out.push('…');
                    } else {
                        out = collapsed;
                    }
                }
            }
        }
        let _ = CloseClipboard();
        out
    }
}

pub fn open_task_manager() {
    unsafe {
        let _ = ShellExecuteW(None, w!("open"), w!("taskmgr.exe"), None, None, SW_SHOW);
    }
}

pub fn open_ms_settings(uri: &str) {
    unsafe {
        let h = HSTRING::from(uri);
        let _ = ShellExecuteW(None, w!("open"), &h, None, None, SW_SHOW);
    }
}

pub fn open_folder(path: &str) {
    unsafe {
        let h = HSTRING::from(path);
        let _ = ShellExecuteW(None, w!("open"), &h, None, None, SW_SHOW);
    }
}

pub fn open_recycle_bin() {
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            w!("explorer.exe"),
            w!("shell:RecycleBinFolder"),
            None,
            SW_SHOW,
        );
    }
}

pub fn query_recycle_bin_items() -> (u64, u64) {
    unsafe {
        let mut info = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        if SHQueryRecycleBinW(None, &mut info).is_ok() {
            return (info.i64NumItems.max(0) as u64, info.i64Size.max(0) as u64);
        }
    }
    (0, 0)
}

/// Empties the recycle bin. Windows shows its own "permanently delete?" confirmation
/// (this used to pass SHERB_NOCONFIRMATION and wipe everything without asking).
pub fn empty_recycle_bin() -> bool {
    unsafe { SHEmptyRecycleBinW(None, None, SHERB_NOPROGRESSUI).is_ok() }
}

/// One item sitting in the recycle bin.
#[derive(Debug, Clone)]
pub struct RecycledItem {
    /// Where the file lived before it was deleted.
    pub original: std::path::PathBuf,
    /// The `$R…` file holding the content (used for its icon).
    pub data_path: std::path::PathBuf,
    pub deleted: std::time::SystemTime,
}

/// Newest recycle-bin items of the current user across all drives, parsed from the
/// `$I…` metadata files (Vista–8 v1 and Windows 10+ v2 formats).
pub fn list_recycled_items(max: usize) -> Vec<RecycledItem> {
    let mut out = Vec::new();
    for letter in b'A'..=b'Z' {
        let root = format!("{}:\\$Recycle.Bin", letter as char);
        let Ok(sids) = std::fs::read_dir(&root) else {
            continue;
        };
        for sid in sids.flatten() {
            // Other users' bins are access-denied; read_dir simply fails for them.
            let Ok(entries) = std::fs::read_dir(sid.path()) else {
                continue;
            };
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let Some(suffix) = name.strip_prefix("$I") else {
                    continue;
                };
                let Ok(bytes) = std::fs::read(e.path()) else {
                    continue;
                };
                let Some((original, deleted)) = parse_recycle_info(&bytes) else {
                    continue;
                };
                let data_path = sid.path().join(format!("$R{suffix}"));
                if !data_path.exists() {
                    continue;
                }
                out.push(RecycledItem {
                    original,
                    data_path,
                    deleted,
                });
            }
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.deleted));
    out.truncate(max);
    out
}

fn parse_recycle_info(b: &[u8]) -> Option<(std::path::PathBuf, std::time::SystemTime)> {
    if b.len() < 24 {
        return None;
    }
    let version = u64::from_le_bytes(b[0..8].try_into().ok()?);
    let filetime = u64::from_le_bytes(b[16..24].try_into().ok()?);
    let utf16: Vec<u16> = match version {
        1 => b
            .get(24..24 + 520)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect(),
        2 => {
            let len = u32::from_le_bytes(b.get(24..28)?.try_into().ok()?) as usize;
            b.get(28..28 + len * 2)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect()
        }
        _ => return None,
    };
    let end = utf16.iter().position(|&c| c == 0).unwrap_or(utf16.len());
    let path = String::from_utf16_lossy(&utf16[..end]);
    // FILETIME (100ns since 1601) -> UNIX time.
    let secs = (filetime / 10_000_000).checked_sub(11_644_473_600)?;
    Some((
        std::path::PathBuf::from(path),
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs),
    ))
}

pub fn send_file_to_recycle_bin(path: &Path) -> bool {
    let mut wide: Vec<u16> = path.to_string_lossy().encode_utf16().collect();
    wide.push(0);
    wide.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0) as u16,
        ..Default::default()
    };
    unsafe { SHFileOperationW(&mut op) == 0 }
}

pub fn copy_file_to_desktop(src: &Path) -> bool {
    let Ok(userprofile) = std::env::var("USERPROFILE") else {
        return false;
    };
    let Some(name) = src.file_name() else {
        return false;
    };
    let dest = Path::new(&userprofile).join("Desktop").join(name);
    std::fs::copy(src, dest).is_ok()
}

pub fn set_startup_enabled(enabled: bool) {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_err()
        {
            return;
        }
        if enabled {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = format!("\"{}\"", exe.to_string_lossy());
                let mut wide: Vec<u16> = cmd.encode_utf16().collect();
                wide.push(0);
                let bytes = std::slice::from_raw_parts(
                    wide.as_ptr() as *const u8,
                    wide.len() * std::mem::size_of::<u16>(),
                );
                let _ = RegSetValueExW(hkey, w!("BetterTaskbar"), 0, REG_SZ, Some(bytes));
            }
        } else {
            let _ = RegDeleteValueW(hkey, w!("BetterTaskbar"));
        }
        let _ = RegCloseKey(hkey);
    }
}

pub(crate) fn send_key_combo(vks: &[u16]) {
    unsafe {
        let mut inputs = Vec::with_capacity(vks.len() * 2);
        for &vk in vks {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(vk),
                        ..Default::default()
                    },
                },
            });
        }
        for &vk in vks.iter().rev() {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(vk),
                        dwFlags: KEYEVENTF_KEYUP,
                        ..Default::default()
                    },
                },
            });
        }
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}
