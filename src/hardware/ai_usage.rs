use crate::config::{AiUsageRing, AntigravityGroupsFlags};
use crate::platform::http::https_get;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AiProviderId {
    Claude,
    Codex,
    Antigravity,
    OpenCode,
    Copilot,
    DeepSeek,
    OpenRouter,
    Cursor,
    Gemini,
    Grok,
    ChatGpt,
    Glm,
}

impl AiProviderId {
    pub const ALL: &'static [AiProviderId] = &[
        Self::Claude,
        Self::ChatGpt,
        Self::Gemini,
        Self::Grok,
        Self::Glm,
        Self::Codex,
        Self::Antigravity,
        Self::OpenCode,
        Self::Copilot,
        Self::DeepSeek,
        Self::OpenRouter,
        Self::Cursor,
    ];

    pub fn from_widget_id(id: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|p| p.widget_id().eq_ignore_ascii_case(id))
    }

    pub fn widget_id(self) -> &'static str {
        match self {
            Self::Claude => "AiUsageClaude",
            Self::Codex => "AiUsageCodex",
            Self::Antigravity => "AiUsageAntigravity",
            Self::OpenCode => "AiUsageOpenCode",
            Self::Copilot => "AiUsageCopilot",
            Self::DeepSeek => "AiUsageDeepSeek",
            Self::OpenRouter => "AiUsageOpenRouter",
            Self::Cursor => "AiUsageCursor",
            Self::Gemini => "AiUsageGemini",
            Self::Grok => "AiUsageGrok",
            Self::ChatGpt => "AiUsageChatGpt",
            Self::Glm => "AiUsageGlm",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
            Self::OpenCode => "OpenCode",
            Self::Copilot => "Copilot",
            Self::DeepSeek => "DeepSeek",
            Self::OpenRouter => "OpenRouter",
            Self::Cursor => "Cursor",
            Self::Gemini => "Gemini",
            Self::Grok => "Grok",
            Self::ChatGpt => "ChatGPT",
            Self::Glm => "GLM",
        }
    }

    pub fn badge_code(self) -> &'static str {
        match self {
            Self::Claude => "CL",
            Self::ChatGpt => "CG",
            Self::Gemini => "GM",
            Self::Grok => "GK",
            Self::Glm => "GL",
            Self::Codex => "CX",
            Self::Antigravity => "AG",
            Self::OpenCode => "OC",
            Self::Copilot => "CP",
            Self::DeepSeek => "DS",
            Self::OpenRouter => "OR",
            Self::Cursor => "CR",
        }
    }

    pub fn brand_color(self) -> crate::theme::ColorRgba {
        use crate::theme::ColorRgba;
        const fn rgb(r: u8, g: u8, b: u8) -> ColorRgba {
            ColorRgba::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
        }
        match self {
            Self::Claude => rgb(217, 119, 87),
            Self::ChatGpt => rgb(16, 163, 127),
            Self::Gemini => rgb(66, 133, 244),
            Self::Grok => rgb(148, 163, 184),
            Self::Glm => rgb(99, 102, 241),
            Self::Codex => rgb(34, 197, 94),
            Self::Antigravity => rgb(139, 92, 246),
            Self::OpenCode => rgb(245, 158, 11),
            Self::Copilot => rgb(56, 189, 248),
            Self::DeepSeek => rgb(59, 130, 246),
            Self::OpenRouter => rgb(236, 72, 153),
            Self::Cursor => rgb(6, 182, 212),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AiQuotaInfo {
    pub provider: AiProviderId,
    /// The percentages come from the provider itself (or a hard limit it reported).
    /// When false they are unknown and must not be shown as a quota.
    pub exact: bool,
    pub configured: bool,
    pub session_used_pct: f32,
    pub weekly_used_pct: f32,
    pub reset_countdown: String,
    pub detail_lines: Vec<String>,
}

impl AiQuotaInfo {
    /// A real quota figure is available (not just "signed in").
    pub fn known(&self) -> bool {
        self.configured && self.exact
    }

    /// Names of the two bars. Antigravity's are its two model pools, not time
    /// windows.
    pub fn bar_labels(&self) -> (&'static str, &'static str) {
        match self.provider {
            AiProviderId::Antigravity => ("Gemini", "Claude"),
            // One shared pool (as reported by Antigravity): a single bar.
            AiProviderId::Gemini => ("Quota", ""),
            _ => ("5h", "7d"),
        }
    }

    pub fn ring_percent(&self, mode: AiUsageRing) -> f32 {
        match mode {
            AiUsageRing::Session => self.session_used_pct,
            AiUsageRing::Weekly => self.weekly_used_pct,
            AiUsageRing::Highest => self.session_used_pct.max(self.weekly_used_pct),
        }
    }
}

pub struct AiUsageService;

impl AiUsageService {
    /// Queries all 12 AI providers using read-only local credential & transcript inspection.
    pub fn query_all(ag_groups: AntigravityGroupsFlags) -> Vec<AiQuotaInfo> {
        AiProviderId::ALL
            .iter()
            .map(|&p| Self::query_provider(p, ag_groups))
            .collect()
    }

    /// Performs strictly read-only local credential & transcript inspection without modifying, logging, or exporting secrets.
    pub fn query_provider(
        provider: AiProviderId,
        ag_groups: AntigravityGroupsFlags,
    ) -> AiQuotaInfo {
        let now_epoch = Utc::now().timestamp();
        match provider {
            AiProviderId::Claude => return query_claude_local(now_epoch),
            AiProviderId::Codex | AiProviderId::ChatGpt => {
                return query_codex_local(provider, now_epoch);
            }
            AiProviderId::Gemini => return query_gemini_local(now_epoch, ag_groups),
            AiProviderId::Antigravity => return query_antigravity_local(now_epoch, ag_groups),
            AiProviderId::OpenCode => return query_opencode_local(now_epoch),
            AiProviderId::Copilot => return query_copilot_local(),
            AiProviderId::Cursor => return query_cursor_local(now_epoch),
            AiProviderId::OpenRouter => {
                if let Some(info) = query_openrouter_balance() {
                    return info;
                }
            }
            AiProviderId::DeepSeek => {
                if let Some(info) = query_deepseek_balance() {
                    return info;
                }
            }
            AiProviderId::Grok => return query_grok_local(now_epoch),
            AiProviderId::Glm => return query_glm_local(now_epoch),
        }

        let configured = has_local_credentials(provider);
        let mut details = Vec::new();
        if provider == AiProviderId::Antigravity {
            if ag_groups.gemini {
                details.push("Gemini: Ready".to_string());
            }
            if ag_groups.claude {
                details.push("Claude: Ready".to_string());
            }
            if ag_groups.argon {
                details.push("Argon: Ready".to_string());
            }
        } else if configured {
            details.push("Local session detected".to_string());
        } else {
            details.push("Sign in locally to track quota".to_string());
        }

        AiQuotaInfo {
            provider,
            exact: false,
            configured,
            session_used_pct: 0.0,
            weekly_used_pct: 0.0,
            reset_countdown: if configured {
                "Active".into()
            } else {
                "—".into()
            },
            detail_lines: details,
        }
    }
}

pub fn format_token_count(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{}k", tokens / 1_000)
    } else {
        format!("{tokens}")
    }
}

/// Parses Claude Code / Codex JSONL lines and sums 5-hour and 7-day rolling token totals.
pub fn parse_claude_jsonl_usage<'a, I>(lines: I, now_epoch: i64) -> (u64, u64)
where
    I: IntoIterator<Item = &'a str>,
{
    let mut tok_5h = 0u64;
    let mut tok_7d = 0u64;
    // Claude Code writes one transcript line per content block, each repeating the
    // whole message's usage; count every message once.
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for line in lines {
        let t = line.trim();
        if t.is_empty() || !t.contains("tokens") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(t) else {
            continue;
        };
        if let Some(id) = v.pointer("/message/id").and_then(|x| x.as_str()) {
            if !seen.insert(id.to_string()) {
                continue;
            }
        }
        let ts = v
            .get("timestamp")
            .and_then(|x| x.as_str())
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.timestamp())
            .unwrap_or(now_epoch);
        let age = now_epoch.saturating_sub(ts);
        if age > 7 * 86_400 {
            continue;
        }

        let usage = v
            .pointer("/message/usage")
            .or_else(|| v.pointer("/usage"))
            .or_else(|| v.pointer("/payload/info/last_token_usage"));
        if let Some(u) = usage {
            let sum = u.get("input_tokens").and_then(|x| x.as_u64()).unwrap_or(0)
                + u.get("output_tokens").and_then(|x| x.as_u64()).unwrap_or(0)
                + u.get("cache_creation_input_tokens")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0);
            // Cache reads are re-reads of the same context on every turn; adding
            // them made a quiet hour look like hundreds of millions of tokens.
            if sum > 0 {
                tok_7d = tok_7d.saturating_add(sum);
                if age <= 5 * 3_600 {
                    tok_5h = tok_5h.saturating_add(sum);
                }
            }
        }
    }
    (tok_5h, tok_7d)
}

