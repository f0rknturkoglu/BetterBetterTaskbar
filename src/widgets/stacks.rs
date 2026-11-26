use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct StackItem {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

pub fn default_stack_folders() -> Vec<String> {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let dl = PathBuf::from(profile).join("Downloads");
        if dl.is_dir() {
            return vec![dl.to_string_lossy().to_string()];
        }
    }
    Vec::new()
}

pub fn list_stack_entries(folder: &str, max_items: usize) -> Vec<StackItem> {
    let mut items = Vec::new();
    let Ok(entries) = fs::read_dir(Path::new(folder)) else {
        return items;
    };
    for entry in entries.flatten().take(max_items) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        items.push(StackItem {
            name,
            path: path.to_string_lossy().to_string(),
            is_dir: path.is_dir(),
        });
    }
    items.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
    items
}
