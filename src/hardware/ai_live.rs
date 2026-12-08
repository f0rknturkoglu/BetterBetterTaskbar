//! Real (provider-reported) AI quota sources.
//!
//! * Antigravity: the running app's local language server answers `GetUserStatus`
//!   with per-model `remainingFraction` / `resetTime`. Its port and per-launch CSRF
//!   token are in `~/.gemini/antigravity/daemon/hub_<port>.json`; the request only
//!   ever goes to 127.0.0.1.
//! * Claude: the subscription's own usage endpoint, authorised with the Claude Code
//!   CLI sign-in (`~/.claude/.credentials.json`). Without that sign-in, the only
//!   exact signal is a "limit reached" event that Claude Code writes into its
//!   transcripts, which carries the reset time.
//!
//! Nothing here writes, refreshes or logs credentials.

use chrono::DateTime;
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

/// One shared quota pool (several models draw from it).
#[derive(Debug, Clone, PartialEq)]
pub struct QuotaPool {
    /// 0..100, how much of the pool is used.
    pub used_pct: f32,
    /// Unix seconds when the pool refills.
    pub reset_epoch: Option<i64>,
    /// How many models draw from this pool.
    pub models: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AntigravityStatus {
    /// Gemini-family models (includes Argon / Orchestrator variants).
    pub gemini: Option<QuotaPool>,
    /// Anthropic + open-weight (GPT-OSS) models.
    pub claude: Option<QuotaPool>,
    /// "Google AI Pro", "Pro", ...
    pub plan: String,
}

fn home() -> Option<PathBuf> {
    std::env::var("USERPROFILE").ok().map(PathBuf::from)
}

fn parse_rfc3339(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp())
}

fn merge(pool: &mut Option<QuotaPool>, remaining: f64, reset: Option<i64>) {
    let used = ((1.0 - remaining.clamp(0.0, 1.0)) * 100.0) as f32;
    match pool {
        Some(p) => {
            // Several models share one pool; take the tightest reading.
            if used > p.used_pct {
                p.used_pct = used;
            }
            p.reset_epoch = match (p.reset_epoch, reset) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            p.models += 1;
        }
        None => {
            *pool = Some(QuotaPool {
                used_pct: used,
                reset_epoch: reset,
                models: 1,
            })
        }
    }
}

/// Parses a `GetUserStatus` response. `argon` decides whether the Argon models
/// (which leave soon) count toward the Gemini pool.
pub fn parse_antigravity_status(
    v: &Value,
    want_gemini: bool,
    want_claude: bool,
    want_argon: bool,
) -> Option<AntigravityStatus> {
    let us = v.get("userStatus")?;
    let configs = us
        .pointer("/cascadeModelConfigData/clientModelConfigs")?
        .as_array()?;
    let mut gemini = None;
    let mut claude = None;
    for m in configs {
        let Some(q) = m.get("quotaInfo") else {
            continue;
        };
        // A missing fraction means a full pool.
        let remaining = q
            .get("remainingFraction")
            .and_then(|x| x.as_f64())
            .unwrap_or(1.0);
        let reset = q
            .get("resetTime")
            .and_then(|x| x.as_str())
            .and_then(parse_rfc3339);
        let id = m
            .get("modelId")
            .and_then(|x| x.as_str())
            .or_else(|| m.get("label").and_then(|x| x.as_str()))
            .unwrap_or("")
            .to_ascii_lowercase();
        if id.contains("claude") || id.contains("gpt-oss") || id.contains("gpt") {
            if want_claude {
                merge(&mut claude, remaining, reset);
            }
        } else if id.contains("gemini") || id.contains("orchestrator") {
            if id.contains("argon") && !want_argon {
                continue;
            }
            if want_gemini {
                merge(&mut gemini, remaining, reset);
            }
        }
    }
    let plan = us
        .pointer("/userTier/name")
        .and_then(|x| x.as_str())
        .or_else(|| {
            us.pointer("/planStatus/planInfo/planName")
                .and_then(|x| x.as_str())
        })
        .unwrap_or("")
        .to_string();
    if gemini.is_none() && claude.is_none() {
        return None;
    }
    Some(AntigravityStatus {
        gemini,
        claude,
        plan,
    })
}

