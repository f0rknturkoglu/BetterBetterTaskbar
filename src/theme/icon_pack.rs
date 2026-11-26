use crate::log;
use crate::theme::packs::{strip_json_comments, ThemeManifest};
use crate::theme::tokens::ColorRgba;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum FallbackPlateShape {
    #[default]
    None,
    Leaf,
    Petal,
    Rounded,
    Circle,
    Squircle,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SharpCorner {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FallbackPlate {
    pub shape: FallbackPlateShape,
    #[serde(rename = "sharpCorner")]
    pub sharp_corner: SharpCorner,
    #[serde(rename = "cornerRadius")]
    pub corner_radius: f32,
    pub background: String,
    #[serde(rename = "iconScale")]
    pub icon_scale: f32,
}

impl Default for FallbackPlate {
    fn default() -> Self {
        Self {
            shape: FallbackPlateShape::None,
            sharp_corner: SharpCorner::TopRight,
            corner_radius: 0.42,
            background: "auto".to_string(),
            icon_scale: 0.64,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
struct IconPackFile {
    icons: HashMap<String, String>,
    fallback: Option<FallbackPlate>,
}

#[derive(Debug, Clone)]
pub struct IconMatcher {
    icons_dir: PathBuf,
    mappings: HashMap<String, PathBuf>,
    pub fallback: Option<FallbackPlate>,
    pub preserve_original_icons: bool,
}

impl IconMatcher {
    pub fn load(theme_pack: Option<&str>, theme_application_icons: bool) -> Self {
        Self::load_from(&log::themes_dir(), theme_pack, theme_application_icons)
    }

    pub fn load_from(
        themes_root: &Path,
        theme_pack: Option<&str>,
        theme_application_icons: bool,
    ) -> Self {
        let Some(pack_id) = theme_pack.filter(|s| !s.trim().is_empty()) else {
            return Self::empty();
        };
        let theme_dir = themes_root.join(pack_id);
        let manifest = fs::read_to_string(theme_dir.join("theme.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<ThemeManifest>(&s).ok())
            .unwrap_or_default();

        if !theme_application_icons || manifest.preserve_original_icons {
            return Self {
                icons_dir: theme_dir.join("icons"),
                mappings: HashMap::new(),
                fallback: None,
                preserve_original_icons: true,
            };
        }

        let icons_dir = theme_dir.join("icons");
        let pack_path = icons_dir.join("pack.json");
        let parsed = fs::read_to_string(&pack_path)
            .ok()
            .map(|s| strip_json_comments(&s))
            .and_then(|s| serde_json::from_str::<IconPackFile>(&s).ok())
            .unwrap_or_default();

        let mut mappings = HashMap::new();
        for (key, rel) in parsed.icons {
            if let Some(safe) = safe_resolve_inside(&icons_dir, &rel) {
                mappings.insert(key.to_ascii_lowercase(), safe);
            }
        }

        Self {
            icons_dir,
            mappings,
            fallback: parsed.fallback.map(|mut fb| {
                fb.corner_radius = fb.corner_radius.clamp(0.0, 0.5);
                fb.icon_scale = fb.icon_scale.clamp(0.2, 1.0);
                fb
            }),
            preserve_original_icons: false,
        }
    }

    pub fn empty() -> Self {
        Self {
            icons_dir: PathBuf::new(),
            mappings: HashMap::new(),
            fallback: None,
            preserve_original_icons: true,
        }
    }

    pub fn resolve_special(&self, special_key: &str) -> Option<PathBuf> {
        if self.preserve_original_icons {
            return None;
        }
        self.mappings
            .get(&special_key.to_ascii_lowercase())
            .filter(|p| p.is_file())
            .cloned()
    }

    /// Matches in OpenTaskbar priority order: AUMID -> Package name -> Full path -> File name -> Stem -> implicit <stem>.png
    pub fn resolve_app(&self, aumid: Option<&str>, exe_path: Option<&str>) -> Option<PathBuf> {
        if self.preserve_original_icons {
            return None;
        }
        if let Some(id) = aumid {
            let lower = id.to_ascii_lowercase();
            if let Some(p) = self.mappings.get(&lower).filter(|p| p.is_file()) {
                return Some(p.clone());
            }
            if let Some(pkg) = lower.split('_').next() {
                if let Some(p) = self.mappings.get(pkg).filter(|p| p.is_file()) {
                    return Some(p.clone());
                }
            }
        }
        if let Some(full) = exe_path {
            let lower = full.to_ascii_lowercase();
            if let Some(p) = self.mappings.get(&lower).filter(|p| p.is_file()) {
                return Some(p.clone());
            }
            let path = Path::new(full);
            if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                if let Some(p) = self
                    .mappings
                    .get(&fname.to_ascii_lowercase())
                    .filter(|p| p.is_file())
                {
                    return Some(p.clone());
                }
            }
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                let stem_lower = stem.to_ascii_lowercase();
                if let Some(p) = self.mappings.get(&stem_lower).filter(|p| p.is_file()) {
                    return Some(p.clone());
                }
                for candidate in [
                    self.icons_dir.join(format!("{stem_lower}.png")),
                    self.icons_dir
                        .join("icons")
                        .join(format!("{stem_lower}.png")),
                ] {
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
        None
    }
}

fn safe_resolve_inside(root: &Path, rel: &str) -> Option<PathBuf> {
    if rel.contains("..") || Path::new(rel).is_absolute() {
        return None;
    }
    Some(root.join(rel))
}

/// Extracts a pleasant dominant accent color from RGBA8888 pixels (for album art & fallback plates).
pub fn extract_dominant_color(rgba: &[u8], width: u32, height: u32) -> Option<ColorRgba> {
    if rgba.len() < 4 || width == 0 || height == 0 {
        return None;
    }
    let total_pixels = (width * height) as usize;
    let step = (total_pixels / 256).max(1);
    let mut sum_r = 0.0f64;
    let mut sum_g = 0.0f64;
    let mut sum_b = 0.0f64;
    let mut weight_sum = 0.0f64;

    for idx in (0..total_pixels).step_by(step) {
        let offset = idx * 4;
        if offset + 3 >= rgba.len() {
            break;
        }
        let r = rgba[offset] as f64 / 255.0;
        let g = rgba[offset + 1] as f64 / 255.0;
        let b = rgba[offset + 2] as f64 / 255.0;
        let a = rgba[offset + 3] as f64 / 255.0;
        if a < 0.25 {
            continue;
        }
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let sat = if max_c > 0.01 {
            (max_c - min_c) / max_c
        } else {
            0.0
        };
        // Prefer vibrant mid-brightness colors over near-black or near-white pixels
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let luma_weight = if (0.12..=0.88).contains(&luma) {
            1.0
        } else {
            0.25
        };
        let w = a * (0.25 + sat * 2.5) * luma_weight;
        sum_r += r * w;
        sum_g += g * w;
        sum_b += b * w;
        weight_sum += w;
    }

    if weight_sum <= 0.001 {
        return None;
    }
    Some(ColorRgba::new(
        (sum_r / weight_sum) as f32,
        (sum_g / weight_sum) as f32,
        (sum_b / weight_sum) as f32,
        1.0,
    ))
}
