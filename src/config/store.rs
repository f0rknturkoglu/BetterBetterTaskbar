use crate::config::settings::AppSettings;
use crate::log;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub struct SettingsStore;

impl SettingsStore {
    pub fn settings_path() -> PathBuf {
        log::app_data_dir().join("settings.json")
    }

    pub fn load() -> AppSettings {
        Self::load_from(&Self::settings_path())
    }

    pub fn load_from(path: &Path) -> AppSettings {
        match fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<AppSettings>(&raw) {
                Ok(mut settings) => {
                    settings.validate();
                    settings
                }
                Err(err) => {
                    log::warn(format!(
                        "Failed to parse settings.json: {err}; using defaults"
                    ));
                    AppSettings::default()
                }
            },
            Err(_) => {
                let mut defaults = AppSettings::default();
                defaults.validate();
                let _ = Self::save_to(path, &defaults);
                defaults
            }
        }
    }

    pub fn save(settings: &AppSettings) -> std::io::Result<()> {
        Self::save_to(&Self::settings_path(), settings)
    }

    pub fn save_to(path: &Path, settings: &AppSettings) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut clean = settings.clone();
        clean.validate();
        let json = serde_json::to_string_pretty(&clean)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

        // Atomic write via temp file then replace
        let tmp = path.with_extension("json.tmp");
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(json.as_bytes())?;
            f.sync_all()?;
        }
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Exports settings.json and installed Themes/ into a portable .zip backup archive.
    pub fn export_backup_archive(dest_zip: &Path) -> std::io::Result<()> {
        Self::export_backup_from(&log::app_data_dir(), dest_zip)
    }

    pub fn export_backup_from(data_dir: &Path, dest_zip: &Path) -> std::io::Result<()> {
        if let Some(parent) = dest_zip.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = fs::File::create(dest_zip)?;
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let settings_file = data_dir.join("settings.json");
        if settings_file.is_file() {
            let bytes = fs::read(&settings_file)?;
            zip.start_file("settings.json", options)
                .map_err(std::io::Error::other)?;
            zip.write_all(&bytes)?;
        }

        let themes_dir = data_dir.join("Themes");
        if themes_dir.is_dir() {
            add_dir_recursive(&mut zip, &themes_dir, Path::new("Themes"), options)?;
        }

        zip.finish().map_err(std::io::Error::other)?;
        Ok(())
    }

    /// Imports settings.json and Themes/ from a backup archive into app data dir.
    pub fn import_backup_archive(src_zip: &Path) -> std::io::Result<AppSettings> {
        Self::import_backup_into(src_zip, &log::app_data_dir())
    }

    pub fn import_backup_into(src_zip: &Path, data_dir: &Path) -> std::io::Result<AppSettings> {
        fs::create_dir_all(data_dir)?;
        let file = fs::File::open(src_zip)?;
        let mut archive = ZipArchive::new(file).map_err(std::io::Error::other)?;

        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(std::io::Error::other)?;
            let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let target = data_dir.join(&rel_path);
            if entry.is_dir() {
                fs::create_dir_all(&target)?;
                continue;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            fs::write(&target, &buf)?;
        }

        Ok(Self::load_from(&data_dir.join("settings.json")))
    }
}

fn add_dir_recursive(
    zip: &mut ZipWriter<fs::File>,
    root: &Path,
    prefix: &Path,
    options: SimpleFileOptions,
) -> std::io::Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        let rel = prefix.join(entry.file_name());
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if path.is_dir() {
            add_dir_recursive(zip, &path, &rel, options)?;
        } else if path.is_file() {
            let bytes = fs::read(&path)?;
            zip.start_file(rel_str, options)
                .map_err(std::io::Error::other)?;
            zip.write_all(&bytes)?;
        }
    }
    Ok(())
}