/// Minimal HTTP/1.1 POST to the loopback interface (no TLS, no proxy).
fn local_post_json(port: u16, path: &str, headers: &[(&str, &str)], body: &str) -> Option<String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(800)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).ok()?;
    let mut raw = Vec::new();
    s.take(8 * 1024 * 1024).read_to_end(&mut raw).ok()?;
    let text = String::from_utf8_lossy(&raw);
    let (head, rest) = text.split_once("\r\n\r\n")?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return None;
    }
    if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        Some(dechunk(rest))
    } else {
        Some(rest.to_string())
    }
}

fn dechunk(mut s: &str) -> String {
    let mut out = String::new();
    while let Some((size_line, rest)) = s.split_once("\r\n") {
        let size = usize::from_str_radix(size_line.trim().split(';').next().unwrap_or("0"), 16)
            .unwrap_or(0);
        if size == 0 || rest.len() < size {
            break;
        }
        out.push_str(&rest[..size]);
        s = rest[size..].trim_start_matches("\r\n");
    }
    out
}

/// Asks the running Antigravity for its quota. `None` when it is not running.
pub fn query_antigravity(
    want_gemini: bool,
    want_claude: bool,
    want_argon: bool,
) -> Option<AntigravityStatus> {
    let dir = home()?.join(".gemini").join("antigravity").join("daemon");
    let mut hubs: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            n.starts_with("hub_") && n.ends_with(".json")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    // Newest first; older files are left behind by earlier launches.
    hubs.sort_by_key(|h| std::cmp::Reverse(h.0));
    let body =
        r#"{"metadata":{"ideName":"antigravity","extensionName":"antigravity","locale":"en"}}"#;
    for (_, p) in hubs.into_iter().take(3) {
        let Ok(raw) = std::fs::read_to_string(&p) else {
            continue;
        };
        let Ok(hub) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some(port) = hub.get("httpPort").and_then(|x| x.as_u64()) else {
            continue;
        };
        let Some(csrf) = hub.get("csrfToken").and_then(|x| x.as_str()) else {
            continue;
        };
        let Some(resp) = local_post_json(
            port as u16,
            "/exa.language_server_pb.LanguageServerService/GetUserStatus",
            &[
                ("Connect-Protocol-Version", "1"),
                ("X-Codeium-Csrf-Token", csrf),
            ],
            body,
        ) else {
            continue;
        };
        if let Ok(v) = serde_json::from_str::<Value>(&resp) {
            if let Some(st) = parse_antigravity_status(&v, want_gemini, want_claude, want_argon) {
                return Some(st);
            }
        }
    }
    None
}

/// Whether Antigravity is installed for this user (it may not be running).
pub fn antigravity_installed() -> bool {
    home().is_some_and(|h| h.join(".gemini").join("antigravity").is_dir())
}

// ---------------------------------------------------------------- Claude

#[derive(Debug, Clone, PartialEq)]
pub struct ClaudeUsage {
    pub five_hour_pct: f32,
    pub five_hour_reset: Option<i64>,
    pub seven_day_pct: f32,
    pub seven_day_reset: Option<i64>,
}

/// Parses the subscription usage response (`utilization` is 0..100).
pub fn parse_claude_usage(raw: &str) -> Option<ClaudeUsage> {
    let v: Value = serde_json::from_str(raw).ok()?;
    let window = |k: &str| -> Option<(f32, Option<i64>)> {
        let w = v.get(k)?;
        if w.is_null() {
            return None;
        }
        let pct = w.get("utilization").and_then(|x| x.as_f64())? as f32;
        let reset = w
            .get("resets_at")
            .and_then(|x| x.as_str())
            .and_then(parse_rfc3339);
        Some((pct.clamp(0.0, 100.0), reset))
    };
    let (five, five_r) = window("five_hour")?;
    let (seven, seven_r) = window("seven_day").unwrap_or((0.0, None));
    Some(ClaudeUsage {
        five_hour_pct: five,
        five_hour_reset: five_r,
        seven_day_pct: seven,
        seven_day_reset: seven_r,
    })
}

