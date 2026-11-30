use crate::log;
use chrono::{Local, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ScreenTimeData {
    pub date_ymd: String,
    pub total_secs: u64,
    pub per_app_secs: HashMap<String, u64>,
    pub hourly_secs: [u64; 24],
}

pub struct ScreenTimeTracker {
    data: ScreenTimeData,
    path: PathBuf,
    unsaved_ticks: u32,
}

impl Default for ScreenTimeTracker {
    fn default() -> Self {
        Self::load_from(log::app_data_dir().join("screentime.json"))
    }
}

impl ScreenTimeTracker {
    pub fn load_from(path: PathBuf) -> Self {
        let today = Local::now().format("%Y-%m-%d").to_string();
        let mut data = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<ScreenTimeData>(&s).ok())
            .unwrap_or_default();
        if data.date_ymd != today {
            data = ScreenTimeData {
                date_ymd: today,
                ..Default::default()
            };
        }
        Self {
            data,
            path,
            unsaved_ticks: 0,
        }
    }

    pub fn record_tick(&mut self, active_app: &str, secs: u64) {
        let now = Local::now();
        let today = now.format("%Y-%m-%d").to_string();
        if self.data.date_ymd != today {
            self.data = ScreenTimeData {
                date_ymd: today,
                ..Default::default()
            };
        }
        self.data.total_secs = self.data.total_secs.saturating_add(secs);
        let hour = (now.hour() as usize).min(23);
        self.data.hourly_secs[hour] = self.data.hourly_secs[hour].saturating_add(secs);
        if !active_app.trim().is_empty() {
            let entry = self
                .data
                .per_app_secs
                .entry(active_app.to_string())
                .or_insert(0);
            *entry = entry.saturating_add(secs);
        }
        self.unsaved_ticks += 1;
        if self.unsaved_ticks >= 30 {
            self.unsaved_ticks = 0;
            let _ = self.save();
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        save_json_atomic(&self.path, &self.data)
    }

    pub fn today_total_secs(&self) -> u64 {
        self.data.total_secs
    }

    pub fn hourly_secs(&self) -> &[u64; 24] {
        &self.data.hourly_secs
    }

    pub fn reset_today(&mut self) {
        let today = Local::now().format("%Y-%m-%d").to_string();
        self.data = ScreenTimeData {
            date_ymd: today,
            ..Default::default()
        };
        self.unsaved_ticks = 0;
        let _ = self.save();
    }

    pub fn formatted_compact(&self) -> String {
        let mins = self.data.total_secs / 60;
        let h = mins / 60;
        let m = mins % 60;
        if h > 0 {
            format!("{h}h{m:02}")
        } else {
            format!("{m}m")
        }
    }

    pub fn formatted_total(&self) -> String {
        let mins = self.data.total_secs / 60;
        let h = mins / 60;
        let m = mins % 60;
        if h > 0 {
            format!("{h}h {m:02}m")
        } else {
            format!("{m}m")
        }
    }

    pub fn top_apps(&self, limit: usize) -> Vec<(String, u64)> {
        let mut pairs: Vec<(String, u64)> = self
            .data
            .per_app_secs
            .iter()
            .map(|(k, &v)| (k.clone(), v))
            .collect();
        pairs.sort_by_key(|a| std::cmp::Reverse(a.1));
        pairs.truncate(limit);
        pairs
    }
}

fn save_json_atomic<T: Serialize>(path: &Path, val: &T) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    let json = serde_json::to_string_pretty(val)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(tmp, path)
}
