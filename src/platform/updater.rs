use crate::platform::http::{https_download_url_bytes, https_get};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub html_url: String,
    pub exe_download_url: Option<String>,
    pub installer_download_url: Option<String>,
    pub checksums_url: Option<String>,
    pub notes: String,
}

fn parse_semver_tuple(raw: &str) -> (u64, u64, u64) {
    let cleaned = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("0");
    let mut parts = cleaned.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// Returns true when `latest` (e.g. "v0.2.0") is strictly newer than `current` ("0.1.0").
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    parse_semver_tuple(latest) > parse_semver_tuple(current)
}

pub fn parse_github_release_json(json: &str) -> Option<ReleaseInfo> {
    let v: Value = serde_json::from_str(json).ok()?;
    let tag = v.get("tag_name")?.as_str()?.trim().to_string();
    if tag.is_empty() {
        return None;
    }
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    let html_url = v
        .get("html_url")
        .and_then(|s| s.as_str())
        .unwrap_or("https://github.com/f0rknturkoglu/BetterBetterTaskbar/releases")
        .to_string();
    let notes = v
        .get("body")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .lines()
        .take(4)
        .collect::<Vec<_>>()
        .join(" ");

    let mut exe_download_url = None;
    let mut installer_download_url = None;
    let mut checksums_url = None;

    if let Some(arr) = v.get("assets").and_then(|a| a.as_array()) {
        for asset in arr {
            let Some(name) = asset.get("name").and_then(|n| n.as_str()) else {
                continue;
            };
            let Some(dl) = asset.get("browser_download_url").and_then(|u| u.as_str()) else {
                continue;
            };
            let low = name.to_ascii_lowercase();
            if low == "sha256sums.txt" {
                checksums_url = Some(dl.to_string());
            } else if low.contains("setup") && low.ends_with(".exe") {
                installer_download_url = Some(dl.to_string());
            } else if low.ends_with(".exe") && exe_download_url.is_none() {
                exe_download_url = Some(dl.to_string());
            }
        }
    }

    Some(ReleaseInfo {
        tag,
        version,
        html_url,
        exe_download_url,
        installer_download_url,
        checksums_url,
        notes,
    })
}

pub fn check_latest_release() -> Result<ReleaseInfo, String> {
    let body = https_get(
        "api.github.com",
        "/repos/f0rknturkoglu/BetterBetterTaskbar/releases/latest",
        Some("Accept: application/vnd.github+json\r\n"),
    )?;
    parse_github_release_json(&body)
        .ok_or_else(|| "No published GitHub Release found yet".to_string())
}

/// Pure-Rust RFC 6234 SHA-256 digest (hex lowercase, zero dependencies).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in w[..16].iter_mut().enumerate() {
            let b = &chunk[i * 4..i * 4 + 4];
            *word = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

pub fn parse_sha256sums(text: &str, filename: &str) -> Option<String> {
    let want = filename.trim().to_ascii_lowercase();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        let cleaned = name.trim_start_matches('*').to_ascii_lowercase();
        if hash.len() == 64 && (cleaned == want || cleaned.ends_with(&format!("/{want}"))) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn verify_bytes_sha256(bytes: &[u8], expected_hex: &str) -> bool {
    sha256_hex(bytes).eq_ignore_ascii_case(expected_hex.trim())
}

/// Downloads the release `.exe`, validates PE signature + SHA-256 (when `SHA256SUMS.txt` is published),
/// and writes `%TEMP%\bbtaskbar-staged-update.exe`.
pub fn download_and_stage_update(rel: &ReleaseInfo) -> Result<PathBuf, String> {
    let url = rel
        .exe_download_url
        .as_deref()
        .ok_or_else(|| "Release has no standalone bettertaskbar.exe asset".to_string())?;
    let bytes = https_download_url_bytes(url)?;
    if bytes.len() < 64 * 1024 || !bytes.starts_with(b"MZ") {
        return Err("Downloaded binary is not a valid Windows executable".into());
    }
    if let Some(sums_url) = rel.checksums_url.as_deref() {
        let sums_bytes = https_download_url_bytes(sums_url)?;
        let sums_txt = String::from_utf8_lossy(&sums_bytes);
        let asset_name = url.rsplit('/').next().unwrap_or("bettertaskbar.exe");
        if let Some(expected) = parse_sha256sums(&sums_txt, asset_name) {
            if !verify_bytes_sha256(&bytes, &expected) {
                return Err("SHA-256 verification failed for downloaded update".into());
            }
        }
    }
    let staged = std::env::temp_dir().join("bbtaskbar-staged-update.exe");
    std::fs::write(&staged, &bytes).map_err(|e| format!("Failed staging update: {e}"))?;
    Ok(staged)
}

/// Launches the staged copy in `--apply-update` mode so the running exe can exit and be replaced atomically.
pub fn spawn_apply_update(staged: &Path, target: &Path) -> Result<(), String> {
    let pid = std::process::id();
    let mut cmd = std::process::Command::new(staged);
    cmd.arg("--apply-update")
        .arg(staged)
        .arg(target)
        .arg(pid.to_string());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed spawning updater: {e}"))
}

/// Executed by `--apply-update <staged> <target> <parent_pid>` to atomically swap the executable and relaunch.
pub fn run_apply_update(staged: &Path, target: &Path, parent_pid: u32) -> Result<(), String> {
    for _ in 0..50 {
        if !is_pid_alive(parent_pid) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }

    let backup = target.with_extension("exe.bak");
    if target.exists() {
        let _ = std::fs::remove_file(&backup);
        let _ = std::fs::rename(target, &backup);
    }
    if let Err(e) = std::fs::copy(staged, target) {
        if backup.exists() {
            let _ = std::fs::rename(&backup, target);
        }
        return Err(format!("Failed writing updated binary: {e}"));
    }
    let _ = std::fs::remove_file(&backup);
    let _ = std::process::Command::new(target).spawn();
    Ok(())
}

fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut code = 0u32;
            let alive = GetExitCodeProcess(h, &mut code).is_ok() && code == 259;
            let _ = CloseHandle(h);
            return alive;
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        false
    }
}