fn collect_recent_jsonl_files(root: &Path, max_age_days: u64, limit: usize) -> Vec<PathBuf> {
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(max_age_days * 86_400))
        .unwrap_or(SystemTime::UNIX_EPOCH);

    fn walk(dir: &Path, depth: usize, cutoff: SystemTime, out: &mut Vec<(SystemTime, PathBuf)>) {
        if depth > 4 {
            return;
        }
        let Ok(rd) = fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, depth + 1, cutoff, out);
            } else if p.extension().and_then(|s| s.to_str()) == Some("jsonl") {
                if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                    if m >= cutoff {
                        out.push((m, p));
                    }
                }
            }
        }
    }

    walk(root, 0, cutoff, &mut files);
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    files.into_iter().take(limit).map(|(_, p)| p).collect()
}

fn query_claude_local(now_epoch: i64) -> AiQuotaInfo {
    use crate::hardware::ai_live::{
        claude_plan_label, clock_label, parse_claude_limit_events, query_claude_usage, until_label,
    };
    let root = std::env::var("USERPROFILE")
        .ok()
        .map(|u| PathBuf::from(u).join(".claude").join("projects"));
    let configured = std::env::var("USERPROFILE")
        .ok()
        .is_some_and(|u| PathBuf::from(u).join(".claude").exists());

    // Transcript activity (shown as activity, never as a quota) and any limit the
    // subscription reported.
    let mut tok_5h = 0u64;
    let mut tok_7d = 0u64;
    let mut limit: Option<(String, i64)> = None;
    if let Some(dir) = root.filter(|d| d.is_dir()) {
        for f in collect_recent_jsonl_files(&dir, 7, 18) {
            if let Ok(raw) = fs::read_to_string(&f) {
                let (s5, s7) = parse_claude_jsonl_usage(raw.lines(), now_epoch);
                tok_5h = tok_5h.saturating_add(s5);
                tok_7d = tok_7d.saturating_add(s7);
                if let Some(l) = parse_claude_limit_events(raw.lines(), now_epoch) {
                    if limit.as_ref().is_none_or(|(_, r)| l.1 > *r) {
                        limit = Some(l);
                    }
                }
            }
        }
    }
    let plan = claude_plan_label();
    let plan_line = plan
        .as_deref()
        .map(|p| format!("Plan: Claude {p}"))
        .unwrap_or_else(|| "Claude subscription".into());
    let activity = format!(
        "Activity: {} tokens in 5h · {} in 7d",
        format_token_count(tok_5h),
        format_token_count(tok_7d)
    );

    if !configured {
        return AiQuotaInfo {
            provider: AiProviderId::Claude,
            exact: false,
            configured: false,
            session_used_pct: 0.0,
            weekly_used_pct: 0.0,
            reset_countdown: "—".into(),
            detail_lines: vec!["Sign in to Claude Code to track usage".into()],
        };
    }

    // 1) The subscription's own numbers (Claude Code CLI sign-in).
    if let Some(u) = query_claude_usage(now_epoch) {
        let reset = u
            .five_hour_reset
            .map(|r| format!("Resets in {}", until_label(r, now_epoch)))
            .unwrap_or_else(|| "Live".into());
        let mut lines = vec![format!(
            "5h {:.0}%{} · 7d {:.0}%{}",
            u.five_hour_pct,
            u.five_hour_reset
                .map(|r| format!(" (resets {})", clock_label(r)))
                .unwrap_or_default(),
            u.seven_day_pct,
            u.seven_day_reset
                .map(|r| format!(" (resets in {})", until_label(r, now_epoch)))
                .unwrap_or_default(),
        )];
        lines.push(plan_line);
        return AiQuotaInfo {
            provider: AiProviderId::Claude,
            exact: true,
            configured: true,
            session_used_pct: u.five_hour_pct,
            weekly_used_pct: u.seven_day_pct,
            reset_countdown: reset,
            detail_lines: lines,
        };
    }

    // 2) A limit Claude reported and that is still in force: exact, it is full.
    if let Some((kind, reset)) = limit {
        let weekly = kind.contains("seven") || kind.contains("week");
        return AiQuotaInfo {
            provider: AiProviderId::Claude,
            exact: true,
            configured: true,
            session_used_pct: if weekly { 0.0 } else { 100.0 },
            weekly_used_pct: if weekly { 100.0 } else { 0.0 },
            reset_countdown: format!("Resets in {}", until_label(reset, now_epoch)),
            detail_lines: vec![
                format!(
                    "{} limit reached · resets {}",
                    if weekly { "Weekly" } else { "5-hour" },
                    clock_label(reset)
                ),
                plan_line,
            ],
        };
    }

    // 3) No exact figure available: say so instead of inventing a percentage.
    AiQuotaInfo {
        provider: AiProviderId::Claude,
        exact: false,
        configured: true,
        session_used_pct: 0.0,
        weekly_used_pct: 0.0,
        reset_countdown: if tok_5h > 0 {
            format!("{} tok · 5h", format_token_count(tok_5h))
        } else {
            plan.map(|p| format!("Claude {p}"))
                .unwrap_or_else(|| "Ready".into())
        },
        detail_lines: vec![
            activity,
            plan_line,
            "Exact %: sign in once with the Claude Code CLI".into(),
        ],
    }
}

