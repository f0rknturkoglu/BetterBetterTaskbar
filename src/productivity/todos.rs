use crate::log;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TodoItem {
    pub id: u64,
    pub text: String,
    pub done: bool,
}

pub struct TodoStore {
    items: Vec<TodoItem>,
    path: PathBuf,
    next_id: u64,
}

impl Default for TodoStore {
    fn default() -> Self {
        Self::load_from(log::app_data_dir().join("todos.json"))
    }
}

impl TodoStore {
    pub fn load_from(path: PathBuf) -> Self {
        let items: Vec<TodoItem> = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let next_id = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        Self {
            items,
            path,
            next_id,
        }
    }

    pub fn items(&self) -> &[TodoItem] {
        &self.items
    }

    pub fn add(&mut self, text: &str) -> Option<u64> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(TodoItem {
            id,
            text: trimmed.to_string(),
            done: false,
        });
        let _ = self.save();
        Some(id)
    }

    pub fn toggle(&mut self, id: u64) -> bool {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.done = !item.done;
            let _ = self.save();
            return true;
        }
        false
    }

    pub fn toggle_next_open(&mut self) -> bool {
        if let Some(item) = self.items.iter_mut().find(|i| !i.done) {
            item.done = true;
            let _ = self.save();
            return true;
        }
        false
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        if self.items.len() != before {
            let _ = self.save();
            true
        } else {
            false
        }
    }

    pub fn counts(&self) -> (usize, usize) {
        let done = self.items.iter().filter(|i| i.done).count();
        (done, self.items.len())
    }

    pub fn next_open(&self) -> Option<&TodoItem> {
        self.items.iter().find(|i| !i.done)
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(p) = self.path.parent() {
            fs::create_dir_all(p)?;
        }
        let json = serde_json::to_string_pretty(&self.items)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        if self.path.exists() {
            let _ = fs::remove_file(&self.path);
        }
        fs::rename(tmp, &self.path)
    }
}