/// Claude Code CLI access token, if signed in and not expired.
fn claude_cli_token(now_epoch: i64) -> Option<String> {
    let raw = std::fs::read_to_string(home()?.join(".claude").join(".credentials.json")).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let o = v.get("claudeAiOauth")?;
    let token = o.get("accessToken")?.as_str()?.trim();
    if token.is_empty() {
        return None;
    }
    if let Some(exp_ms) = o.get("expiresAt").and_then(|x| x.as_i64()) {
        if exp_ms / 1000 <= now_epoch + 30 {
            // Expired: refreshing would rewrite Claude Code's credentials; leave that
            // to Claude Code itself.
            return None;
        }
    }
    Some(token.to_string())
}

/// Subscription usage straight from Anthropic, when the CLI sign-in is present.
pub fn query_claude_usage(now_epoch: i64) -> Option<ClaudeUsage> {
    let token = claude_cli_token(now_epoch)?;
    let hdr = format!(
        "Authorization: Bearer {token}\r\nanthropic-beta: oauth-2025-04-20\r\nAccept: application/json\r\n"
    );
    let raw = crate::platform::http::https_get("api.anthropic.com", "/api/oauth/usage", Some(&hdr))
        .ok()?;
    parse_claude_usage(&raw)
}

/// "Pro", "Max 5x", "Team", ... from Claude Code's cached account profile.
pub fn claude_plan_label() -> Option<String> {
    let raw = std::fs::read_to_string(home()?.join(".claude.json")).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let acc = v.get("oauthAccount")?;
    let tier = acc
        .get("organizationRateLimitTier")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    let org = acc
        .get("organizationType")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    Some(
        if tier.contains("max_20x") {
            "Max 20x"
        } else if tier.contains("max_5x") || org.contains("max") {
            "Max 5x"
        } else if org.contains("pro") {
            "Pro"
        } else if org.contains("team") {
            "Team"
        } else if org.contains("enterprise") {
            "Enterprise"
        } else {
            return None;
        }
        .to_string(),
    )
}

/// A limit Claude Code hit and is still waiting out: (window, reset epoch).
/// Read from the newest "rate_limit_info" event in recent transcripts.
pub fn parse_claude_limit_events<'a, I>(lines: I, now_epoch: i64) -> Option<(String, i64)>
where
    I: IntoIterator<Item = &'a str>,
{
    let mut best: Option<(String, i64)> = None;
    for line in lines {
        if !line.contains("rate_limit_info") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(info) = v.pointer("/apiErrorParams/rate_limit_info") else {
            continue;
        };
        if info.get("status").and_then(|x| x.as_str()) != Some("rejected") {
            continue;
        }
        let Some(reset) = info.get("resetsAt").and_then(|x| x.as_i64()) else {
            continue;
        };
        if reset <= now_epoch {
            continue;
        }
        let kind = info
            .get("rateLimitType")
            .and_then(|x| x.as_str())
            .unwrap_or("five_hour")
            .to_string();
        if best.as_ref().is_none_or(|(_, r)| reset > *r) {
            best = Some((kind, reset));
        }
    }
    best
}

/// "2h 27m" until `epoch` (or "now" once passed).
pub fn until_label(epoch: i64, now_epoch: i64) -> String {
    let mins = ((epoch - now_epoch).max(0) + 59) / 60;
    if mins <= 0 {
        "now".into()
    } else if mins < 60 {
        format!("{mins}m")
    } else if mins < 48 * 60 {
        format!("{}h {:02}m", mins / 60, mins % 60)
    } else {
        format!("{}d {}h", mins / 1440, (mins % 1440) / 60)
    }
}

/// Local clock time of `epoch` ("16:52").
pub fn clock_label(epoch: i64) -> String {
    use chrono::{Local, TimeZone};
    Local
        .timestamp_opt(epoch, 0)
        .single()
        .map(|t| t.format("%H:%M").to_string())
        .unwrap_or_default()
}
