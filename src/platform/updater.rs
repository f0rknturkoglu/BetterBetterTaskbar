use crate::platform::http::https_get;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub html_url: String,
    pub exe_download_url: Option<String>,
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
    let exe_download_url = v.get("assets").and_then(|a| a.as_array()).and_then(|arr| {
        arr.iter().find_map(|asset| {
            let name = asset.get("name")?.as_str()?;
            if name.to_ascii_lowercase().ends_with(".exe") {
                asset
                    .get("browser_download_url")
                    .and_then(|u| u.as_str())
                    .map(|s| s.to_string())
            } else {
                None
            }
        })
    });
    Some(ReleaseInfo {
        tag,
        version,
        html_url,
        exe_download_url,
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
