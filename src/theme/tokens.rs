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

    /// Parses `#RRGGBB` or `#RRGGBBAA` (standard CSS / TranslucentTB order) into normalized RGBA.
    pub fn from_hex_rgba(hex: &str) -> Option<Self> {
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
                let r = parse_byte(&h[0..2])? as f32 / 255.0;
                let g = parse_byte(&h[2..4])? as f32 / 255.0;
                let b = parse_byte(&h[4..6])? as f32 / 255.0;
                let a = parse_byte(&h[6..8])? as f32 / 255.0;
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
            SurfaceBackground::Glass | SurfaceBackground::LiquidGlass => {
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

    /// Full resolution for the dock surface supporting Per-App `#RRGGBBAA` + title glob rules,
    /// State Matrix profiles, TranslucentTB Clear window-overlap hint, and force-hide triggers.
    pub fn resolve_dock_surface_full(
        &self,
        settings: &AppSettings,
        dyn_state: crate::config::DynamicSurfaceState,
        active_exe: &str,
        active_title: &str,
    ) -> ResolvedDockSurface {
        // 1. Per-app + title glob rules win first
        if let Some(rule) = settings
            .app_surface_rules
            .iter()
            .find(|r| r.matches_window(active_exe, active_title))
        {
            let tint = rule.tint_hex.as_deref().and_then(ColorRgba::from_hex_rgba);
            let base_top = tint.unwrap_or(self.dock_material_top);
            let base_bot = tint.unwrap_or(self.dock_material_bottom);
            let border = self.border_rim;
            let bt = settings.dock_surface.border_thickness as f32;
            let tint_has_alpha = rule
                .tint_hex
                .as_deref()
                .is_some_and(|h| h.trim_start_matches('#').len() == 8);
            let eff_alpha = if tint_has_alpha {
                base_top.a
            } else {
                rule.opacity.clamp(0.0, 1.0) as f32
            };
            return match rule.background {
                SurfaceBackground::None => ResolvedDockSurface {
                    top: ColorRgba::new(0.0, 0.0, 0.0, 0.0),
                    bot: ColorRgba::new(0.0, 0.0, 0.0, 0.0),
                    border: ColorRgba::new(0.0, 0.0, 0.0, 0.0),
                    border_thickness: 0.0,
                    visible: false,
                    hint_visible: false,
                    force_hide: rule.force_hide,
                    use_liquid_glass: false,
                },
                SurfaceBackground::Solid => ResolvedDockSurface {
                    top: ColorRgba { a: 1.0, ..base_top },
                    bot: ColorRgba { a: 1.0, ..base_bot },
                    border,
                    border_thickness: bt,
                    visible: true,
                    hint_visible: false,
                    force_hide: rule.force_hide,
                    use_liquid_glass: false,
                },
                SurfaceBackground::Glass => ResolvedDockSurface {
                    top: ColorRgba {
                        a: eff_alpha,
                        ..base_top
                    },
                    bot: ColorRgba {
                        a: eff_alpha,
                        ..base_bot
                    },
                    border,
                    border_thickness: bt,
                    visible: true,
                    hint_visible: false,
                    force_hide: rule.force_hide,
                    use_liquid_glass: false,
                },
                SurfaceBackground::LiquidGlass => ResolvedDockSurface {
                    top: ColorRgba {
                        a: eff_alpha.max(0.22),
                        ..base_top
                    },
                    bot: ColorRgba {
                        a: eff_alpha.max(0.24),
                        ..base_bot
                    },
                    border: border.with_alpha(0.75),
                    border_thickness: bt.max(1.0),
                    visible: true,
                    hint_visible: false,
                    force_hide: rule.force_hide,
                    use_liquid_glass: true,
                },
            };
        }

        // 2. State Matrix profile if explicitly enabled for current state
        let state_prof = match dyn_state {
            crate::config::DynamicSurfaceState::Desktop => &settings.surface_state_matrix.desktop,
            crate::config::DynamicSurfaceState::NormalWindow => {
                &settings.surface_state_matrix.normal_window
            }
            crate::config::DynamicSurfaceState::MaximizedWindow => {
                &settings.surface_state_matrix.maximized_window
            }
            crate::config::DynamicSurfaceState::FullscreenGame => {
                &settings.surface_state_matrix.fullscreen_game
            }
            crate::config::DynamicSurfaceState::StartMenuOpen => {
                &settings.surface_state_matrix.start_menu_open
            }
            crate::config::DynamicSurfaceState::BatterySaver => {
                &settings.surface_state_matrix.battery_saver
            }
        };
        if state_prof.enabled {
            let tint = state_prof
                .tint_rgba
                .as_deref()
                .and_then(ColorRgba::from_hex_rgba);
            let base_top = tint.unwrap_or(self.dock_material_top);
            let base_bot = tint.unwrap_or(self.dock_material_bottom);
            let bt = settings.dock_surface.border_thickness as f32;
            let force_hide = state_prof.auto_hide_override == Some(true);
            let alpha = match state_prof.background {
                SurfaceBackground::None => 0.0,
                SurfaceBackground::Solid => 1.0,
                SurfaceBackground::Glass | SurfaceBackground::LiquidGlass => {
                    if state_prof
                        .tint_rgba
                        .as_deref()
                        .is_some_and(|h| h.trim_start_matches('#').len() == 8)
                    {
                        base_top.a
                    } else {
                        state_prof.opacity.clamp(0.0, 1.0) as f32
                    }
                }
            };
            let visible = state_prof.background != SurfaceBackground::None;
            return ResolvedDockSurface {
                top: ColorRgba {
                    a: alpha,
                    ..base_top
                },
                bot: ColorRgba {
                    a: alpha,
                    ..base_bot
                },
                border: if visible {
                    self.border_rim
                } else {
                    ColorRgba::new(0.0, 0.0, 0.0, 0.0)
                },
                border_thickness: if visible { bt } else { 0.0 },
                visible,
                hint_visible: false,
                force_hide,
                use_liquid_glass: state_prof.background == SurfaceBackground::LiquidGlass,
            };
        }

        // 3. Base surface + dynamic clear/opacity rules
        let (top, bot, border, bt, vis, hint_vis) =
            self.resolve_dock_surface_with_rules(settings, dyn_state, active_exe);
        ResolvedDockSurface {
            top,
            bot,
            border,
            border_thickness: bt,
            visible: vis,
            hint_visible: hint_vis,
            force_hide: false,
            use_liquid_glass: settings.dock_surface.background == SurfaceBackground::LiquidGlass,
        }
    }

    /// Resolves Dock surface colors combining per-app rules (`app_surface_rules`),
    /// dynamic desktop/window/maximized states, and Clear-mode adaptive window veil.
    /// Returns `(top, bottom, border, border_thickness, is_normal_surface, is_clear_hint)`.
    pub fn resolve_dock_surface_with_rules(
        &self,
        settings: &AppSettings,
        dyn_state: crate::config::DynamicSurfaceState,
        active_exe: &str,
    ) -> (ColorRgba, ColorRgba, ColorRgba, f32, bool, bool) {
        let norm_active = active_exe.trim().to_ascii_lowercase();
        if !norm_active.is_empty() {
            if let Some(rule) = settings.app_surface_rules.iter().find(|r| {
                let p = r.process_name.trim().to_ascii_lowercase();
                !p.is_empty()
                    && (p == norm_active
                        || p.trim_end_matches(".exe") == norm_active.trim_end_matches(".exe"))
            }) {
                let tint = rule.tint_hex.as_deref().and_then(ColorRgba::from_hex);
                let base_top = tint.unwrap_or(self.dock_material_top);
                let base_bot = tint.unwrap_or(self.dock_material_bottom);
                let border = self.border_rim;
                let bt = settings.dock_surface.border_thickness as f32;
                return match rule.background {
                    SurfaceBackground::None => (
                        ColorRgba::new(0.0, 0.0, 0.0, 0.0),
                        ColorRgba::new(0.0, 0.0, 0.0, 0.0),
                        ColorRgba::new(0.0, 0.0, 0.0, 0.0),
                        0.0,
                        false,
                        false,
                    ),
                    SurfaceBackground::Solid => (
                        ColorRgba { a: 1.0, ..base_top },
                        ColorRgba { a: 1.0, ..base_bot },
                        border,
                        bt,
                        true,
                        false,
                    ),
                    SurfaceBackground::Glass | SurfaceBackground::LiquidGlass => {
                        let a = rule.opacity.clamp(0.0, 1.0) as f32;
                        (
                            ColorRgba { a, ..base_top },
                            ColorRgba { a, ..base_bot },
                            border,
                            bt,
                            true,
                            false,
                        )
                    }
                };
            }
        }

        let (mut top, mut bot, mut border, mut bt, vis) =
            self.resolve_surface_colors(settings, SurfaceKind::Dock);
        let mut hint_vis = false;
        if !vis {
            let base_hint = settings.clear_window_hint_opacity.clamp(0.0, 0.80) as f32;
            match dyn_state {
                crate::config::DynamicSurfaceState::Desktop => {}
                crate::config::DynamicSurfaceState::NormalWindow
                | crate::config::DynamicSurfaceState::StartMenuOpen
                    if base_hint > 0.005 =>
                {
                    top = ColorRgba {
                        a: base_hint,
                        ..self.dock_material_top
                    };
                    bot = ColorRgba {
                        a: (base_hint + 0.04).min(0.85),
                        ..self.dock_material_bottom
                    };
                    border = self.border_rim.with_alpha(0.50);
                    bt = 0.85;
                    hint_vis = true;
                }
                crate::config::DynamicSurfaceState::MaximizedWindow
                | crate::config::DynamicSurfaceState::FullscreenGame
                | crate::config::DynamicSurfaceState::BatterySaver
                    if base_hint > 0.005 =>
                {
                    top = ColorRgba {
                        a: (base_hint + 0.08).min(0.85),
                        ..self.dock_material_top
                    };
                    bot = ColorRgba {
                        a: (base_hint + 0.12).min(0.88),
                        ..self.dock_material_bottom
                    };
                    border = self.border_rim.with_alpha(0.65);
                    bt = 1.0;
                    hint_vis = true;
                }
                _ => {}
            }
        } else if settings.dynamic_surface_enabled {
            match dyn_state {
                crate::config::DynamicSurfaceState::Desktop => {
                    let scale = (settings.dynamic_desktop_opacity as f32 / 0.82).clamp(0.15, 1.0);
                    top.a = (top.a * scale).clamp(0.06, 1.0);
                    bot.a = (bot.a * scale).clamp(0.06, 1.0);
                }
                crate::config::DynamicSurfaceState::MaximizedWindow
                | crate::config::DynamicSurfaceState::FullscreenGame
                | crate::config::DynamicSurfaceState::BatterySaver => {
                    let floor = settings.dynamic_maximized_opacity as f32;
                    top.a = top.a.max(floor);
                    bot.a = bot.a.max(floor);
                }
                crate::config::DynamicSurfaceState::NormalWindow
                | crate::config::DynamicSurfaceState::StartMenuOpen => {}
            }
        }
        (top, bot, border, bt, vis, hint_vis)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ResolvedDockSurface {
    pub top: ColorRgba,
    pub bot: ColorRgba,
    pub border: ColorRgba,
    pub border_thickness: f32,
    pub visible: bool,
    pub hint_visible: bool,
    pub force_hide: bool,
    pub use_liquid_glass: bool,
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
