use crate::platform::http::https_get;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct CryptoTicker {
    pub symbol: String,
    pub price: f64,
}

#[derive(Debug, Clone, Default)]
pub struct MarketSnapshot {
    pub crypto: Vec<CryptoTicker>,
    pub currency_rate: Option<f64>,
    pub github_summary: String,
}

pub fn fetch_crypto_tickers(symbols: &[String]) -> Vec<CryptoTicker> {
    let mut out = Vec::new();
    for sym in symbols.iter().take(3) {
        let clean = sym.trim().to_ascii_uppercase();
        if clean.is_empty() {
            continue;
        }
        let path = format!("/api/v3/ticker/price?symbol={clean}");
        if let Ok(raw) = https_get("api.binance.com", &path, None) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if let Some(p) = v
                    .get("price")
                    .and_then(|x| x.as_str())
                    .and_then(|s| s.parse::<f64>().ok())
                {
                    out.push(CryptoTicker {
                        symbol: clean,
                        price: p,
                    });
                }
            }
        }
    }
    out
}

pub fn fetch_currency_rate(from: &str, to: &str) -> Option<f64> {
    let f = from.trim().to_ascii_uppercase();
    let t = to.trim().to_ascii_uppercase();
    if f.is_empty() || t.is_empty() || f == t {
        return Some(1.0);
    }
    let path = format!("/latest?from={f}&to={t}");
    let raw = https_get("api.frankfurter.app", &path, None).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    v.get("rates")?.get(&t)?.as_f64()
}

pub fn fetch_github_activity(username: &str) -> Option<String> {
    let user = username.trim();
    if user.is_empty() {
        return None;
    }
    let path = format!("/users/{user}/events/public?per_page=10");
    let raw = https_get(
        "api.github.com",
        &path,
        Some("User-Agent: BetterTaskbar\r\n"),
    )
    .ok()?;
    let arr = serde_json::from_str::<Value>(&raw)
        .ok()?
        .as_array()?
        .clone();
    let commits = arr
        .iter()
        .filter(|e| e.get("type").and_then(|t| t.as_str()) == Some("PushEvent"))
        .count();
    Some(format!("{user}: {commits} pushes"))
}
