use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DockPosition {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DockContentAlignment {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AppTheme {
    Dark,
    Light,
    #[default]
    System,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AutoHideMode {
    #[default]
    Disabled,
    Smart,
    Always,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DockLayout {
    #[default]
    Floating,
    Split,
    FullWidth,
}

/// When screen-corner actions are armed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum HotCornersMode {
    Off,
    /// Only while the dock is a full-width taskbar.
    #[default]
    FullTaskbarOnly,
    Always,
}

/// What resting the pointer in a screen corner does.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum HotCornerAction {
    #[default]
    None,
    ShowDesktop,
    TaskView,
    StartMenu,
    Launcher,
    Notifications,
    QuickSettings,
    LockPc,
}

impl HotCornerAction {
    pub const ALL: [HotCornerAction; 8] = [
        HotCornerAction::None,
        HotCornerAction::ShowDesktop,
        HotCornerAction::TaskView,
        HotCornerAction::StartMenu,
        HotCornerAction::Launcher,
        HotCornerAction::Notifications,
        HotCornerAction::QuickSettings,
        HotCornerAction::LockPc,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HotCornerAction::None => "Nothing",
            HotCornerAction::ShowDesktop => "Show desktop",
            HotCornerAction::TaskView => "Task View",
            HotCornerAction::StartMenu => "Start menu",
            HotCornerAction::Launcher => "Smart Launcher",
            HotCornerAction::Notifications => "Notifications",
            HotCornerAction::QuickSettings => "Quick Settings",
            HotCornerAction::LockPc => "Lock PC",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|a| *a == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum EmptySpaceDoubleClickAction {
    Off,
    #[default]
    ShowDesktop,
    LockPc,
    ToggleLauncher,
    Sleep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DynamicSurfaceState {
    Desktop,
    #[default]
    NormalWindow,
    MaximizedWindow,
    FullscreenGame,
    StartMenuOpen,
    BatterySaver,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DockSize {
    #[default]
    Compact,
    Medium,
    Large,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DockEdge {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum OpenIndicatorStyle {
    Dot,
    LargeDot,
    #[default]
    Line,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum MagnificationSpeed {
    Slow,
    #[default]
    Normal,
    Fast,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ClockStyle {
    #[default]
    Standard,
    Flip,
    AnalogMinimal,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AutomationSettings {
    pub pause_media_on_meeting: bool,
    pub focus_mode_on_pomodoro: bool,
    pub save_battery_on_energy_saver: bool,
}

impl Default for AutomationSettings {
    fn default() -> Self {
        Self {
            pause_media_on_meeting: false,
            focus_mode_on_pomodoro: false,
            save_battery_on_energy_saver: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum HotkeyChoice {
    Disabled,
    #[default]
    AltSpace,
    CtrlSpace,
    CtrlAltSpace,
    CtrlAltD,
    WinAltD,
}

impl HotkeyChoice {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Disabled => "Disabled",
            Self::AltSpace => "Alt+Space",
            Self::CtrlSpace => "Ctrl+Space",
            Self::CtrlAltSpace => "Ctrl+Alt+Space",
            Self::CtrlAltD => "Ctrl+Alt+D",
            Self::WinAltD => "Win+Alt+D",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum StartButtonAction {
    #[default]
    WindowsStart,
    Launcher,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum StartButtonPlacement {
    #[default]
    Start,
    End,
    Hidden,
    InWidgets,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ClockDateStyle {
    #[default]
    DayAndShortDate,
    ShortDateOnly,
    NumericDate,
    Hidden,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ClockDateFormat {
    #[default]
    System,
    DdMmYyyy,
    DdMmYy,
    MmDdYyyy,
    YyyyMmDd,
    DdMmYyyyDots,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ClockDateLayout {
    #[default]
    Beside,
    Below,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum TemperatureUnit {
    #[default]
    Celsius,
    Fahrenheit,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SecondaryAppScope {
    #[default]
    CurrentMonitorOnly,
    AllMonitors,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum WidgetDensityMode {
    #[default]
    Auto,
    Compact,
    Full,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DynamicIslandVisibilityMode {
    #[default]
    Always,
    DesktopOnly,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DockWidthMode {
    #[default]
    Auto,
    Pixels,
    Percent,
    Fill,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DockHeightMode {
    #[default]
    Auto,
    Pixels,
    Percent,
    Fill,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DockGapUnit {
    #[default]
    Pixels,
    Percent,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SurfaceBackground {
    #[default]
    Glass,
    Solid,
    #[serde(alias = "Transparent", alias = "Clear")]
    None,
    #[serde(alias = "Refractive")]
    LiquidGlass,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum SurfaceKind {
    Dock,
    Menu,
    Widget,
    Settings,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ScriptShell {
    #[default]
    PowerShell,
    Cmd,
    Direct,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ScriptMode {
    #[default]
    Poll,
    Stream,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CustomWidgetConfig {
    pub id: String,
    pub title: String,
    pub command: String,
    pub shell: ScriptShell,
    pub mode: ScriptMode,
    pub interval_secs: u32,
    pub click_command: String,
    pub right_click_command: String,
    pub icon: String,
    pub max_width: f32,
}

impl Default for CustomWidgetConfig {
    fn default() -> Self {
        Self {
            id: "custom:script".into(),
            title: "Script".into(),
            command: String::new(),
            shell: ScriptShell::PowerShell,
            mode: ScriptMode::Poll,
            interval_secs: 30,
            click_command: String::new(),
            right_click_command: String::new(),
            icon: "Spark".into(),
            max_width: 140.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AccentColorSource {
    #[default]
    ThemeDefault,
    WindowsDwm,
    WallpaperDominant,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SurfaceStateProfile {
    pub enabled: bool,
    pub background: SurfaceBackground,
    pub opacity: f64,
    pub tint_rgba: Option<String>,
    pub auto_hide_override: Option<bool>,
}

impl Default for SurfaceStateProfile {
    fn default() -> Self {
        Self {
            enabled: false,
            background: SurfaceBackground::Glass,
            opacity: 0.72,
            tint_rgba: None,
            auto_hide_override: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct SurfaceStateMatrix {
    pub desktop: SurfaceStateProfile,
    pub normal_window: SurfaceStateProfile,
    pub maximized_window: SurfaceStateProfile,
    pub fullscreen_game: SurfaceStateProfile,
    pub start_menu_open: SurfaceStateProfile,
    pub battery_saver: SurfaceStateProfile,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum TopBarStartAction {
    #[default]
    SystemMenu,
    WindowsStart,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum TopBarClockPosition {
    #[default]
    Right,
    Center,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum TopBarZone {
    Left,
    Center,
    #[default]
    Right,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum TopBarWheelAction {
    #[default]
    Volume,
    VirtualDesktop,
    Brightness,
    Off,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TopBarConfig {
    pub enabled: bool,
    pub height_px: f32,
    pub layout: DockLayout,
    pub widgets: Vec<String>,
    pub widget_zones: BTreeMap<String, TopBarZone>,
    pub show_tray: bool,
    pub show_quick_settings: bool,
    pub surface: SurfaceStyle,
    pub hide_widgets_on_bottom_dock: bool,
    pub start_action: TopBarStartAction,
    pub show_app_menus: bool,
    pub show_app_icon: bool,
    pub show_search: bool,
    pub clock_position: TopBarClockPosition,
    pub adaptive_surface: bool,
    pub fullscreen_reveal: bool,
    pub notch_merge_island: bool,
    pub collapsible_tray: bool,
    pub show_status_indicators: bool,
    pub double_click_maximize: bool,
    pub wheel_action: TopBarWheelAction,
}

impl Default for TopBarConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            height_px: 32.0,
            layout: DockLayout::FullWidth,
            widgets: vec![
                "Clock".to_string(),
                "NetSpeed".to_string(),
                "SystemStats".to_string(),
                "AiLimits".to_string(),
            ],
            widget_zones: BTreeMap::new(),
            show_tray: true,
            show_quick_settings: true,
            surface: SurfaceStyle::default(),
            hide_widgets_on_bottom_dock: false,
            start_action: TopBarStartAction::SystemMenu,
            show_app_menus: true,
            show_app_icon: true,
            show_search: true,
            clock_position: TopBarClockPosition::Right,
            adaptive_surface: true,
            fullscreen_reveal: true,
            notch_merge_island: true,
            collapsible_tray: true,
            show_status_indicators: true,
            double_click_maximize: true,
            wheel_action: TopBarWheelAction::Volume,
        }
    }
}

impl TopBarConfig {
    pub fn effective_zone(&self, widget_id: &str) -> TopBarZone {
        if let Some(&z) = self.widget_zones.get(widget_id) {
            return z;
        }
        if widget_id == "Clock" {
            return match self.clock_position {
                TopBarClockPosition::Center => TopBarZone::Center,
                TopBarClockPosition::Right => TopBarZone::Right,
            };
        }
        TopBarZone::Right
    }

    pub fn widget_zone_if_enabled(&self, widget_id: &str) -> Option<TopBarZone> {
        self.widgets
            .iter()
            .any(|w| w == widget_id)
            .then(|| self.effective_zone(widget_id))
    }

    pub fn cycle_widget_zone(&mut self, widget_id: &str) -> Option<TopBarZone> {
        if !self.widgets.iter().any(|w| w == widget_id) {
            self.widgets.push(widget_id.to_string());
            self.widget_zones
                .insert(widget_id.to_string(), TopBarZone::Right);
            if widget_id == "Clock" {
                self.clock_position = TopBarClockPosition::Right;
            }
            return Some(TopBarZone::Right);
        }
        match self.effective_zone(widget_id) {
            TopBarZone::Right => {
                self.widget_zones
                    .insert(widget_id.to_string(), TopBarZone::Center);
                if widget_id == "Clock" {
                    self.clock_position = TopBarClockPosition::Center;
                }
                Some(TopBarZone::Center)
            }
            TopBarZone::Center => {
                self.widget_zones
                    .insert(widget_id.to_string(), TopBarZone::Left);
                Some(TopBarZone::Left)
            }
            TopBarZone::Left => {
                self.widgets.retain(|w| w != widget_id);
                self.widget_zones.remove(widget_id);
                None
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppSurfaceRule {
    pub process_name: String,
    pub title_pattern: Option<String>,
    pub background: SurfaceBackground,
    pub opacity: f64,
    pub tint_hex: Option<String>,
    pub force_hide: bool,
}

impl Default for AppSurfaceRule {
    fn default() -> Self {
        Self {
            process_name: String::new(),
            title_pattern: None,
            background: SurfaceBackground::Solid,
            opacity: 0.92,
            tint_hex: None,
            force_hide: false,
        }
    }
}

impl AppSurfaceRule {
    pub fn matches_window(&self, exe: &str, title: &str) -> bool {
        let p = self.process_name.trim().to_ascii_lowercase();
        let norm_exe = exe.trim().to_ascii_lowercase();
        if p.is_empty() || norm_exe.is_empty() {
            return false;
        }
        let exe_ok = p == norm_exe
            || p == "*"
            || p.trim_end_matches(".exe") == norm_exe.trim_end_matches(".exe");
        if !exe_ok {
            return false;
        }
        match self.title_pattern.as_deref() {
            Some(pat) if !pat.trim().is_empty() => wildcard_match_ci(pat.trim(), title),
            _ => true,
        }
    }
}

fn wildcard_match_ci(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_ascii_lowercase().chars().collect();
    let t: Vec<char> = text.to_ascii_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Parses compact rules like `code.exe=Solid:95, chrome.exe|*YouTube*=Glass:35:#101828AA, game.exe=None:0:hide`.
pub fn parse_app_surface_rules(text: &str) -> Vec<AppSurfaceRule> {
    text.split([',', ';'])
        .filter_map(|raw| {
            let item = raw.trim();
            let (proc_part, spec) = item.split_once('=')?;
            let (proc_raw, title_pat) = match proc_part.split_once('|') {
                Some((p, t)) => (
                    p.trim().to_ascii_lowercase(),
                    Some(t.trim().to_string()).filter(|s| !s.is_empty()),
                ),
                None => (proc_part.trim().to_ascii_lowercase(), None),
            };
            if proc_raw.is_empty() {
                return None;
            }
            let segs: Vec<&str> = spec.split(':').map(str::trim).collect();
            let bg_str = segs.first().copied().unwrap_or("Glass");
            let background = match bg_str.to_ascii_lowercase().as_str() {
                "solid" | "opaque" | "kati" => SurfaceBackground::Solid,
                "none" | "clear" | "transparent" | "seffaf" => SurfaceBackground::None,
                "liquid" | "liquidglass" | "refraction" | "refractive" => {
                    SurfaceBackground::LiquidGlass
                }
                _ => SurfaceBackground::Glass,
            };
            let mut opacity = match background {
                SurfaceBackground::None => 0.0,
                SurfaceBackground::Solid => 0.96,
                SurfaceBackground::Glass | SurfaceBackground::LiquidGlass => 0.45,
            };
            let mut tint_hex = None;
            let mut force_hide = false;

            for seg in segs.iter().skip(1) {
                if seg.eq_ignore_ascii_case("hide") || seg.eq_ignore_ascii_case("gizle") {
                    force_hide = true;
                } else if seg.starts_with('#') && (seg.len() == 7 || seg.len() == 9) {
                    tint_hex = Some((*seg).to_string());
                } else if let Ok(o) = seg.trim_end_matches('%').parse::<f64>() {
                    opacity = if o > 1.0 { o / 100.0 } else { o }.clamp(0.0, 1.0);
                }
            }

            Some(AppSurfaceRule {
                process_name: proc_raw,
                title_pattern: title_pat,
                background,
                opacity,
                tint_hex,
                force_hide,
            })
        })
        .collect()
}

pub fn format_app_surface_rules(rules: &[AppSurfaceRule]) -> String {
    rules
        .iter()
        .map(|r| {
            let lhs = match r.title_pattern {
                Some(ref pat) if !pat.is_empty() => format!("{}|{}", r.process_name, pat),
                _ => r.process_name.clone(),
            };
            let pct = (r.opacity * 100.0).round() as i32;
            let mut parts = vec![format!("{:?}", r.background)];
            if r.background != SurfaceBackground::None || r.tint_hex.is_some() || r.force_hide {
                parts.push(pct.to_string());
            }
            if let Some(ref hex) = r.tint_hex {
                parts.push(hex.clone());
            }
            if r.force_hide {
                parts.push("hide".into());
            }
            format!("{lhs}={}", parts.join(":"))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SurfaceStyle {
    pub background: SurfaceBackground,
    pub opacity: f64,
    pub border_thickness: f64,
    pub border_color: Option<String>,
}

impl Default for SurfaceStyle {
    fn default() -> Self {
        Self {
            background: SurfaceBackground::Glass,
            opacity: 0.9,
            border_thickness: 1.0,
            border_color: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SystemMetersFlags {
    pub cpu: bool,
    pub memory: bool,
    pub battery: bool,
    pub gpu: bool,
    pub gpu_temperature: bool,
}

impl Default for SystemMetersFlags {
    fn default() -> Self {
        Self {
            cpu: true,
            memory: true,
            battery: false,
            gpu: true,
            gpu_temperature: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AiUsageRing {
    #[default]
    Highest,
    Session,
    Weekly,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AntigravityGroupsFlags {
    pub gemini: bool,
    pub claude: bool,
    pub argon: bool,
}

impl Default for AntigravityGroupsFlags {
    fn default() -> Self {
        Self {
            gemini: true,
            claude: true,
            argon: true,
        }
    }
}

/// Six-anchor screen placement for OSD flyouts
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum FlyoutPosition {
    #[default]
    BottomLeft = 0,
    BottomCenter = 1,
    BottomRight = 2,
    TopLeft = 3,
    TopCenter = 4,
    TopRight = 5,
}

impl FlyoutPosition {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::BottomCenter,
            2 => Self::BottomRight,
            3 => Self::TopLeft,
            4 => Self::TopCenter,
            5 => Self::TopRight,
            _ => Self::BottomLeft,
        }
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopCenter | Self::TopRight)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum EasingStyle {
    Linear = 0,
    QuadraticOut = 1,
    #[default]
    CubicOut = 2,
    BackOut = 3,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AppFilterMode {
    #[default]
    Whitelist = 0,
    Blacklist = 1,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ScrollVolumeMode {
    #[default]
    Off = 0,
    Master = 1,
    Player = 2,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum LockKeysMonitorPref {
    #[default]
    Default = 0,
    FocusedWindow = 1,
    Cursor = 2,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum TrayLeftClickAction {
    #[default]
    OpenSettings = 0,
    ShowMediaFlyout = 1,
    PausePlayMedia = 2,
    OpenVolumeMixer = 3,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DockAppGroup {
    pub id: String,
    pub name: String,
    pub executable_paths: Vec<String>,
}

impl Default for DockAppGroup {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: "Group".to_string(),
            executable_paths: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DockProfile {
    pub name: String,
    pub hidden_apps: Vec<String>,
    pub widgets: Vec<String>,
    pub installed_widgets: Vec<String>,
    pub widget_order: Vec<String>,
    pub dock_item_order: Option<Vec<String>>,
    pub dock_width_mode: Option<DockWidthMode>,
    pub dock_width_pixels: Option<i32>,
    pub dock_width_percent: Option<i32>,
    pub theme: Option<AppTheme>,
    pub theme_pack: Option<String>,
    pub theme_application_icons: Option<bool>,
    pub launcher_hotkey: Option<HotkeyChoice>,
    pub dock_hotkey: Option<HotkeyChoice>,
    pub auto_hide: Option<AutoHideMode>,
    pub custom_launcher_hotkey: Option<String>,
    pub custom_dock_hotkey: Option<String>,
}

impl Default for DockProfile {
    fn default() -> Self {
        Self {
            name: "Default".to_string(),
            hidden_apps: Vec::new(),
            widgets: Vec::new(),
            installed_widgets: Vec::new(),
            widget_order: Vec::new(),
            dock_item_order: None,
            dock_width_mode: None,
            dock_width_pixels: None,
            dock_width_percent: None,
            theme: None,
            theme_pack: None,
            theme_application_icons: None,
            launcher_hotkey: None,
            dock_hotkey: None,
            auto_hide: None,
            custom_launcher_hotkey: None,
            custom_dock_hotkey: None,
        }
    }
}

/// Default Liquid Glass frost: a hint of diffusion, clear enough for the lens to show.
pub const LIQUID_GLASS_DEFAULT_FROST: f32 = 0.06;
/// Current Liquid Glass defaults generation (see `AppSettings::liquid_glass_tuning`).
pub const LIQUID_GLASS_TUNING: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    // --- Core & Appearance ---
    pub position: DockPosition,
    pub pin_order: Vec<String>,
    pub theme: AppTheme,
    pub language: String,
    pub animations_enabled: bool,
    pub previews_enabled: bool,
    pub notification_badges_enabled: bool,
    pub auto_hide: AutoHideMode,

    pub dock_surface: SurfaceStyle,
    pub menu_surface: SurfaceStyle,
    pub widget_surface: SurfaceStyle,
    pub settings_surface: SurfaceStyle,

    pub widgets: Vec<String>,
    pub installed_widgets: Vec<String>,
    pub widget_order: Vec<String>,
    pub dock_item_order: Option<Vec<String>>,
    /// Per-widget tile size: "small" (icon only); absent = medium.
    pub widget_sizes: std::collections::HashMap<String, String>,

    pub layout: DockLayout,
    pub content_alignment: DockContentAlignment,
    pub size: DockSize,
    pub magnification_enabled: bool,
    pub dock_scale: f64,
    pub dock_corner_radius: Option<i32>,
    pub dock_icon_padding: i32,

    pub dock_width_mode: DockWidthMode,
    pub dock_width_pixels: i32,
    pub dock_width_percent: i32,
    pub dock_height_mode: DockHeightMode,
    pub dock_height_pixels: i32,
    pub dock_height_percent: i32,
    pub dock_top_gap_unit: DockGapUnit,
    pub dock_top_gap_pixels: i32,
    pub dock_top_gap_percent: i32,
    pub dock_bottom_gap_unit: DockGapUnit,
    pub dock_bottom_gap_pixels: i32,
    pub dock_bottom_gap_percent: i32,

    pub focus_minutes: i32,
    pub focus_break_minutes: i32,
    pub focus_sessions: i32,
    pub focus_mode_enabled: bool,

    pub show_recycle_bin: bool,
    pub show_search_button: bool,
    pub show_task_view_button: bool,
    pub show_tray_button: bool,
    pub show_quick_settings_button: bool,
    pub show_desktop_button: bool,
    pub start_action: StartButtonAction,
    pub start_placement: StartButtonPlacement,
    pub start_widget_index: i32,

    pub launcher_hotkey: HotkeyChoice,
    pub dock_hotkey: HotkeyChoice,
    pub custom_launcher_hotkey: Option<String>,
    pub custom_dock_hotkey: Option<String>,
    pub reveal_dock_on_win_key: bool,

    pub wheel_volume_enabled: bool,
    pub check_updates: bool,
    pub weather_city: String,
    pub weather_unit: TemperatureUnit,

    pub current_desktop_only: bool,
    pub show_on_all_monitors: bool,
    pub target_display: Option<String>,
    pub secondary_apps: SecondaryAppScope,
    pub secondary_widgets: bool,
    pub mirror_main_dock: bool,
    pub edge: DockEdge,

    pub stack_folders: Option<Vec<String>>,
    pub app_groups: Vec<DockAppGroup>,
    pub profiles: Vec<DockProfile>,
    pub active_profile: Option<String>,
    pub pinned_tray_icons: Vec<String>,
    /// Rounded highlight behind hovered / focused dock icons.
    pub icon_highlight: bool,
    /// Interface font override; empty = the theme's font.
    pub ui_font: String,

    pub clock_24_hour: bool,
    pub clock_show_seconds: bool,
    pub date_style: ClockDateStyle,
    pub date_format: ClockDateFormat,
    pub clock_date_layout: ClockDateLayout,
    pub stats_meters: SystemMetersFlags,

    pub theme_pack: Option<String>,
    pub theme_application_icons: bool,
    pub global_widget_density: WidgetDensityMode,
    pub widget_density_overrides: BTreeMap<String, WidgetDensityMode>,

    pub ai_usage_ring: AiUsageRing,
    pub antigravity_groups: AntigravityGroupsFlags,

    pub wireless_battery_poll_seconds: i32,
    pub wireless_battery_low_threshold: i32,
    pub ignored_wireless_devices: Vec<String>,
    pub wireless_device_aliases: BTreeMap<String, String>,
    pub wireless_battery_listen_only: bool,

    // --- Dynamic Island ---
    pub dynamic_island_enabled: bool,
    pub dynamic_island_placements: BTreeMap<String, String>,
    pub dynamic_island_widget_orders: BTreeMap<String, Vec<String>>,
    pub dynamic_island_visibility: DynamicIslandVisibilityMode,
    pub dynamic_island_hide_in_fullscreen: bool,
    pub dynamic_island_background_color: Option<String>,
    pub dynamic_island_opacity: f64,
    pub dynamic_island_auto_hide: bool,

    // --- Media OSD ---
    pub media_flyout_enabled: bool,
    pub compact_layout: bool,
    pub flyout_selected_monitor: usize,
    pub flyout_position: FlyoutPosition,
    pub flyout_animation_speed: i32,
    pub flyout_animation_easing: EasingStyle,
    pub player_info_enabled: bool,
    pub repeat_enabled: bool,
    pub shuffle_enabled: bool,
    pub seekbar_enabled: bool,
    pub center_title_artist: bool,
    pub media_flyout_always_display: bool,
    pub media_flyout_duration_ms: u32,
    pub media_flyout_volume_keys_excluded: bool,
    pub media_flyout_acrylic_enabled: bool,
    pub use_album_art_as_accent_color: bool,
    pub pause_other_sessions_enabled: bool,
    pub pinned_session_id: String,
    pub disable_if_fullscreen: bool,
    pub acrylic_blur_opacity: u8,

    // --- Next Up OSD ---
    pub next_up_enabled: bool,
    pub next_up_duration_ms: u32,
    pub next_up_acrylic_enabled: bool,

    // --- Lock Keys OSD ---
    pub lock_keys_enabled: bool,
    pub lock_keys_caps_enabled: bool,
    pub lock_keys_num_enabled: bool,
    pub lock_keys_scroll_enabled: bool,
    pub lock_keys_insert_enabled: bool,
    pub lock_keys_duration_ms: u32,
    pub lock_keys_bold_ui: bool,
    pub lock_keys_animated: bool,
    pub lock_keys_monitor_pref: LockKeysMonitorPref,
    pub lock_keys_acrylic_enabled: bool,

    // --- Volume & Per-App Mixer OSD ---
    pub volume_control_enabled: bool,
    pub volume_flyout_shortcut_enabled: bool,
    pub volume_control_above_media_flyout: bool,
    pub volume_control_duration_ms: u32,
    pub volume_mixer_enabled: bool,
    pub volume_mixer_highlight_active_apps: bool,
    pub volume_mixer_acrylic_enabled: bool,

    // --- Taskbar Media Widget & Audio Visualizer ---
    pub taskbar_widget_enabled: bool,
    pub taskbar_widget_auto_hide: bool,
    pub taskbar_widget_hide_completely: bool,
    /// Hide the dock media widget while nothing is playing (after a short grace
    /// period) and slide it back in when playback starts.
    pub taskbar_widget_hide_when_paused: bool,
    pub taskbar_widget_fixed_width: bool,
    pub taskbar_widget_show_pause_overlay: bool,
    pub taskbar_widget_show_media_player_icon: bool,
    pub taskbar_widget_controls_enabled: bool,
    pub taskbar_widget_controls_right: bool,
    pub taskbar_widget_animated: bool,
    pub taskbar_widget_scrolling_enabled: bool,
    pub taskbar_widget_scrolling_loop_forever: bool,
    pub taskbar_widget_scrolling_speed: i32,
    pub taskbar_widget_scroll_volume_mode: ScrollVolumeMode,
    pub taskbar_widget_background_blur: bool,

    pub taskbar_visualizer_enabled: bool,
    pub taskbar_visualizer_position_right: bool,
    pub taskbar_visualizer_clickable: bool,
    pub taskbar_visualizer_bar_count: usize,
    pub taskbar_visualizer_centered_bars: bool,
    pub taskbar_visualizer_baseline: bool,
    pub taskbar_visualizer_baseline_auto_hide: bool,
    pub taskbar_visualizer_audio_sensitivity: i32,
    pub taskbar_visualizer_audio_peak_level: i32,

    // --- App Filtering & System Tray / Startup ---
    pub app_filtering_enabled: bool,
    pub app_filtering_mode: AppFilterMode,
    pub allowed_apps: Vec<String>,
    pub blocked_apps: Vec<String>,
    pub tray_icon_left_click: TrayLeftClickAction,
    pub tray_icon_symbol: bool,
    pub tray_icon_hide: bool,
    pub start_with_windows: bool,
    pub replace_native_taskbar: bool,

    // --- Status-Bar Widgets & Cross-Widget Automations ---
    pub open_indicator_style: OpenIndicatorStyle,
    pub magnification_speed: MagnificationSpeed,
    pub clock_style: ClockStyle,
    pub group_app_windows: bool,
    pub keep_in_recordings: bool,
    pub win_number_shortcuts: bool,
    pub todo_hotkey_enabled: bool,
    pub world_clock_cities: Vec<(String, i32)>,
    pub crypto_pairs: Vec<String>,
    pub currency_from: String,
    pub currency_to: String,
    pub currency_amount: f64,
    pub ical_urls: Vec<String>,
    pub github_username: String,
    pub sunrise_lat: f64,
    pub sunrise_lon: f64,
    pub automations: AutomationSettings,

    // --- Adaptive Visuals & Power-User Shell Controls ---
    pub dynamic_surface_enabled: bool,
    pub dynamic_desktop_opacity: f64,
    pub dynamic_maximized_opacity: f64,
    pub hover_spotlight_enabled: bool,
    pub empty_space_double_click: EmptySpaceDoubleClickAction,
    pub hot_corners_mode: HotCornersMode,
    pub hot_corner_top_left: HotCornerAction,
    pub hot_corner_top_right: HotCornerAction,
    pub hot_corner_bottom_left: HotCornerAction,
    pub hot_corner_bottom_right: HotCornerAction,
    pub wheel_switch_app_windows: bool,
    pub middle_click_new_instance: bool,
    pub self_healing_auto_restart: bool,
    pub scheduled_task_autostart: bool,

    // --- Custom Script Widget & Per-App Surface Rules ---
    pub custom_script_label: String,
    pub custom_script_command: String,
    pub custom_script_interval_secs: u32,
    pub clear_window_hint_opacity: f64,
    pub app_surface_rules: Vec<AppSurfaceRule>,

    // --- Auto-Updater Preferences ---
    pub auto_check_updates: bool,
    pub last_update_check_epoch: u64,
    pub skipped_update_version: String,

    // --- P1–P3 Extensions ---
    pub custom_widgets: Vec<CustomWidgetConfig>,
    pub prefer_playing_media_session: bool,
    pub surface_state_matrix: SurfaceStateMatrix,
    pub liquid_glass_refraction: f32,
    pub liquid_glass_dispersion: f32,
    /// Frosted blur mixed into the glass body (0 = crystal clear, 1 = fully frosted).
    pub liquid_glass_frost: f32,
    /// Which Liquid Glass defaults this file has been migrated to. Missing in older
    /// files (= 0), so their untouched defaults can move to the current tuning once.
    #[serde(default)]
    pub liquid_glass_tuning: u32,
    pub top_bar: TopBarConfig,
    pub accent_source: AccentColorSource,
    pub genie_minimize_enabled: bool,
    pub powertoys_always_awake: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            position: DockPosition::Center,
            pin_order: Vec::new(),
            theme: AppTheme::System,
            language: "system".to_string(),
            animations_enabled: true,
            previews_enabled: true,
            notification_badges_enabled: true,
            auto_hide: AutoHideMode::Disabled,

            dock_surface: SurfaceStyle::default(),
            menu_surface: SurfaceStyle::default(),
            widget_surface: SurfaceStyle::default(),
            settings_surface: SurfaceStyle::default(),

            widget_sizes: Default::default(),
            widgets: vec![
                "Media".to_string(),
                "Audio".to_string(),
                "Battery".to_string(),
                "Clock".to_string(),
            ],
            installed_widgets: vec![
                "Clock".to_string(),
                "Weather".to_string(),
                "DayProgress".to_string(),
                "Stopwatch".to_string(),
                "Countdown".to_string(),
                "SystemStats".to_string(),
                "NetSpeed".to_string(),
                "Battery".to_string(),
                "BluetoothBattery".to_string(),
                "Storage".to_string(),
                "Media".to_string(),
                "Audio".to_string(),
                "QuickSettings".to_string(),
                "KeyboardLayout".to_string(),
                "Focus".to_string(),
            ],
            widget_order: Vec::new(),
            dock_item_order: None,

            layout: DockLayout::Floating,
            content_alignment: DockContentAlignment::Center,
            size: DockSize::Compact,
            magnification_enabled: true,
            dock_scale: 1.0,
            dock_corner_radius: None,
            dock_icon_padding: 0,

            dock_width_mode: DockWidthMode::Auto,
            dock_width_pixels: 900,
            dock_width_percent: 60,
            dock_height_mode: DockHeightMode::Auto,
            dock_height_pixels: 48,
            dock_height_percent: 7,
            dock_top_gap_unit: DockGapUnit::Pixels,
            dock_top_gap_pixels: 0,
            dock_top_gap_percent: 0,
            dock_bottom_gap_unit: DockGapUnit::Pixels,
            dock_bottom_gap_pixels: 6,
            dock_bottom_gap_percent: 0,

            focus_minutes: 25,
            focus_break_minutes: 5,
            focus_sessions: 4,
            focus_mode_enabled: false,

            show_recycle_bin: true,
            show_search_button: true,
            show_task_view_button: true,
            show_tray_button: true,
            show_quick_settings_button: true,
            show_desktop_button: true,
            start_action: StartButtonAction::WindowsStart,
            start_placement: StartButtonPlacement::Start,
            start_widget_index: 0,

            launcher_hotkey: HotkeyChoice::AltSpace,
            dock_hotkey: HotkeyChoice::CtrlAltD,
            custom_launcher_hotkey: None,
            custom_dock_hotkey: None,
            reveal_dock_on_win_key: true,

            wheel_volume_enabled: false,
            check_updates: true,
            weather_city: String::new(),
            weather_unit: TemperatureUnit::Celsius,

            current_desktop_only: false,
            show_on_all_monitors: true,
            target_display: None,
            secondary_apps: SecondaryAppScope::CurrentMonitorOnly,
            secondary_widgets: true,
            mirror_main_dock: false,
            edge: DockEdge::Bottom,

            stack_folders: None,
            app_groups: Vec::new(),
            profiles: Vec::new(),
            active_profile: None,
            pinned_tray_icons: Vec::new(),
            icon_highlight: true,
            ui_font: String::new(),

            clock_24_hour: true,
            clock_show_seconds: false,
            date_style: ClockDateStyle::DayAndShortDate,
            date_format: ClockDateFormat::System,
            clock_date_layout: ClockDateLayout::Beside,
            stats_meters: SystemMetersFlags::default(),

            theme_pack: None,
            theme_application_icons: true,
            global_widget_density: WidgetDensityMode::Auto,
            widget_density_overrides: BTreeMap::new(),

            ai_usage_ring: AiUsageRing::Highest,
            antigravity_groups: AntigravityGroupsFlags::default(),

            wireless_battery_poll_seconds: 30,
            wireless_battery_low_threshold: 0,
            ignored_wireless_devices: Vec::new(),
            wireless_device_aliases: BTreeMap::new(),
            wireless_battery_listen_only: false,

            dynamic_island_enabled: false,
            dynamic_island_placements: BTreeMap::new(),
            dynamic_island_widget_orders: BTreeMap::new(),
            dynamic_island_visibility: DynamicIslandVisibilityMode::Always,
            dynamic_island_hide_in_fullscreen: true,
            dynamic_island_background_color: None,
            dynamic_island_opacity: 1.0,
            dynamic_island_auto_hide: false,

            media_flyout_enabled: true,
            compact_layout: false,
            flyout_selected_monitor: 0,
            flyout_position: FlyoutPosition::BottomLeft,
            flyout_animation_speed: 2,
            flyout_animation_easing: EasingStyle::CubicOut,
            player_info_enabled: true,
            repeat_enabled: true,
            shuffle_enabled: true,
            seekbar_enabled: true,
            center_title_artist: false,
            media_flyout_always_display: false,
            media_flyout_duration_ms: 3000,
            media_flyout_volume_keys_excluded: false,
            media_flyout_acrylic_enabled: true,
            use_album_art_as_accent_color: true,
            pause_other_sessions_enabled: false,
            pinned_session_id: String::new(),
            disable_if_fullscreen: true,
            acrylic_blur_opacity: 210,

            next_up_enabled: true,
            next_up_duration_ms: 2500,
            next_up_acrylic_enabled: true,

            lock_keys_enabled: true,
            lock_keys_caps_enabled: true,
            lock_keys_num_enabled: true,
            lock_keys_scroll_enabled: true,
            lock_keys_insert_enabled: false,
            lock_keys_duration_ms: 2000,
            lock_keys_bold_ui: false,
            lock_keys_animated: true,
            lock_keys_monitor_pref: LockKeysMonitorPref::Default,
            lock_keys_acrylic_enabled: true,

            volume_control_enabled: true,
            volume_flyout_shortcut_enabled: true,
            volume_control_above_media_flyout: false,
            volume_control_duration_ms: 3000,
            volume_mixer_enabled: true,
            volume_mixer_highlight_active_apps: true,
            volume_mixer_acrylic_enabled: true,

            taskbar_widget_enabled: true,
            taskbar_widget_auto_hide: false,
            taskbar_widget_hide_completely: false,
            taskbar_widget_hide_when_paused: true,
            taskbar_widget_fixed_width: false,
            taskbar_widget_show_pause_overlay: true,
            taskbar_widget_show_media_player_icon: true,
            taskbar_widget_controls_enabled: true,
            taskbar_widget_controls_right: true,
            taskbar_widget_animated: true,
            taskbar_widget_scrolling_enabled: true,
            taskbar_widget_scrolling_loop_forever: false,
            taskbar_widget_scrolling_speed: 20,
            taskbar_widget_scroll_volume_mode: ScrollVolumeMode::Off,
            taskbar_widget_background_blur: true,

            taskbar_visualizer_enabled: true,
            taskbar_visualizer_position_right: true,
            taskbar_visualizer_clickable: true,
            taskbar_visualizer_bar_count: 10,
            taskbar_visualizer_centered_bars: true,
            taskbar_visualizer_baseline: true,
            taskbar_visualizer_baseline_auto_hide: false,
            taskbar_visualizer_audio_sensitivity: 2,
            taskbar_visualizer_audio_peak_level: 2,

            app_filtering_enabled: false,
            app_filtering_mode: AppFilterMode::Blacklist,
            allowed_apps: Vec::new(),
            blocked_apps: Vec::new(),
            tray_icon_left_click: TrayLeftClickAction::OpenSettings,
            tray_icon_symbol: false,
            tray_icon_hide: false,
            start_with_windows: false,
            replace_native_taskbar: true,

            open_indicator_style: OpenIndicatorStyle::Line,
            magnification_speed: MagnificationSpeed::Normal,
            clock_style: ClockStyle::Standard,
            group_app_windows: true,
            keep_in_recordings: true,
            win_number_shortcuts: false,
            todo_hotkey_enabled: true,
            world_clock_cities: vec![
                ("Istanbul".into(), 3),
                ("London".into(), 0),
                ("New York".into(), -5),
                ("Tokyo".into(), 9),
            ],
            crypto_pairs: vec!["BTCUSDT".into(), "ETHUSDT".into(), "SOLUSDT".into()],
            currency_from: "USD".into(),
            currency_to: "TRY".into(),
            currency_amount: 1.0,
            ical_urls: Vec::new(),
            github_username: String::new(),
            sunrise_lat: 41.0082,
            sunrise_lon: 28.9784,
            automations: AutomationSettings::default(),

            dynamic_surface_enabled: true,
            dynamic_desktop_opacity: 0.42,
            dynamic_maximized_opacity: 0.94,
            hover_spotlight_enabled: true,
            empty_space_double_click: EmptySpaceDoubleClickAction::ShowDesktop,
            hot_corners_mode: HotCornersMode::FullTaskbarOnly,
            hot_corner_top_left: HotCornerAction::TaskView,
            hot_corner_top_right: HotCornerAction::None,
            hot_corner_bottom_left: HotCornerAction::StartMenu,
            hot_corner_bottom_right: HotCornerAction::ShowDesktop,
            wheel_switch_app_windows: true,
            middle_click_new_instance: true,
            self_healing_auto_restart: true,
            scheduled_task_autostart: false,

            custom_script_label: "Script".into(),
            custom_script_command: String::new(),
            custom_script_interval_secs: 30,
            clear_window_hint_opacity: 0.16,
            app_surface_rules: Vec::new(),

            auto_check_updates: true,
            last_update_check_epoch: 0,
            skipped_update_version: String::new(),

            custom_widgets: Vec::new(),
            prefer_playing_media_session: true,
            surface_state_matrix: SurfaceStateMatrix::default(),
            liquid_glass_refraction: 0.6,
            liquid_glass_dispersion: 0.0,
            liquid_glass_frost: LIQUID_GLASS_DEFAULT_FROST,
            liquid_glass_tuning: LIQUID_GLASS_TUNING,
            top_bar: TopBarConfig::default(),
            accent_source: AccentColorSource::ThemeDefault,
            genie_minimize_enabled: true,
            powertoys_always_awake: false,
        }
    }
}

impl AppSettings {
    pub const DYNAMIC_ISLAND_ALL_DISPLAYS: &'static str = "*";

    pub fn effective_animations_enabled(&self) -> bool {
        self.animations_enabled && !self.focus_mode_enabled
    }

    pub fn effective_notification_badges_enabled(&self) -> bool {
        self.notification_badges_enabled && !self.focus_mode_enabled
    }

    pub fn surface_style(&self, kind: SurfaceKind) -> &SurfaceStyle {
        match kind {
            SurfaceKind::Dock => &self.dock_surface,
            SurfaceKind::Menu => &self.menu_surface,
            SurfaceKind::Widget => &self.widget_surface,
            SurfaceKind::Settings => &self.settings_surface,
        }
    }

    pub fn surface_style_mut(&mut self, kind: SurfaceKind) -> &mut SurfaceStyle {
        match kind {
            SurfaceKind::Dock => &mut self.dock_surface,
            SurfaceKind::Menu => &mut self.menu_surface,
            SurfaceKind::Widget => &mut self.widget_surface,
            SurfaceKind::Settings => &mut self.settings_surface,
        }
    }

    pub fn validate(&mut self) {
        self.dock_scale = self.dock_scale.clamp(0.75, 1.50);
        self.dock_icon_padding = self.dock_icon_padding.clamp(0, 32);
        if let Some(r) = self.dock_corner_radius {
            self.dock_corner_radius = Some(r.clamp(0, 32));
        }
        self.dock_width_pixels = self.dock_width_pixels.clamp(240, 4000);
        self.dock_width_percent = self.dock_width_percent.clamp(20, 100);
        self.dock_height_pixels = self.dock_height_pixels.clamp(32, 140);
        self.dock_height_percent = self.dock_height_percent.clamp(3, 25);
        self.dock_top_gap_pixels = self.dock_top_gap_pixels.clamp(0, 128);
        self.dock_bottom_gap_pixels = self.dock_bottom_gap_pixels.clamp(0, 128);
        self.focus_minutes = self.focus_minutes.clamp(1, 180);
        self.focus_break_minutes = self.focus_break_minutes.clamp(1, 60);
        self.focus_sessions = self.focus_sessions.clamp(1, 12);
        self.wireless_battery_poll_seconds = self.wireless_battery_poll_seconds.clamp(5, 3600);
        self.wireless_battery_low_threshold = self.wireless_battery_low_threshold.clamp(0, 50);
        self.dynamic_island_opacity = self.dynamic_island_opacity.clamp(0.1, 1.0);
        self.media_flyout_duration_ms = self.media_flyout_duration_ms.clamp(500, 10_000);
        self.next_up_duration_ms = self.next_up_duration_ms.clamp(500, 10_000);
        self.lock_keys_duration_ms = self.lock_keys_duration_ms.clamp(500, 10_000);
        self.volume_control_duration_ms = self.volume_control_duration_ms.clamp(500, 10_000);
        self.flyout_animation_speed = self.flyout_animation_speed.clamp(1, 5);
        self.taskbar_widget_scrolling_speed = self.taskbar_widget_scrolling_speed.clamp(1, 100);
        self.taskbar_visualizer_bar_count = self.taskbar_visualizer_bar_count.clamp(4, 32);
        self.taskbar_visualizer_audio_sensitivity =
            self.taskbar_visualizer_audio_sensitivity.clamp(1, 3);
        self.taskbar_visualizer_audio_peak_level =
            self.taskbar_visualizer_audio_peak_level.clamp(1, 3);
        self.dynamic_desktop_opacity = self.dynamic_desktop_opacity.clamp(0.15, 1.0);
        self.dynamic_maximized_opacity = self.dynamic_maximized_opacity.clamp(0.15, 1.0);
        self.custom_script_interval_secs = self.custom_script_interval_secs.clamp(5, 3600);
        self.clear_window_hint_opacity = self.clear_window_hint_opacity.clamp(0.0, 0.80);
        // v0.1 shipped these without any UI (and a pre-release build used 0.6 / 0.5 /
        // 0.25), so those exact values can only mean "untouched": move them to the
        // macOS-fitted shader's defaults (A = r, no dispersion, a touch of frost).
        let same = |a: f32, b: f32| (a - b).abs() < 1e-6;
        let untouched_v01 = same(self.liquid_glass_refraction, 0.35)
            && same(self.liquid_glass_dispersion, 0.25);
        let untouched_pre = same(self.liquid_glass_refraction, 0.6)
            && same(self.liquid_glass_dispersion, 0.5)
            && same(self.liquid_glass_frost, 0.25);
        // Tuning 1 (files without the marker) defaulted to frost 0.15, which hid the
        // refraction; untouched files move to the clearer glass once, chosen values stay.
        let untouched_t1 = self.liquid_glass_tuning < 2
            && same(self.liquid_glass_refraction, 0.6)
            && same(self.liquid_glass_dispersion, 0.0)
            && same(self.liquid_glass_frost, 0.15);
        if untouched_v01 || untouched_pre || untouched_t1 {
            self.liquid_glass_refraction = 0.6;
            self.liquid_glass_dispersion = 0.0;
            self.liquid_glass_frost = LIQUID_GLASS_DEFAULT_FROST;
        }
        self.liquid_glass_tuning = self.liquid_glass_tuning.max(LIQUID_GLASS_TUNING);
        self.liquid_glass_refraction = self.liquid_glass_refraction.clamp(0.0, 1.0);
        self.liquid_glass_dispersion = self.liquid_glass_dispersion.clamp(0.0, 1.0);
        self.liquid_glass_frost = self.liquid_glass_frost.clamp(0.0, 1.0);
        self.top_bar.height_px = self.top_bar.height_px.clamp(26.0, 44.0);
        self.top_bar.surface.opacity = self.top_bar.surface.opacity.clamp(0.0, 1.0);
        for cw in &mut self.custom_widgets {
            cw.interval_secs = cw.interval_secs.clamp(2, 3600);
            cw.max_width = cw.max_width.clamp(56.0, 320.0);
        }
        for rule in &mut self.app_surface_rules {
            rule.opacity = rule.opacity.clamp(0.0, 1.0);
        }
        for surface in [
            &mut self.dock_surface,
            &mut self.menu_surface,
            &mut self.widget_surface,
            &mut self.settings_surface,
        ] {
            surface.opacity = surface.opacity.clamp(0.0, 1.0);
            surface.border_thickness = surface.border_thickness.clamp(0.0, 4.0);
        }
    }
}
