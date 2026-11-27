use crate::config::{AppSettings, AppTheme, SurfaceBackground, SurfaceKind, SurfaceStyle};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct ColorRgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl ColorRgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        let h = hex.trim().trim_start_matches('#');
        let parse_byte = |s: &str| u8::from_str_radix(s, 16).ok();
        match h.len() {
            6 => {
                let r = parse_byte(&h[0..2])? as f32 / 255.0;
                let g = parse_byte(&h[2..4])? as f32 / 255.0;
                let b = parse_byte(&h[4..6])? as f32 / 255.0;
                Some(Self::new(r, g, b, 1.0))
            }
            8 => {
                let a = parse_byte(&h[0..2])? as f32 / 255.0;
                let r = parse_byte(&h[2..4])? as f32 / 255.0;
                let g = parse_byte(&h[4..6])? as f32 / 255.0;
                let b = parse_byte(&h[6..8])? as f32 / 255.0;
                Some(Self::new(r, g, b, a))
            }
            _ => None,
        }
    }

    pub fn with_alpha(self, alpha: f32) -> Self {
        Self {
            a: (self.a * alpha).clamp(0.0, 1.0),
            ..self
        }
    }

    pub fn to_hex(self) -> String {
        let a = (self.a.clamp(0.0, 1.0) * 255.0).round() as u8;
        let r = (self.r.clamp(0.0, 1.0) * 255.0).round() as u8;
        let g = (self.g.clamp(0.0, 1.0) * 255.0).round() as u8;
        let b = (self.b.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{a:02X}{r:02X}{g:02X}{b:02X}")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GradientStop {
    pub color: ColorRgba,
    pub position: f32,
}

#[derive(Debug, Clone)]
pub struct ThemeTokens {
    pub is_dark: bool,
    pub dock_material_top: ColorRgba,
    pub dock_material_bottom: ColorRgba,
    pub menu_material_top: ColorRgba,
    pub menu_material_bottom: ColorRgba,
    pub widget_card: ColorRgba,
    pub widget_card_hover: ColorRgba,
    pub settings_bg: ColorRgba,
    pub settings_card: ColorRgba,
    pub dynamic_island_material: ColorRgba,
    pub sheen_color: ColorRgba,
    pub border_rim: ColorRgba,
    pub text_primary: ColorRgba,
    pub text_secondary: ColorRgba,
    pub accent: ColorRgba,
    pub accent_secondary: ColorRgba,
    pub success: ColorRgba,
    pub warning: ColorRgba,
    pub danger: ColorRgba,
    pub foreground_capsule: ColorRgba,
    pub running_dot: ColorRgba,
    pub interface_font: String,
    pub dock_radius_override: Option<f32>,
    pub widget_radius: f32,
}

impl ThemeTokens {
    pub fn aurora_dark() -> Self {
        Self {
            is_dark: true,
            dock_material_top: ColorRgba::from_hex("#E6161922").unwrap(),
            dock_material_bottom: ColorRgba::from_hex("#EB0B0D14").unwrap(),
            menu_material_top: ColorRgba::from_hex("#F0181C26").unwrap(),
            menu_material_bottom: ColorRgba::from_hex("#F50E1118").unwrap(),
            widget_card: ColorRgba::from_hex("#22FFFFFF").unwrap(),
            widget_card_hover: ColorRgba::from_hex("#34FFFFFF").unwrap(),
            settings_bg: ColorRgba::from_hex("#F211141C").unwrap(),
            settings_card: ColorRgba::from_hex("#18FFFFFF").unwrap(),
            dynamic_island_material: ColorRgba::from_hex("#F20A0C12").unwrap(),
            sheen_color: ColorRgba::from_hex("#2EFFFFFF").unwrap(),
            border_rim: ColorRgba::from_hex("#38FFFFFF").unwrap(),
            text_primary: ColorRgba::from_hex("#FFF3F6FC").unwrap(),
            text_secondary: ColorRgba::from_hex("#FFA8B2C5").unwrap(),
            accent: ColorRgba::from_hex("#FF60A5FA").unwrap(),
            accent_secondary: ColorRgba::from_hex("#FFA78BFA").unwrap(),
            success: ColorRgba::from_hex("#FF34D399").unwrap(),
            warning: ColorRgba::from_hex("#FFFBBF24").unwrap(),
            danger: ColorRgba::from_hex("#FFF87171").unwrap(),
            foreground_capsule: ColorRgba::from_hex("#36FFFFFF").unwrap(),
            running_dot: ColorRgba::from_hex("#FF93C5FD").unwrap(),
            interface_font: "Segoe UI Variable Text".to_string(),
            dock_radius_override: None,
            widget_radius: 10.0,
        }
    }

    pub fn aurora_light() -> Self {
        Self {
            is_dark: false,
            dock_material_top: ColorRgba::from_hex("#DCF4F7FC").unwrap(),
            dock_material_bottom: ColorRgba::from_hex("#E4E4ECF7").unwrap(),
            menu_material_top: ColorRgba::from_hex("#ECF8FAFF").unwrap(),
            menu_material_bottom: ColorRgba::from_hex("#F0EAEFF8").unwrap(),
            widget_card: ColorRgba::from_hex("#55FFFFFF").unwrap(),
            widget_card_hover: ColorRgba::from_hex("#88FFFFFF").unwrap(),
            settings_bg: ColorRgba::from_hex("#F4F3F6FB").unwrap(),
            settings_card: ColorRgba::from_hex("#99FFFFFF").unwrap(),
            dynamic_island_material: ColorRgba::from_hex("#E8141720").unwrap(),
            sheen_color: ColorRgba::from_hex("#99FFFFFF").unwrap(),
            border_rim: ColorRgba::from_hex("#44141E30").unwrap(),
            text_primary: ColorRgba::from_hex("#FF121826").unwrap(),
            text_secondary: ColorRgba::from_hex("#FF526077").unwrap(),
            accent: ColorRgba::from_hex("#FF2563EB").unwrap(),
            accent_secondary: ColorRgba::from_hex("#FF7C3AED").unwrap(),
            success: ColorRgba::from_hex("#FF059669").unwrap(),
            warning: ColorRgba::from_hex("#FFD97706").unwrap(),
            danger: ColorRgba::from_hex("#FFDC2626").unwrap(),
            foreground_capsule: ColorRgba::from_hex("#320F172A").unwrap(),
            running_dot: ColorRgba::from_hex("#FF2563EB").unwrap(),
            interface_font: "Segoe UI Variable Text".to_string(),
            dock_radius_override: None,
            widget_radius: 10.0,
        }
    }

    pub fn resolve_is_dark(theme: AppTheme) -> bool {
        match theme {
            AppTheme::Dark => true,
            AppTheme::Light => false,
            AppTheme::System => is_windows_dark_mode(),
        }
    }

    pub fn is_transparent_mode(settings: &AppSettings) -> bool {
        settings.dock_surface.background == SurfaceBackground::None
            || settings.menu_surface.background == SurfaceBackground::None
    }

    /// Applies per-surface material mode (Glass / Solid / None) and user opacity/border overrides.
    pub fn resolve_surface_colors(
        &self,
        settings: &AppSettings,
        kind: SurfaceKind,
    ) -> (ColorRgba, ColorRgba, ColorRgba, f32, bool) {
        let style: &SurfaceStyle = settings.surface_style(kind);
        let (base_top, base_bottom) = match kind {
            SurfaceKind::Dock => (self.dock_material_top, self.dock_material_bottom),
            // Popups use the dock's material so cards, flyouts and the bar read as one
            // surface (they drifted apart in dark mode / theme packs).
            SurfaceKind::Menu | SurfaceKind::Widget => {
                (self.dock_material_top, self.dock_material_bottom)
            }
            SurfaceKind::Settings => (self.settings_bg, self.settings_bg),
        };

        let border = style
            .border_color
            .as_deref()
            .and_then(ColorRgba::from_hex)
            .unwrap_or(self.border_rim);

        if matches!(kind, SurfaceKind::Menu | SurfaceKind::Widget)
            && Self::is_transparent_mode(settings)
        {
            return (
                ColorRgba {
                    a: 0.14,
                    ..base_top
                },
                ColorRgba {
                    a: 0.09,
                    ..base_bottom
                },
                border.with_alpha((border.a * 0.65).clamp(0.18, 0.42)),
                (style.border_thickness as f32).clamp(0.75, 1.5),
                true,
            );
        }

        match style.background {
            SurfaceBackground::None => (
                ColorRgba::new(0.0, 0.0, 0.0, 0.0),
                ColorRgba::new(0.0, 0.0, 0.0, 0.0),
                ColorRgba::new(0.0, 0.0, 0.0, 0.0),
                0.0,
                false,
            ),
            SurfaceBackground::Solid => (
                ColorRgba { a: 1.0, ..base_top },
                ColorRgba {
                    a: 1.0,
                    ..base_bottom
                },
                border,
                style.border_thickness as f32,
                true,
            ),
            SurfaceBackground::Glass => {
                let op = style.opacity.clamp(0.0, 1.0) as f32;
                (
                    ColorRgba { a: op, ..base_top },
                    ColorRgba {
                        a: op,
                        ..base_bottom
                    },
                    border,
                    style.border_thickness as f32,
                    true,
                )
            }
        }
    }
}

pub fn is_windows_dark_mode() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
        let mut val: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        );
        if status.is_ok() {
            return val == 0;
        }
    }
    true
}

pub fn get_windows_accent_color() -> Option<ColorRgba> {
    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
        let mut abgr: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\DWM"),
            w!("AccentColor"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut abgr as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        );
        if status.is_ok() {
            let r = (abgr & 0xFF) as f32 / 255.0;
            let g = ((abgr >> 8) & 0xFF) as f32 / 255.0;
            let b = ((abgr >> 16) & 0xFF) as f32 / 255.0;
            return Some(ColorRgba::new(r, g, b, 1.0));
        }
    }
    None
}