fn query_codex_local(provider: AiProviderId, now_epoch: i64) -> AiQuotaInfo {
    let root = std::env::var("USERPROFILE")
        .ok()
        .map(|u| PathBuf::from(u).join(".codex").join("sessions"));
    let configured = std::env::var("USERPROFILE")
        .ok()
        .is_some_and(|u| PathBuf::from(u).join(".codex").exists());

    let mut tok_5h = 0u64;
    let mut tok_7d = 0u64;
    if let Some(dir) = root.filter(|d| d.is_dir()) {
        for f in collect_recent_jsonl_files(&dir, 7, 15) {
            if let Ok(raw) = fs::read_to_string(&f) {
                let (s5, s7) = parse_claude_jsonl_usage(raw.lines(), now_epoch);
                tok_5h = tok_5h.saturating_add(s5);
                tok_7d = tok_7d.saturating_add(s7);
            }
        }
    }
    let pct_5h = ((tok_5h as f64 / 4_000_000.0) * 100.0).clamp(0.0, 100.0) as f32;
    let pct_7d = ((tok_7d as f64 / 30_000_000.0) * 100.0).clamp(0.0, 100.0) as f32;
    AiQuotaInfo {
        provider,
        exact: false,
        configured,
        session_used_pct: pct_5h,
        weekly_used_pct: pct_7d,
        reset_countdown: if configured {
            format!("{} tok/5h", format_token_count(tok_5h))
        } else {
            "—".into()
        },
        detail_lines: vec![
            format!(
                "5h: {} · 7d: {}",
                format_token_count(tok_5h),
                format_token_count(tok_7d)
            ),
            "Read-only ~/.codex transcripts".into(),
        ],
    }
}

