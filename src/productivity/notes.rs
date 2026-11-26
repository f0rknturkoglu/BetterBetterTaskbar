use crate::log;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteItem {
    pub id: u64,
    pub text: String,
    pub updated_at: String,
}

pub struct NotesStore {
    notes: Vec<NoteItem>,
    path: PathBuf,
    next_id: u64,
}

impl Default for NotesStore {
    fn default() -> Self {
        Self::load_from(log::app_data_dir().join("notes.json"))
    }
}

impl NotesStore {
    pub fn load_from(path: PathBuf) -> Self {
        let notes: Vec<NoteItem> = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let next_id = notes.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        Self {
            notes,
            path,
            next_id,
        }
    }

    pub fn notes(&self) -> &[NoteItem] {
        &self.notes
    }

    pub fn add_or_update(&mut self, id: Option<u64>, text: &str) -> Option<u64> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        let now = Local::now().format("%Y-%m-%d %H:%M").to_string();
        if let Some(target_id) = id {
            if let Some(existing) = self.notes.iter_mut().find(|n| n.id == target_id) {
                existing.text = trimmed.to_string();
                existing.updated_at = now;
                let _ = self.save();
                return Some(target_id);
            }
        }
        let new_id = self.next_id;
        self.next_id += 1;
        self.notes.insert(
            0,
            NoteItem {
                id: new_id,
                text: trimmed.to_string(),
                updated_at: now,
            },
        );
        let _ = self.save();
        Some(new_id)
    }

    pub fn remove(&mut self, id: u64) {
        let prev = self.notes.len();
        self.notes.retain(|n| n.id != id);
        if self.notes.len() != prev {
            let _ = self.save();
        }
    }

    pub fn latest_preview(&self) -> &str {
        self.notes
            .first()
            .map(|n| n.text.as_str())
            .unwrap_or("Quick note...")
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(p) = self.path.parent() {
            fs::create_dir_all(p)?;
        }
        let json = serde_json::to_string_pretty(&self.notes)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        if self.path.exists() {
            let _ = fs::remove_file(&self.path);
        }
        fs::rename(tmp, &self.path)
    }
}
