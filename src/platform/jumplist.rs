use std::fs;
use std::path::{Path, PathBuf};
use windows::core::{Interface, HSTRING, PWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

#[derive(Debug, Clone)]
pub struct JumpListEntry {
    pub title: String,
    pub target_path: String,
    pub arguments: String,
    pub is_pinned: bool,
}

/// Resolves a `.lnk` Windows shortcut to `(target_path, arguments)`.
pub fn resolve_shortcut(lnk_path: &Path) -> Option<(String, String)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        let hpath = HSTRING::from(lnk_path.to_string_lossy().as_ref());
        persist.Load(&hpath, STGM_READ).ok()?;

        let mut target_buf = [0u16; 1024];
        if link
            .GetPath(&mut target_buf, std::ptr::null_mut(), 0)
            .is_err()
        {
            return None;
        }
        let tlen = target_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(target_buf.len());
        let target = String::from_utf16_lossy(&target_buf[..tlen]);
        if target.is_empty() {
            return None;
        }

        let mut arg_buf = [0u16; 1024];
        let _ = link.GetArguments(&mut arg_buf);
        let alen = arg_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(arg_buf.len());
        let args = String::from_utf16_lossy(&arg_buf[..alen]);

        Some((target, args))
    }
}

/// Imports pinned applications from Windows Taskbar's User Pinned folder.
pub fn import_windows_taskbar_pins() -> Vec<String> {
    let mut pins = Vec::new();
    let Ok(appdata) = std::env::var("APPDATA") else {
        return pins;
    };
    let dir = PathBuf::from(appdata)
        .join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar");
    let Ok(entries) = fs::read_dir(dir) else {
        return pins;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            if let Some((target, _)) = resolve_shortcut(&path) {
                if Path::new(&target).exists()
                    && !pins
                        .iter()
                        .any(|p: &String| p.eq_ignore_ascii_case(&target))
                {
                    pins.push(target);
                }
            }
        }
    }
    pins
}

/// Discovers recent documents / jump list items for an executable from both
/// `.automaticDestinations-ms` / `.customDestinations-ms` jump-list streams and `Windows\Recent\*.lnk`.
pub fn get_jump_list_entries(exe_name: &str, max_items: usize) -> Vec<JumpListEntry> {
    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let Ok(appdata) = std::env::var("APPDATA") else {
        return entries;
    };
    let recent_root = PathBuf::from(&appdata).join("Microsoft\\Windows\\Recent");
    let stem = Path::new(exe_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(exe_name)
        .to_ascii_lowercase();

    // 1. Scan recent Windows\Recent\*.lnk items
    if let Ok(read_dir) = fs::read_dir(&recent_root) {
        let mut files: Vec<_> = read_dir
            .flatten()
            .filter(|e| {
                e.path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
            })
            .collect();
        files.sort_by_key(|e| {
            e.metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
        });
        files.reverse();

        for file in files {
            if entries.len() >= max_items {
                break;
            }
            let path = file.path();
            if let Some((target, args)) = resolve_shortcut(&path) {
                let tlow = target.to_ascii_lowercase();
                let title = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Document")
                    .trim_end_matches(".lnk")
                    .to_string();
                if (tlow.contains(&stem) || is_associated_doc(&stem, &tlow)) && seen.insert(tlow) {
                    entries.push(JumpListEntry {
                        title,
                        target_path: target,
                        arguments: args,
                        is_pinned: false,
                    });
                }
            }
        }
    }

    // 2. Scan AutomaticDestinations & CustomDestinations binary jump lists
    if entries.len() < max_items {
        for sub in ["AutomaticDestinations", "CustomDestinations"] {
            let dir = recent_root.join(sub);
            let Ok(rd) = fs::read_dir(&dir) else {
                continue;
            };
            let mut dest_files: Vec<_> = rd.flatten().collect();
            dest_files.sort_by_key(|e| {
                e.metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
            });
            dest_files.reverse();

            for df in dest_files.into_iter().take(10) {
                if entries.len() >= max_items {
                    break;
                }
                let p = df.path();
                let meta_len = df.metadata().map(|m| m.len()).unwrap_or(0);
                if meta_len == 0 || meta_len > 1_048_576 {
                    continue;
                }
                let Ok(bytes) = fs::read(&p) else {
                    continue;
                };
                for target in extract_shelllink_paths_from_bytes(&bytes) {
                    if entries.len() >= max_items {
                        break;
                    }
                    let tlow = target.to_ascii_lowercase();
                    if (tlow.contains(&stem) || is_associated_doc(&stem, &tlow))
                        && Path::new(&target).exists()
                        && seen.insert(tlow)
                    {
                        let title = Path::new(&target)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&target)
                            .to_string();
                        entries.push(JumpListEntry {
                            title,
                            target_path: target,
                            arguments: String::new(),
                            is_pinned: true,
                        });
                    }
                }
            }
        }
    }
    let _ = PWSTR::null();
    entries
}

