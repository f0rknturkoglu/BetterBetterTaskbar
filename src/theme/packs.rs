use crate::config::AppTheme;
use crate::log;
use crate::theme::tokens::{ColorRgba, ThemeTokens};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ThemeManifest {
    pub name: String,
    pub author: String,
    pub description: String,
    #[serde(rename = "preserveOriginalIcons")]
    pub preserve_original_icons: bool,
}

#[derive(Debug, Clone)]
pub struct InstalledTheme {
    pub id: String,
    pub path: PathBuf,
    pub manifest: ThemeManifest,
}

struct BundledAsset {
    id: &'static str,
    theme_json: &'static str,
    widget_pack_json: &'static str,
    icon_pack_json: Option<&'static str>,
}

const BUNDLED_THEMES: &[BundledAsset] = &[
    BundledAsset {
        id: "aurora",
        theme_json: include_str!("../../assets/themes/aurora/theme.json"),
        widget_pack_json: include_str!("../../assets/themes/aurora/widgets/pack.json"),
        icon_pack_json: None,
    },
    BundledAsset {
        id: "catppuccin",
        theme_json: include_str!("../../assets/themes/catppuccin/theme.json"),
        widget_pack_json: include_str!("../../assets/themes/catppuccin/widgets/pack.json"),
        icon_pack_json: None,
    },
    BundledAsset {
        id: "gruvbox",
        theme_json: include_str!("../../assets/themes/gruvbox/theme.json"),
        widget_pack_json: include_str!("../../assets/themes/gruvbox/widgets/pack.json"),
        icon_pack_json: None,
    },
    BundledAsset {
        id: "nord",
        theme_json: include_str!("../../assets/themes/nord/theme.json"),
        widget_pack_json: include_str!("../../assets/themes/nord/widgets/pack.json"),
        icon_pack_json: None,
    },
    BundledAsset {
        id: "prism",
        theme_json: include_str!("../../assets/themes/prism/theme.json"),
        widget_pack_json: include_str!("../../assets/themes/prism/widgets/pack.json"),
        icon_pack_json: Some(include_str!("../../assets/themes/prism/icons/pack.json")),
    },
    BundledAsset {
        id: "solarized",
        theme_json: include_str!("../../assets/themes/solarized/theme.json"),
        widget_pack_json: include_str!("../../assets/themes/solarized/widgets/pack.json"),
        icon_pack_json: None,
    },
    BundledAsset {
        id: "tokyo-night",
        theme_json: include_str!("../../assets/themes/tokyo-night/theme.json"),
        widget_pack_json: include_str!("../../assets/themes/tokyo-night/widgets/pack.json"),
        icon_pack_json: None,
    },
    BundledAsset {
        id: "liquid-glass",
        theme_json: include_str!("../../assets/themes/liquid-glass/theme.json"),
        widget_pack_json: include_str!("../../assets/themes/liquid-glass/widgets/pack.json"),
        icon_pack_json: None,
    },
    BundledAsset {
        id: "ios-glass",
        theme_json: include_str!("../../assets/themes/ios-glass/theme.json"),
        widget_pack_json: include_str!("../../assets/themes/ios-glass/widgets/pack.json"),
        icon_pack_json: None,
    },
    BundledAsset {
        id: "midnight",
        theme_json: include_str!("../../assets/themes/midnight/theme.json"),
        widget_pack_json: include_str!("../../assets/themes/midnight/widgets/pack.json"),
        icon_pack_json: None,
    },
    BundledAsset {
        id: "pure-black",
        theme_json: include_str!("../../assets/themes/pure-black/theme.json"),
        widget_pack_json: include_str!("../../assets/themes/pure-black/widgets/pack.json"),
        icon_pack_json: None,
    },
    BundledAsset {
        id: "pure-white",
        theme_json: include_str!("../../assets/themes/pure-white/theme.json"),
        widget_pack_json: include_str!("../../assets/themes/pure-white/widgets/pack.json"),
        icon_pack_json: None,
    },
];

pub struct ThemeManager;

impl ThemeManager {
    pub fn install_bundled_themes() {
        Self::install_bundled_themes_into(&log::themes_dir());
    }

