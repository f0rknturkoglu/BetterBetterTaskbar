use crate::platform::http::https_get;
use chrono::{NaiveDate, NaiveDateTime, TimeZone, Utc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEvent {
    pub title: String,
    pub start_epoch: i64,
    pub end_epoch: i64,
    pub source: String,
}

/// Parses RFC-5545 iCalendar (`.ics`) VEVENT entries without external dependencies.
pub fn parse_ics_events(ics_text: &str, source: &str, min_epoch: i64) -> Vec<CalendarEvent> {
    // Unfold RFC-5545 folded lines (CRLF + space/tab)
    let unfolded = ics_text
        .replace("\r\n ", "")
        .replace("\r\n\t", "")
        .replace("\n ", "");
    let mut events = Vec::new();
    let mut in_event = false;
    let mut title = String::new();
    let mut start: Option<i64> = None;
    let mut end: Option<i64> = None;

    for raw_line in unfolded.lines() {
        let line = raw_line.trim();
        if line == "BEGIN:VEVENT" {
            in_event = true;
            title.clear();
            start = None;
            end = None;
            continue;
        }
        if line == "END:VEVENT" {
            if in_event {
                if let Some(s) = start {
                    let e = end.unwrap_or(s + 3600);
                    if e >= min_epoch {
                        events.push(CalendarEvent {
                            title: if title.is_empty() {
                                "Event".to_string()
                            } else {
                                title.clone()
                            },
                            start_epoch: s,
                            end_epoch: e,
                            source: source.to_string(),
                        });
                    }
                }
            }
            in_event = false;
            continue;
        }
        if !in_event {
            continue;
        }
        if let Some((key_part, val)) = line.split_once(':') {
            let key_upper = key_part
                .split(';')
                .next()
                .unwrap_or("")
                .to_ascii_uppercase();
            match key_upper.as_str() {
                "SUMMARY" => {
                    title = val.replace("\\,", ",").replace("\\n", " ");
                }
                "DTSTART" => {
                    start = parse_ics_datetime(val);
                }
                "DTEND" => {
                    end = parse_ics_datetime(val);
                }
                _ => {}
            }
        }
    }

    events.sort_by_key(|e| e.start_epoch);
    events
}

fn parse_ics_datetime(val: &str) -> Option<i64> {
    let clean = val.trim().trim_end_matches('Z');
    if clean.len() == 8 {
        let d = NaiveDate::parse_from_str(clean, "%Y%m%d").ok()?;
        let dt = d.and_hms_opt(0, 0, 0)?;
        return Some(Utc.from_utc_datetime(&dt).timestamp());
    }
    if clean.len() >= 15 {
        let dt = NaiveDateTime::parse_from_str(&clean[..15], "%Y%m%dT%H%M%S").ok()?;
        return Some(Utc.from_utc_datetime(&dt).timestamp());
    }
    None
}

pub fn sync_ical_feeds(urls: &[String], now_epoch: i64) -> Vec<CalendarEvent> {
    let mut all = Vec::new();
    for url in urls {
        let trimmed = url.trim();
        let Some(rest) = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("webcal://"))
        else {
            continue;
        };
        let (host, path) = match rest.split_once('/') {
            Some((h, p)) => (h, format!("/{p}")),
            None => (rest, "/".to_string()),
        };
        if let Ok(body) = https_get(host, &path, None) {
            all.extend(parse_ics_events(&body, host, now_epoch - 3600));
        }
    }
    all.sort_by_key(|e| e.start_epoch);
    all
}

pub fn next_upcoming_event(events: &[CalendarEvent], now_epoch: i64) -> Option<&CalendarEvent> {
    events.iter().find(|e| e.end_epoch >= now_epoch)
}

pub fn is_event_live(ev: &CalendarEvent, now_epoch: i64) -> bool {
    ev.start_epoch <= now_epoch && ev.end_epoch >= now_epoch
}

pub fn format_event_time_local(start_epoch: i64, end_epoch: i64) -> String {
    use chrono::Local;
    let Some(start) = Local.timestamp_opt(start_epoch, 0).single() else {
        return String::new();
    };
    let today = Local::now().date_naive();
    if start.date_naive() == today {
        if let Some(end) = Local.timestamp_opt(end_epoch, 0).single() {
            return format!("{}–{}", start.format("%H:%M"), end.format("%H:%M"));
        }
        return start.format("%H:%M").to_string();
    }
    start.format("%d %b %H:%M").to_string()
}

/// When an event starts, said the way people say it: "in 25m" when close, then a
/// clock time ("at 16:38"), "Tomorrow 09:00", a weekday within the week, or a
/// date. "in 25h 59m" made you do the arithmetic.
pub fn format_time_until(target_epoch: i64, now_epoch: i64, h24: bool) -> String {
    use chrono::{Local, TimeZone};
    let diff = target_epoch - now_epoch;
    if diff <= 0 {
        return "Now".into();
    }
    let mins = diff / 60;
    if mins < 60 {
        return format!("in {}m", mins.max(1));
    }
    let (Some(t), Some(now)) = (
        Local.timestamp_opt(target_epoch, 0).single(),
        Local.timestamp_opt(now_epoch, 0).single(),
    ) else {
        return format!("in {}h {}m", mins / 60, mins % 60);
    };
    let hm = t
        .format(if h24 { "%H:%M" } else { "%-I:%M %p" })
        .to_string();
    match (t.date_naive() - now.date_naive()).num_days() {
        0 => format!("at {hm}"),
        1 => format!("Tomorrow {hm}"),
        2..=6 => format!("{} {hm}", t.format("%a")),
        _ => t.format("%-d %b").to_string(),
    }
}
