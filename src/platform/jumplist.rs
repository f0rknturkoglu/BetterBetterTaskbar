use std::fs;
use std::path::{Path, PathBuf};
use windows::core::{Interface, HSTRING, PWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpListCategory {
    Pinned,
    Recent,
    Task,
}

#[derive(Debug, Clone)]
pub struct JumpListEntry {
    pub title: String,
    pub target_path: String,
    pub arguments: String,
    pub is_pinned: bool,
    pub category: JumpListCategory,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestListRecord {
    pub entry_id: u32,
    pub pin_pos: i32,
    pub title: String,
}

/// Parses Windows Jump List `DestList` binary stream records (supports v1 and v3/v4 headers).
pub fn parse_destlist_bytes(bytes: &[u8]) -> Vec<DestListRecord> {
    if bytes.len() < 32 {
        return Vec::new();
    }
    let version = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let entry_count = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let mut records = Vec::new();
    let mut off = 32usize;
    let fixed_len = if version >= 3 { 130usize } else { 114usize };

    for _ in 0..entry_count.min(256) {
        if off + fixed_len > bytes.len() {
            break;
        }
        let entry_id = u32::from_le_bytes([
            bytes[off + 88],
            bytes[off + 89],
            bytes[off + 90],
            bytes[off + 91],
        ]);
        let pin_pos = i32::from_le_bytes([
            bytes[off + 108],
            bytes[off + 109],
            bytes[off + 110],
            bytes[off + 111],
        ]);
        let char_len_off = if version >= 3 { off + 128 } else { off + 112 };
        let char_len = u16::from_le_bytes([bytes[char_len_off], bytes[char_len_off + 1]]) as usize;
        let str_start = char_len_off + 2;
        let str_bytes = char_len.saturating_mul(2);
        if str_start + str_bytes > bytes.len() {
            break;
        }
        let units: Vec<u16> = bytes[str_start..str_start + str_bytes]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let title = String::from_utf16_lossy(&units)
            .trim_matches('\0')
            .to_string();
        records.push(DestListRecord {
            entry_id,
            pin_pos,
            title,
        });
        off = str_start + str_bytes + if version >= 3 { 4 } else { 0 };
    }
    records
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
                        category: JumpListCategory::Recent,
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

            for df in dest_files.into_iter().take(12) {
                if entries.len() >= max_items {
                    break;
                }
                let p = df.path();
                let meta_len = df.metadata().map(|m| m.len()).unwrap_or(0);
                if meta_len == 0 || meta_len > 2 * 1024 * 1024 {
                    continue;
                }
                if sub == "AutomaticDestinations" {
                    let ole_items = read_automatic_destinations_ole(&p, &stem);
                    for item in ole_items {
                        if entries.len() >= max_items {
                            break;
                        }
                        let key =
                            format!("{}|{}", item.target_path, item.arguments).to_ascii_lowercase();
                        if seen.insert(key) {
                            entries.push(item);
                        }
                    }
                }
                if entries.len() >= max_items {
                    break;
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
                            is_pinned: sub == "AutomaticDestinations",
                            category: if sub == "CustomDestinations" {
                                JumpListCategory::Task
                            } else {
                                JumpListCategory::Recent
                            },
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

fn read_automatic_destinations_ole(path: &Path, stem: &str) -> Vec<JumpListEntry> {
    let mut out = Vec::new();
    unsafe {
        use windows::Win32::System::Com::StructuredStorage::StgOpenStorage;
        use windows::Win32::System::Com::{STGM_READ, STGM_SHARE_DENY_WRITE};
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let hpath = HSTRING::from(path.to_string_lossy().as_ref());
        let Ok(stg) = StgOpenStorage(&hpath, None, STGM_READ | STGM_SHARE_DENY_WRITE, None, 0)
        else {
            return out;
        };
        let Ok(dest_stream) = stg.OpenStream(
            windows::core::w!("DestList"),
            None,
            STGM_READ | STGM_SHARE_DENY_WRITE,
            0,
        ) else {
            return out;
        };
        let mut buf = vec![0u8; 64 * 1024];
        let mut read = 0u32;
        if dest_stream
            .Read(
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                buf.len() as u32,
                Some(&mut read),
            )
            .is_err()
            || read < 32
        {
            return out;
        }
        buf.truncate(read as usize);
        let records = parse_destlist_bytes(&buf);
        for rec in records {
            let stream_name = HSTRING::from(format!("{:x}", rec.entry_id));
            let Ok(entry_stream) =
                stg.OpenStream(&stream_name, None, STGM_READ | STGM_SHARE_DENY_WRITE, 0)
            else {
                continue;
            };
            let mut sbuf = vec![0u8; 16 * 1024];
            let mut sread = 0u32;
            if entry_stream
                .Read(
                    sbuf.as_mut_ptr() as *mut core::ffi::c_void,
                    sbuf.len() as u32,
                    Some(&mut sread),
                )
                .is_err()
                || sread == 0
            {
                continue;
            }
            sbuf.truncate(sread as usize);
            for target in extract_shelllink_paths_from_bytes(&sbuf) {
                let tlow = target.to_ascii_lowercase();
                if (tlow.contains(stem) || is_associated_doc(stem, &tlow))
                    && Path::new(&target).exists()
                {
                    let is_pinned = rec.pin_pos >= 0;
                    let title = if !rec.title.is_empty() {
                        rec.title.clone()
                    } else {
                        Path::new(&target)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&target)
                            .to_string()
                    };
                    out.push(JumpListEntry {
                        title,
                        target_path: target,
                        arguments: String::new(),
                        is_pinned,
                        category: if is_pinned {
                            JumpListCategory::Pinned
                        } else {
                            JumpListCategory::Recent
                        },
                    });
                    break;
                }
            }
        }
    }
    out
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