    pub fn install_bundled_themes_into(themes_root: &Path) {
        let _ = fs::create_dir_all(themes_root);
        for theme in BUNDLED_THEMES {
            let dir = themes_root.join(theme.id);
            let pack = dir.join("widgets/pack.json");
            let marker = dir.join(BUNDLED_MARKER);
            if dir.join("theme.json").exists() {
                // Refresh a bundled pack the user never edited, so fixes to the
                // built-in themes reach existing installs. An edited pack is kept.
                let on_disk = fs::read_to_string(&pack).unwrap_or_default();
                let unedited = match fs::read_to_string(&marker) {
                    Ok(h) => h.trim() == fnv1a_hex(&on_disk),
                    Err(_) => {
                        on_disk == theme.widget_pack_json
                            || LEGACY_BUNDLED_PACKS.iter().any(|(id, old)| {
                                *id == theme.id && normalize_eol(old) == normalize_eol(&on_disk)
                            })
                    }
                };
                if unedited && on_disk != theme.widget_pack_json {
                    let _ = fs::write(&pack, theme.widget_pack_json);
                }
                if unedited {
                    let _ = fs::write(&marker, fnv1a_hex(theme.widget_pack_json));
                }
                continue;
            }
            let _ = fs::create_dir_all(dir.join("widgets"));
            let _ = fs::write(dir.join("theme.json"), theme.theme_json);
            let _ = fs::write(&pack, theme.widget_pack_json);
            let _ = fs::write(&marker, fnv1a_hex(theme.widget_pack_json));
            if let Some(icon_json) = theme.icon_pack_json {
                let _ = fs::create_dir_all(dir.join("icons"));
                let _ = fs::write(dir.join("icons/pack.json"), icon_json);
            }
        }
    }

    pub fn list_themes() -> Vec<InstalledTheme> {
        Self::list_themes_in(&log::themes_dir())
    }

    pub fn list_themes_in(themes_root: &Path) -> Vec<InstalledTheme> {
        let mut out = Vec::new();
        let Ok(entries) = fs::read_dir(themes_root) else {
            return out;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let id = entry.file_name().to_string_lossy().to_string();
            let manifest_path = path.join("theme.json");
            let manifest = if let Ok(raw) = fs::read_to_string(&manifest_path) {
                serde_json::from_str::<ThemeManifest>(&raw).unwrap_or_else(|_| ThemeManifest {
                    name: id.clone(),
                    ..Default::default()
                })
            } else {
                ThemeManifest {
                    name: id.clone(),
                    ..Default::default()
                }
            };
            out.push(InstalledTheme { id, path, manifest });
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Tokens for the user's settings: theme + pack + interface font + optional accent override.
    pub fn tokens_for(settings: &crate::config::AppSettings) -> ThemeTokens {
        Self::tokens_for_with_accent(settings, None)
    }

    pub fn tokens_for_with_accent(
        settings: &crate::config::AppSettings,
        wallpaper_accent: Option<ColorRgba>,
    ) -> ThemeTokens {
        let mut t = Self::load_tokens(settings.theme, settings.theme_pack.as_deref());
        if !settings.ui_font.trim().is_empty() {
            t.interface_font = settings.ui_font.trim().to_string();
        }
        let chosen_accent = match settings.accent_source {
            crate::config::AccentColorSource::ThemeDefault => None,
            crate::config::AccentColorSource::WindowsDwm => {
                crate::theme::tokens::get_windows_accent_color()
            }
            crate::config::AccentColorSource::WallpaperDominant => {
                wallpaper_accent.or_else(crate::theme::tokens::get_windows_accent_color)
            }
        };
        if let Some(acc) = chosen_accent {
            t.accent = acc;
            t.running_dot = acc;
            t.sheen_color = acc.with_alpha(0.28);
        }
        if ThemeTokens::is_transparent_mode(settings) {
            t.widget_card.a = (t.widget_card.a * 0.42).min(0.22);
            t.widget_card_hover.a = (t.widget_card_hover.a * 0.60).min(0.36);
            t.sheen_color.a = (t.sheen_color.a * 0.45).min(0.20);
        }
        t
    }

    pub fn load_tokens(app_theme: AppTheme, theme_pack: Option<&str>) -> ThemeTokens {
        Self::load_tokens_from(&log::themes_dir(), app_theme, theme_pack)
    }

    pub fn load_tokens_from(
        themes_root: &Path,
        app_theme: AppTheme,
        theme_pack: Option<&str>,
    ) -> ThemeTokens {
        let is_dark = ThemeTokens::resolve_is_dark(app_theme);
        let mut tokens = if is_dark {
            ThemeTokens::aurora_dark()
        } else {
            ThemeTokens::aurora_light()
        };

        let Some(pack_id) = theme_pack.filter(|s| !s.trim().is_empty()) else {
            return tokens;
        };
        let pack_file = themes_root.join(pack_id).join("widgets/pack.json");
        let Ok(raw) = fs::read_to_string(&pack_file) else {
            return tokens;
        };
        let stripped = strip_json_comments(&raw);
        let Ok(root) = serde_json::from_str::<Value>(&stripped) else {
            log::warn(format!(
                "Invalid widget pack JSON at {}",
                pack_file.display()
            ));
            return tokens;
        };

        if let Some(map) = root.get("tokens").and_then(|v| v.as_object()) {
            apply_token_map(&mut tokens, map);
        }
        let branch = if is_dark { "dark" } else { "light" };
        if let Some(map) = root.get(branch).and_then(|v| v.as_object()) {
            apply_token_map(&mut tokens, map);
        }
        tokens
    }

    pub fn export_theme_pack(theme_id: &str, dest_zip: &Path) -> std::io::Result<()> {
        let src_dir = log::themes_dir().join(theme_id);
        if !src_dir.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "Theme folder not found",
            ));
        }
        let file = fs::File::create(dest_zip)?;
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip_dir(&mut zip, &src_dir, Path::new(theme_id), options)?;
        zip.finish().map_err(std::io::Error::other)?;
        Ok(())
    }

    pub fn import_theme_pack(src_zip: &Path) -> std::io::Result<String> {
        let file = fs::File::open(src_zip)?;
        let mut archive = ZipArchive::new(file).map_err(std::io::Error::other)?;
        let themes_root = log::themes_dir();
        let fallback_name = src_zip
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("imported-theme")
            .to_string();
        let mut first_dir: Option<String> = None;

        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(std::io::Error::other)?;
            let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            if first_dir.is_none() {
                first_dir = rel
                    .components()
                    .next()
                    .map(|c| c.as_os_str().to_string_lossy().to_string());
            }
            let target = themes_root.join(&rel);
            if entry.is_dir() {
                fs::create_dir_all(&target)?;
            } else {
                if let Some(p) = target.parent() {
                    fs::create_dir_all(p)?;
                }
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf)?;
                fs::write(target, buf)?;
            }
        }
        Ok(first_dir.unwrap_or(fallback_name))
    }
}

