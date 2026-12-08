use crate::platform::http::https_get;
use serde_json::Value;

#[derive(Debug, Clone, Default)]
pub struct CryptoTicker {
    pub symbol: String,
    pub price: f64,
    pub change_24h_pct: f64,
    pub high_24h: f64,
    pub low_24h: f64,
}

#[derive(Debug, Clone)]
pub struct GitHubEventSummary {
    pub kind: String,
    pub repo: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct MarketSnapshot {
    pub crypto: Vec<CryptoTicker>,
    pub currency_rate: Option<f64>,
    pub currency_date: String,
    pub github_summary: String,
    pub github_push_count: usize,
    pub github_events: Vec<GitHubEventSummary>,
    pub last_updated: String,
}

/// "94250.5" -> "94,250.50": thousands grouped so large numbers scan at a glance.
pub fn group_thousands(v: f64, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, v.abs());
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), Some(f.to_string())),
        None => (s.clone(), None),
    };
    let mut grouped = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let sign = if v < 0.0 && s.chars().any(|c| c.is_ascii_digit() && c != '0') {
        "-"
    } else {
        ""
    };
    match frac {
        Some(f) => format!("{sign}{grouped}.{f}"),
        None => format!("{sign}{grouped}"),
    }
}

pub fn format_crypto_price(price: f64) -> String {
    if price >= 1000.0 {
        format!("${}", group_thousands(price, 0))
    } else if price >= 1.0 {
        format!("${:.2}", price)
    } else if price >= 0.01 {
        format!("${:.4}", price)
    } else if price > 0.0 {
        format!("${:.6}", price)
    } else {
        "$0".into()
    }
}

pub fn fetch_crypto_tickers(symbols: &[String]) -> Vec<CryptoTicker> {
    let mut out = Vec::new();
    for sym in symbols.iter().take(6) {
        let clean = sym.trim().to_ascii_uppercase();
        if clean.is_empty() {
            continue;
        }
        let path = format!("/api/v3/ticker/24hr?symbol={clean}");
        if let Ok(raw) = https_get("api.binance.com", &path, None) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                let p_opt = v
                    .get("lastPrice")
                    .or_else(|| v.get("price"))
                    .and_then(|x| x.as_str())
                    .and_then(|s| s.parse::<f64>().ok());
                if let Some(p) = p_opt {
                    let change = v
                        .get("priceChangePercent")
                        .and_then(|x| x.as_str())
                        .and_then(|s| s.parse::<f64>().ok())
                        .unwrap_or(0.0);
                    let high = v
                        .get("highPrice")
                        .and_then(|x| x.as_str())
                        .and_then(|s| s.parse::<f64>().ok())
                        .unwrap_or(p);
                    let low = v
                        .get("lowPrice")
                        .and_then(|x| x.as_str())
                        .and_then(|s| s.parse::<f64>().ok())
                        .unwrap_or(p);
                    out.push(CryptoTicker {
                        symbol: clean,
                        price: p,
                        change_24h_pct: change,
                        high_24h: high,
                        low_24h: low,
                    });
                }
            }
        }
    }
    out
}

pub fn fetch_currency_rate_with_date(from: &str, to: &str) -> Option<(f64, String)> {
    let f = from.trim().to_ascii_uppercase();
    let t = to.trim().to_ascii_uppercase();
    if f.is_empty() || t.is_empty() || f == t {
        return Some((1.0, String::new()));
    }
    let path = format!("/latest?from={f}&to={t}");
    let raw = https_get("api.frankfurter.app", &path, None).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let rate = v.get("rates")?.get(&t)?.as_f64()?;
    let date = v
        .get("date")
        .and_then(|d| d.as_str())
        .unwrap_or("")
        .to_string();
    Some((rate, date))
}

pub fn fetch_currency_rate(from: &str, to: &str) -> Option<f64> {
    fetch_currency_rate_with_date(from, to).map(|(r, _)| r)
}

pub fn fetch_github_activity_detailed(username: &str) -> (String, usize, Vec<GitHubEventSummary>) {
    let user = username.trim();
    if user.is_empty() {
        return (String::new(), 0, Vec::new());
    }
    let path = format!("/users/{user}/events/public?per_page=10");
    let Ok(raw) = https_get(
        "api.github.com",
        &path,
        Some("User-Agent: BetterTaskbar\r\n"),
    ) else {
        return (String::new(), 0, Vec::new());
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else {
        return (String::new(), 0, Vec::new());
    };
    let Some(arr) = v.as_array() else {
        return (String::new(), 0, Vec::new());
    };
    let mut pushes = 0usize;
    let mut events = Vec::new();
    for e in arr.iter() {
        let ev_type = e.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if ev_type == "PushEvent" {
            pushes += 1;
        }
        if events.len() < 6 {
            let kind = match ev_type {
                "PushEvent" => "PUSH",
                "PullRequestEvent" => "PR",
                "IssuesEvent" => "ISSUE",
                "IssueCommentEvent" => "CMNT",
                "CreateEvent" => "NEW",
                "WatchEvent" => "STAR",
                "ForkEvent" => "FORK",
                _ => "ACT",
            };
            let repo_full = e
                .pointer("/repo/name")
                .and_then(|r| r.as_str())
                .unwrap_or("repo");
            let repo = repo_full
                .rsplit('/')
                .next()
                .unwrap_or(repo_full)
                .to_string();
            let raw_ts = e.get("created_at").and_then(|c| c.as_str()).unwrap_or("");
            let created_at = if raw_ts.len() >= 16 {
                format!("{} {}", &raw_ts[5..10], &raw_ts[11..16])
            } else {
                raw_ts.to_string()
            };
            events.push(GitHubEventSummary {
                kind: kind.to_string(),
                repo,
                created_at,
            });
        }
    }
    (format!("{user}: {pushes} pushes"), pushes, events)
}

pub fn fetch_github_activity(username: &str) -> Option<String> {
    let user = username.trim();
    if user.is_empty() {
        return None;
    }
    let (summary, _, _) = fetch_github_activity_detailed(user);
    if summary.is_empty() {
        None
    } else {
        Some(summary)
    }
}