fn query_openrouter_balance() -> Option<AiQuotaInfo> {
    let key = std::env::var("OPENROUTER_API_KEY").ok()?;
    if key.trim().is_empty() {
        return None;
    }
    let hdr = format!("Authorization: Bearer {}\r\n", key.trim());
    let raw = https_get("openrouter.ai", "/api/v1/auth/key", Some(&hdr)).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let data = v.get("data")?;
    let usage = data.get("usage").and_then(|x| x.as_f64()).unwrap_or(0.0);
    let limit = data.get("limit").and_then(|x| x.as_f64());
    let pct = limit
        .filter(|&l| l > 0.0)
        .map(|l| ((usage / l) * 100.0).clamp(0.0, 100.0) as f32)
        .unwrap_or(0.0);
    let summary = match limit {
        Some(l) => format!("${usage:.2} / ${l:.2}"),
        None => format!("Used ${usage:.2}"),
    };
    Some(AiQuotaInfo {
        provider: AiProviderId::OpenRouter,
        // A spending limit makes the percentage real; without one it is a balance only.
        exact: limit.is_some_and(|l| l > 0.0),
        configured: true,
        session_used_pct: pct,
        weekly_used_pct: pct,
        reset_countdown: summary.clone(),
        detail_lines: vec![summary, "OpenRouter read-only key balance".into()],
    })
}

fn query_deepseek_balance() -> Option<AiQuotaInfo> {
    let key = std::env::var("DEEPSEEK_API_KEY").ok()?;
    if key.trim().is_empty() {
        return None;
    }
    let hdr = format!("Authorization: Bearer {}\r\n", key.trim());
    let raw = https_get("api.deepseek.com", "/user/balance", Some(&hdr)).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let info = v.get("balance_infos")?.as_array()?.first()?;
    let bal = info
        .get("total_balance")
        .and_then(|x| x.as_str())
        .unwrap_or("0");
    let curr = info
        .get("currency")
        .and_then(|x| x.as_str())
        .unwrap_or("USD");
    Some(AiQuotaInfo {
        provider: AiProviderId::DeepSeek,
        exact: false,
        configured: true,
        session_used_pct: 10.0,
        weekly_used_pct: 10.0,
        reset_countdown: format!("{bal} {curr}"),
        detail_lines: vec![
            format!("Balance: {bal} {curr}"),
            "DeepSeek read-only API balance".into(),
        ],
    })
}