fn zip_dir(
    zip: &mut ZipWriter<fs::File>,
    dir: &Path,
    prefix: &Path,
    options: SimpleFileOptions,
) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let rel = prefix.join(entry.file_name());
        if path.is_dir() {
            zip_dir(zip, &path, &rel, options)?;
        } else if path.is_file() {
            let bytes = fs::read(&path)?;
            zip.start_file(rel.to_string_lossy().replace('\\', "/"), options)
                .map_err(std::io::Error::other)?;
            zip.write_all(&bytes)?;
        }
    }
    Ok(())
}

fn parse_brush(val: &Value) -> Option<(ColorRgba, ColorRgba)> {
    if let Some(hex) = val.as_str() {
        let c = ColorRgba::from_hex(hex)?;
        return Some((c, c));
    }
    if let Some(obj) = val.as_object() {
        if let Some(stops) = obj.get("stops").and_then(|v| v.as_array()) {
            let first = stops.first()?.as_str().and_then(ColorRgba::from_hex)?;
            let last = stops
                .last()
                .and_then(|v| v.as_str())
                .and_then(ColorRgba::from_hex)
                .unwrap_or(first);
            return Some((first, last));
        }
    }
    None
}

fn apply_token_map(tokens: &mut ThemeTokens, map: &serde_json::Map<String, Value>) {
    let entries: HashMap<&str, &Value> = map.iter().map(|(k, v)| (k.as_str(), v)).collect();
    if let Some(v) = entries.get("DockMaterial").and_then(|v| parse_brush(v)) {
        tokens.dock_material_top = v.0;
        tokens.dock_material_bottom = v.1;
    }
    if let Some(v) = entries.get("MenuMaterial").and_then(|v| parse_brush(v)) {
        tokens.menu_material_top = v.0;
        tokens.menu_material_bottom = v.1;
    }
    if let Some(v) = entries.get("WidgetCard").and_then(|v| parse_brush(v)) {
        tokens.widget_card = v.0;
    }
    if let Some(v) = entries.get("WidgetCardHover").and_then(|v| parse_brush(v)) {
        tokens.widget_card_hover = v.0;
    }
    if let Some(v) = entries
        .get("DynamicIslandMaterial")
        .and_then(|v| parse_brush(v))
    {
        tokens.dynamic_island_material = v.0;
    }
    if let Some(v) = entries.get("WidgetAccent").and_then(|v| parse_brush(v)) {
        tokens.accent = v.0;
    }
    if let Some(v) = entries
        .get("WidgetAccentSecondary")
        .and_then(|v| parse_brush(v))
    {
        tokens.accent_secondary = v.0;
    }
    if let Some(v) = entries.get("TextPrimary").and_then(|v| parse_brush(v)) {
        tokens.text_primary = v.0;
    }
    if let Some(v) = entries.get("TextSecondary").and_then(|v| parse_brush(v)) {
        tokens.text_secondary = v.0;
    }
    if let Some(v) = entries.get("BorderRim").and_then(|v| parse_brush(v)) {
        tokens.border_rim = v.0;
    }
    if let Some(v) = entries
        .get("ForegroundCapsule")
        .and_then(|v| parse_brush(v))
    {
        tokens.foreground_capsule = v.0;
    }
    if let Some(v) = entries.get("RunningDot").and_then(|v| parse_brush(v)) {
        tokens.running_dot = v.0;
    }
    if let Some(font) = entries.get("InterfaceFont").and_then(|v| v.as_str()) {
        tokens.interface_font = font.to_string();
    }
    if let Some(r) = entries.get("WidgetRadius").and_then(|v| v.as_f64()) {
        tokens.widget_radius = (r as f32).clamp(0.0, 24.0);
    }
    if let Some(r) = entries.get("DockRadius").and_then(|v| v.as_f64()) {
        tokens.dock_radius_override = Some((r as f32).clamp(0.0, 32.0));
    }
}