/// Safely extracts local Windows file/folder paths (`C:\...`) encoded as ASCII or UTF-16LE
/// from Jump List binary compound streams without unsafe casts or external parsers.
pub fn extract_shelllink_paths_from_bytes(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();

    // UTF-16LE `X:\` scan
    let mut i = 0usize;
    while i + 8 <= bytes.len() {
        let ch = bytes[i];
        if bytes[i + 1] == 0
            && ch.is_ascii_alphabetic()
            && bytes[i + 2] == b':'
            && bytes[i + 3] == 0
            && bytes[i + 4] == b'\\'
            && bytes[i + 5] == 0
        {
            let mut units = Vec::new();
            let mut j = i;
            while j + 1 < bytes.len() && units.len() < 260 {
                let u = u16::from_le_bytes([bytes[j], bytes[j + 1]]);
                if u == 0 || u < 0x20 || u == 0x7F {
                    break;
                }
                units.push(u);
                j += 2;
            }
            if units.len() >= 4 {
                if let Ok(s) = String::from_utf16(&units) {
                    if is_plausible_path(&s) && seen.insert(s.to_ascii_lowercase()) {
                        out.push(s);
                    }
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }

    // ASCII `X:\` scan
    let mut k = 0usize;
    while k + 4 <= bytes.len() {
        if bytes[k].is_ascii_alphabetic() && bytes[k + 1] == b':' && bytes[k + 2] == b'\\' {
            let mut end = k + 3;
            while end < bytes.len() && end - k < 260 {
                let b = bytes[end];
                if !(0x20..=0x7E).contains(&b) {
                    break;
                }
                end += 1;
            }
            if end - k >= 5 {
                if let Ok(s) = std::str::from_utf8(&bytes[k..end]) {
                    if is_plausible_path(s) && seen.insert(s.to_ascii_lowercase()) {
                        out.push(s.to_string());
                    }
                }
            }
            k = end;
            continue;
        }
        k += 1;
    }

    out
}

fn is_plausible_path(s: &str) -> bool {
    let low = s.to_ascii_lowercase();
    !s.contains('"')
        && !s.contains('<')
        && !s.contains('>')
        && !low.contains("\\windows\\")
        && !low.contains("\\system32\\")
        && s.len() > 4
}

fn is_associated_doc(exe_stem: &str, target_lower: &str) -> bool {
    match exe_stem {
        "code" | "cursor" | "windsurf" => true,
        "notepad" | "notepad++" => {
            target_lower.ends_with(".txt")
                || target_lower.ends_with(".md")
                || target_lower.ends_with(".json")
        }
        "winword" => target_lower.ends_with(".docx") || target_lower.ends_with(".doc"),
        "excel" => target_lower.ends_with(".xlsx") || target_lower.ends_with(".csv"),
        "chrome" | "msedge" | "firefox" => {
            target_lower.ends_with(".pdf") || target_lower.ends_with(".html")
        }
        _ => false,
    }
}