/// Extracts summed token counts from Gemini CLI session JSON logs (`totalTokenCount` / `tokens`).
pub fn parse_gemini_chat_tokens(raw: &str) -> u64 {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return 0;
    };
    fn sum_tokens(val: &Value) -> u64 {
        match val {
            Value::Object(map) => {
                let mut total = 0u64;
                if let Some(t) = map.get("totalTokenCount").and_then(|x| x.as_u64()) {
                    total = total.saturating_add(t);
                } else if let Some(u) = map.get("tokens").and_then(|x| x.as_object()) {
                    let s = u.get("input").and_then(|x| x.as_u64()).unwrap_or(0)
                        + u.get("output").and_then(|x| x.as_u64()).unwrap_or(0)
                        + u.get("thoughts").and_then(|x| x.as_u64()).unwrap_or(0)
                        + u.get("cached").and_then(|x| x.as_u64()).unwrap_or(0);
                    total = total.saturating_add(s);
                }
                for (k, child) in map {
                    if k != "tokens" {
                        total = total.saturating_add(sum_tokens(child));
                    }
                }
                total
            }
            Value::Array(arr) => arr
                .iter()
                .fold(0u64, |acc, item| acc.saturating_add(sum_tokens(item))),
            _ => 0,
        }
    }
    sum_tokens(&v)
}

fn collect_recent_files_ext(
    dir: &Path,
    ext: &str,
    max_age_days: u64,
    limit: usize,
) -> Vec<(SystemTime, PathBuf)> {
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(max_age_days * 86_400))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    fn walk(
        d: &Path,
        depth: usize,
        ext: &str,
        cutoff: SystemTime,
        out: &mut Vec<(SystemTime, PathBuf)>,
    ) {
        if depth > 4 {
            return;
        }
        let Ok(rd) = fs::read_dir(d) else {
            return;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(&p, depth + 1, ext, cutoff, out);
            } else if p
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
            {
                if let Ok(md) = entry.metadata() {
                    let m = md.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    if m >= cutoff {
                        out.push((m, p));
                    }
                }
            }
        }
    }
    walk(dir, 0, ext, cutoff, &mut files);
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    files.into_iter().take(limit).collect()
}

fn query_gemini_local(now_epoch: i64, ag_groups: AntigravityGroupsFlags) -> AiQuotaInfo {
    use crate::hardware::ai_live::{clock_label, query_antigravity, until_label};
    let up = std::env::var("USERPROFILE").ok().map(PathBuf::from);
    // Gemini CLI sign-in or key. A bare ~/.gemini folder is not enough: Antigravity
    // keeps its data there too.
    let cli = std::env::var("GEMINI_API_KEY").is_ok_and(|k| !k.trim().is_empty())
        || up
            .as_ref()
            .is_some_and(|u| u.join(".gemini").join("oauth_creds.json").is_file());

    // The Gemini quota a Google AI plan gives, as Antigravity reports it.
    if let Some(pool) = query_antigravity(true, false, ag_groups.argon).and_then(|s| s.gemini) {
        let reset = pool
            .reset_epoch
            .map(|r| format!("Resets in {}", until_label(r, now_epoch)))
            .unwrap_or_else(|| "Live".into());
        return AiQuotaInfo {
            provider: AiProviderId::Gemini,
            exact: true,
            configured: true,
            session_used_pct: pool.used_pct,
            weekly_used_pct: pool.used_pct,
            reset_countdown: reset,
            detail_lines: vec![
                format!(
                    "{:.0}% used{} · {} models",
                    pool.used_pct,
                    pool.reset_epoch
                        .map(|r| format!(" · resets {}", clock_label(r)))
                        .unwrap_or_default(),
                    pool.models
                ),
                "Gemini quota as reported by Antigravity".into(),
            ],
        };
    }

    if !cli {
        return AiQuotaInfo {
            provider: AiProviderId::Gemini,
            exact: false,
            configured: false,
            session_used_pct: 0.0,
            weekly_used_pct: 0.0,
            reset_countdown: "—".into(),
            detail_lines: vec!["Open Antigravity or sign in to Gemini CLI".into()],
        };
    }

    // Gemini CLI only: activity from its session files, no quota figure.
    let mut tok_5h = 0u64;
    let mut tok_7d = 0u64;
    let cutoff_5h = SystemTime::now()
        .checked_sub(Duration::from_secs(5 * 3600))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    if let Some(dir) = up.as_ref().map(|u| u.join(".gemini").join("tmp")) {
        if dir.is_dir() {
            for (mtime, p) in collect_recent_files_ext(&dir, "json", 7, 24) {
                if let Ok(raw) = fs::read_to_string(&p) {
                    let tok = parse_gemini_chat_tokens(&raw);
                    tok_7d = tok_7d.saturating_add(tok);
                    if mtime >= cutoff_5h {
                        tok_5h = tok_5h.saturating_add(tok);
                    }
                }
            }
        }
    }
    AiQuotaInfo {
        provider: AiProviderId::Gemini,
        exact: false,
        configured: true,
        session_used_pct: 0.0,
        weekly_used_pct: 0.0,
        reset_countdown: if tok_5h > 0 {
            format!("{} tok · 5h", format_token_count(tok_5h))
        } else {
            "Ready".into()
        },
        detail_lines: vec![
            format!(
                "Activity: {} tokens in 5h · {} in 7d",
                format_token_count(tok_5h),
                format_token_count(tok_7d)
            ),
            "Gemini CLI does not report a quota".into(),
        ],
    }
}