/// Strips `//` line comments and trailing commas so hand-written `pack.json` files load.
pub fn strip_json_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_str = false;
    let mut escaped = false;
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        out.push(c);
        i += 1;
    }

    // Remove trailing commas before `}` or `]`
    let mut clean = String::with_capacity(out.len());
    let out_chars: Vec<char> = out.chars().collect();
    let mut j = 0;
    in_str = false;
    escaped = false;
    while j < out_chars.len() {
        let c = out_chars[j];
        if in_str {
            clean.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_str = false;
            }
            j += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            clean.push(c);
            j += 1;
            continue;
        }
        if c == ',' {
            let mut k = j + 1;
            while k < out_chars.len() && out_chars[k].is_whitespace() {
                k += 1;
            }
            if k < out_chars.len() && (out_chars[k] == '}' || out_chars[k] == ']') {
                j += 1;
                continue;
            }
        }
        clean.push(c);
        j += 1;
    }
    clean
}

/// Marker beside a bundled pack: hash of the `widgets/pack.json` we last wrote.
const BUNDLED_MARKER: &str = ".bundled";

/// Bundled `widgets/pack.json` contents from earlier releases, written before the
/// marker existed; an install still holding one of these was never edited.
const LEGACY_BUNDLED_PACKS: &[(&str, &str)] = &[(
    "pure-white",
    r##"{
  "tokens": {
    "WidgetAccent": "#FF2563EB",
    "WidgetAccentSecondary": "#FF4F46E5",
    "WidgetRadius": 10,
    "DockRadius": 16,
    "DockMaterial": { "stops": ["#FCFFFFFF", "#FFF4F5F7"], "direction": "vertical" },
    "MenuMaterial": { "stops": ["#FCFFFFFF", "#FFF8FAFC"], "direction": "vertical" },
    "WidgetCard": "#120F172A",
    "WidgetCardHover": "#220F172A",
    "BorderRim": "#300F172A",
    "TextPrimary": "#FF0F172A",
    "TextSecondary": "#FF475569"
  }
}"##,
)];

fn normalize_eol(s: &str) -> String {
    s.replace("\r\n", "\n").trim().to_string()
}

/// Small stable hash (FNV-1a, 64-bit) of a pack file, line endings ignored.
pub(crate) fn fnv1a_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in normalize_eol(s).bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}
