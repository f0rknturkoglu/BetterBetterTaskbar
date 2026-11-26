use chrono::Local;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const MAX_LOG_BYTES: u64 = 1024 * 1024; // 1 MiB

static LOG_LOCK: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

pub fn app_data_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let dir = PathBuf::from(local).join("BetterTaskbar");
        let _ = fs::create_dir_all(&dir);
        return dir;
    }
    let fallback = std::env::temp_dir().join("BetterTaskbar");
    let _ = fs::create_dir_all(&fallback);
    fallback
}

pub fn themes_dir() -> PathBuf {
    let dir = app_data_dir().join("Themes");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn init_logger() {
    let path = app_data_dir().join("log.txt");
    rotate_if_needed(&path);
    let lock = LOG_LOCK.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(path);
    }
}

fn rotate_if_needed(path: &PathBuf) {
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > MAX_LOG_BYTES {
            let old = path.with_extension("txt.old");
            let _ = fs::remove_file(&old);
            let _ = fs::rename(path, old);
        }
    }
}

fn write_line(level: &str, msg: &str) {
    let lock = LOG_LOCK.get_or_init(|| Mutex::new(None));
    let Ok(guard) = lock.lock() else {
        return;
    };
    let Some(ref path) = *guard else {
        return;
    };
    rotate_if_needed(path);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let _ = writeln!(file, "[{ts}] [{level}] {msg}");
    }
}

pub fn info(msg: impl AsRef<str>) {
    write_line("INFO", msg.as_ref());
}

pub fn warn(msg: impl AsRef<str>) {
    write_line("WARN", msg.as_ref());
}

pub fn error(msg: impl AsRef<str>) {
    write_line("ERROR", msg.as_ref());
}

pub fn read_recent_logs(max_lines: usize) -> String {
    let path = app_data_dir().join("log.txt");
    let Ok(text) = fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

pub fn ensure_writable_file(path: &PathBuf) -> std::io::Result<File> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    File::create(path)
}