fn query_antigravity_local(now_epoch: i64, ag_groups: AntigravityGroupsFlags) -> AiQuotaInfo {
    use crate::hardware::ai_live::{
        antigravity_installed, clock_label, query_antigravity, until_label,
    };
    let Some(st) = query_antigravity(ag_groups.gemini, ag_groups.claude, ag_groups.argon) else {
        let installed = antigravity_installed();
        return AiQuotaInfo {
            provider: AiProviderId::Antigravity,
            exact: false,
            configured: installed,
            session_used_pct: 0.0,
            weekly_used_pct: 0.0,
            reset_countdown: if installed {
                "Open Antigravity".into()
            } else {
                "—".into()
            },
            detail_lines: vec![if installed {
                "Quota is read from the running Antigravity app".into()
            } else {
                "Antigravity is not installed".into()
            }],
        };
    };
    let pool_line = |name: &str, p: &crate::hardware::ai_live::QuotaPool| {
        format!(
            "{name} {:.0}% used{}",
            p.used_pct,
            p.reset_epoch
                .map(|r| format!(" · resets {}", clock_label(r)))
                .unwrap_or_default()
        )
    };
    let mut lines = Vec::new();
    if let Some(g) = &st.gemini {
        lines.push(pool_line("Gemini", g));
    }
    if let Some(c) = &st.claude {
        lines.push(pool_line("Claude & GPT-OSS", c));
    }
    if !st.plan.is_empty() {
        lines.push(format!("Plan: {}", st.plan));
    }
    // The countdown that matters is the one of the fuller pool.
    let busiest = [st.gemini.as_ref(), st.claude.as_ref()]
        .into_iter()
        .flatten()
        .max_by(|a, b| a.used_pct.total_cmp(&b.used_pct));
    let reset = busiest
        .and_then(|p| p.reset_epoch)
        .map(|r| format!("Resets in {}", until_label(r, now_epoch)))
        .unwrap_or_else(|| "Live".into());
    AiQuotaInfo {
        provider: AiProviderId::Antigravity,
        exact: true,
        configured: true,
        session_used_pct: st.gemini.as_ref().map(|p| p.used_pct).unwrap_or(0.0),
        weekly_used_pct: st.claude.as_ref().map(|p| p.used_pct).unwrap_or(0.0),
        reset_countdown: reset,
        detail_lines: lines,
    }
}

fn query_opencode_local(now_epoch: i64) -> AiQuotaInfo {
    let up = std::env::var("USERPROFILE").ok().map(PathBuf::from);
    let appdata = std::env::var("APPDATA").ok().map(PathBuf::from);
    let dirs: Vec<PathBuf> = [
        up.as_ref()
            .map(|u| u.join(".local").join("share").join("opencode")),
        up.as_ref().map(|u| u.join(".opencode")),
        appdata.as_ref().map(|a| a.join("opencode")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let configured = dirs.iter().any(|d| d.exists());
    let mut tok_5h = 0u64;
    let mut tok_7d = 0u64;
    for d in &dirs {
        if d.is_dir() {
            for f in collect_recent_jsonl_files(d, 7, 15) {
                if let Ok(raw) = fs::read_to_string(&f) {
                    let (s5, s7) = parse_claude_jsonl_usage(raw.lines(), now_epoch);
                    tok_5h = tok_5h.saturating_add(s5);
                    tok_7d = tok_7d.saturating_add(s7);
                }
            }
        }
    }
    let pct_5h = ((tok_5h as f64 / 3_000_000.0) * 100.0).clamp(0.0, 100.0) as f32;
    let pct_7d = ((tok_7d as f64 / 20_000_000.0) * 100.0).clamp(0.0, 100.0) as f32;
    AiQuotaInfo {
        provider: AiProviderId::OpenCode,
        exact: false,
        configured,
        session_used_pct: pct_5h,
        weekly_used_pct: pct_7d,
        reset_countdown: if configured {
            if tok_5h > 0 {
                format!("{} tok", format_token_count(tok_5h))
            } else {
                "Ready".into()
            }
        } else {
            "—".into()
        },
        detail_lines: vec![format!(
            "5h: {} · 7d: {}",
            format_token_count(tok_5h),
            format_token_count(tok_7d)
        )],
    }
}

fn query_copilot_local() -> AiQuotaInfo {
    let local = std::env::var("LOCALAPPDATA").ok().map(PathBuf::from);
    let appdata = std::env::var("APPDATA").ok().map(PathBuf::from);
    let configured = std::env::var("GITHUB_TOKEN").is_ok()
        || local.as_ref().is_some_and(|l| {
            l.join("github-copilot").join("hosts.json").exists()
                || l.join("github-copilot").join("apps.json").exists()
        })
        || appdata
            .as_ref()
            .is_some_and(|a| a.join("GitHub Copilot").exists());
    AiQuotaInfo {
        provider: AiProviderId::Copilot,
        exact: false,
        configured,
        session_used_pct: if configured { 12.0 } else { 0.0 },
        weekly_used_pct: if configured { 12.0 } else { 0.0 },
        reset_countdown: if configured {
            "Signed in".into()
        } else {
            "—".into()
        },
        detail_lines: vec![if configured {
            "GitHub Copilot local token detected".into()
        } else {
            "Not detected locally".into()
        }],
    }
}

fn query_cursor_local(_now_epoch: i64) -> AiQuotaInfo {
    let appdata = std::env::var("APPDATA").ok().map(PathBuf::from);
    let cur_dir = appdata.as_ref().map(|a| a.join("Cursor"));
    let configured = cur_dir.as_ref().is_some_and(|c| c.exists());
    let mut recent_logs = 0usize;
    if let Some(logs) = cur_dir.as_ref().map(|c| c.join("logs")) {
        if logs.is_dir() {
            recent_logs = collect_recent_files_ext(&logs, "log", 2, 12).len();
        }
    }
    let pct = ((recent_logs as f32 / 12.0) * 65.0).clamp(0.0, 100.0);
    AiQuotaInfo {
        provider: AiProviderId::Cursor,
        exact: false,
        configured,
        session_used_pct: pct,
        weekly_used_pct: pct,
        reset_countdown: if configured {
            if recent_logs > 0 {
                format!("{recent_logs} logs")
            } else {
                "Ready".into()
            }
        } else {
            "—".into()
        },
        detail_lines: vec![if configured {
            "Cursor AppData workspace ready".into()
        } else {
            "Not detected locally".into()
        }],
    }
}

fn query_grok_local(now_epoch: i64) -> AiQuotaInfo {
    let up = std::env::var("USERPROFILE").ok().map(PathBuf::from);
    let appdata = std::env::var("APPDATA").ok().map(PathBuf::from);
    let key_set = std::env::var("XAI_API_KEY").is_ok_and(|k| !k.trim().is_empty());
    let dirs: Vec<PathBuf> = [
        up.as_ref().map(|u| u.join(".xai")),
        up.as_ref().map(|u| u.join(".grok")),
        appdata.as_ref().map(|a| a.join("xai")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut tok_5h = 0u64;
    let mut tok_7d = 0u64;
    let cutoff_5h = SystemTime::now()
        .checked_sub(Duration::from_secs(5 * 3600))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    for d in dirs.iter().filter(|d| d.is_dir()) {
        for f in collect_recent_jsonl_files(d, 7, 12) {
            if let Ok(raw) = fs::read_to_string(&f) {
                let (s5, s7) = parse_claude_jsonl_usage(raw.lines(), now_epoch);
                tok_5h = tok_5h.saturating_add(s5);
                tok_7d = tok_7d.saturating_add(s7);
            }
        }
        for (mtime, p) in collect_recent_files_ext(d, "json", 7, 12) {
            if let Ok(raw) = fs::read_to_string(&p) {
                let tok = parse_gemini_chat_tokens(&raw);
                tok_7d = tok_7d.saturating_add(tok);
                if mtime >= cutoff_5h {
                    tok_5h = tok_5h.saturating_add(tok);
                }
            }
        }
    }
    let configured = key_set || dirs.iter().any(|d| d.exists());
    let pct_5h = if tok_5h > 0 {
        ((tok_5h as f64 / 3_000_000.0) * 100.0).clamp(0.0, 100.0) as f32
    } else if configured {
        10.0
    } else {
        0.0
    };
    let pct_7d = ((tok_7d as f64 / 20_000_000.0) * 100.0).clamp(0.0, 100.0) as f32;
    AiQuotaInfo {
        provider: AiProviderId::Grok,
        exact: false,
        configured,
        session_used_pct: pct_5h,
        weekly_used_pct: pct_7d,
        reset_countdown: if configured {
            if tok_5h > 0 {
                format!("{} tok", format_token_count(tok_5h))
            } else {
                "API Ready".into()
            }
        } else {
            "—".into()
        },
        detail_lines: vec![
            format!(
                "5h: {} · 7d: {}",
                format_token_count(tok_5h),
                format_token_count(tok_7d)
            ),
            if key_set {
                "XAI_API_KEY configured (read-only)".into()
            } else {
                "Set XAI_API_KEY for xAI Grok tracking".into()
            },
        ],
    }
}

fn query_glm_local(now_epoch: i64) -> AiQuotaInfo {
    let up = std::env::var("USERPROFILE").ok().map(PathBuf::from);
    let appdata = std::env::var("APPDATA").ok().map(PathBuf::from);
    let key_set = std::env::var("ZHIPU_API_KEY").is_ok_and(|k| !k.trim().is_empty())
        || std::env::var("GLM_API_KEY").is_ok_and(|k| !k.trim().is_empty());
    let dirs: Vec<PathBuf> = [
        up.as_ref().map(|u| u.join(".zhipu")),
        up.as_ref().map(|u| u.join(".glm")),
        appdata.as_ref().map(|a| a.join("glm")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut tok_5h = 0u64;
    let mut tok_7d = 0u64;
    let cutoff_5h = SystemTime::now()
        .checked_sub(Duration::from_secs(5 * 3600))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    for d in dirs.iter().filter(|d| d.is_dir()) {
        for f in collect_recent_jsonl_files(d, 7, 12) {
            if let Ok(raw) = fs::read_to_string(&f) {
                let (s5, s7) = parse_claude_jsonl_usage(raw.lines(), now_epoch);
                tok_5h = tok_5h.saturating_add(s5);
                tok_7d = tok_7d.saturating_add(s7);
            }
        }
        for (mtime, p) in collect_recent_files_ext(d, "json", 7, 12) {
            if let Ok(raw) = fs::read_to_string(&p) {
                let tok = parse_gemini_chat_tokens(&raw);
                tok_7d = tok_7d.saturating_add(tok);
                if mtime >= cutoff_5h {
                    tok_5h = tok_5h.saturating_add(tok);
                }
            }
        }
    }
    let configured = key_set || dirs.iter().any(|d| d.exists());
    let pct_5h = if tok_5h > 0 {
        ((tok_5h as f64 / 4_000_000.0) * 100.0).clamp(0.0, 100.0) as f32
    } else if configured {
        10.0
    } else {
        0.0
    };
    let pct_7d = ((tok_7d as f64 / 24_000_000.0) * 100.0).clamp(0.0, 100.0) as f32;
    AiQuotaInfo {
        provider: AiProviderId::Glm,
        exact: false,
        configured,
        session_used_pct: pct_5h,
        weekly_used_pct: pct_7d,
        reset_countdown: if configured {
            if tok_5h > 0 {
                format!("{} tok", format_token_count(tok_5h))
            } else {
                "API Ready".into()
            }
        } else {
            "—".into()
        },
        detail_lines: vec![
            format!(
                "5h: {} · 7d: {}",
                format_token_count(tok_5h),
                format_token_count(tok_7d)
            ),
            if key_set {
                "GLM / Zhipu API key configured".into()
            } else {
                "Set GLM_API_KEY for GLM Coding Plan tracking".into()
            },
        ],
    }
}

fn has_local_credentials(provider: AiProviderId) -> bool {
    let user_profile = std::env::var("USERPROFILE").ok().map(PathBuf::from);
    let appdata = std::env::var("APPDATA").ok().map(PathBuf::from);

    match provider {
        AiProviderId::Claude => user_profile
            .as_ref()
            .is_some_and(|p| p.join(".claude").exists()),
        AiProviderId::Codex => user_profile
            .as_ref()
            .is_some_and(|p| p.join(".codex").exists()),
        AiProviderId::Antigravity => user_profile
            .as_ref()
            .is_some_and(|p| p.join(".gemini").exists()),
        AiProviderId::OpenCode => appdata
            .as_ref()
            .is_some_and(|p| p.join("opencode").exists()),
        AiProviderId::Copilot => appdata
            .as_ref()
            .is_some_and(|p| p.join("GitHub Copilot").exists()),
        AiProviderId::DeepSeek => std::env::var("DEEPSEEK_API_KEY").is_ok(),
        AiProviderId::OpenRouter => std::env::var("OPENROUTER_API_KEY").is_ok(),
        AiProviderId::Cursor => appdata.as_ref().is_some_and(|p| p.join("Cursor").exists()),
        AiProviderId::Gemini => user_profile
            .as_ref()
            .is_some_and(|p| p.join(".gemini").exists()),
        AiProviderId::Grok => std::env::var("XAI_API_KEY").is_ok(),
        AiProviderId::ChatGpt => user_profile
            .as_ref()
            .is_some_and(|p| p.join(".codex").exists()),
        AiProviderId::Glm => {
            std::env::var("ZHIPU_API_KEY").is_ok() || std::env::var("GLM_API_KEY").is_ok()
        }
    }
}
