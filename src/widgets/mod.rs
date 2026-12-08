pub mod clock;
pub mod custom_script;
pub mod focus;
pub mod stacks;

pub use custom_script::{
    ai_widget_prompt, parse_custom_script_output, run_custom_script_command,
    run_custom_widget_command, CustomScriptOutput, ScriptStreamManager,
};

use crate::config::{AppSettings, WidgetDensityMode};
/// Glyph shown inside a wireless device's battery ring (macOS Batteries style).
pub fn wireless_glyph(
    kind: crate::hardware::wireless_battery::WirelessDeviceKind,
) -> crate::render::primitives::GlyphKind {
    use crate::hardware::wireless_battery::WirelessDeviceKind as K;
    use crate::render::primitives::GlyphKind as G;
    match kind {
        K::Headset => G::Headphones,
        K::Earbuds => G::Earbuds,
        K::Speaker => G::SpeakerDevice,
        K::Mouse => G::Mouse,
        K::Keyboard => G::Keyboard,
        K::Controller => G::Gamepad,
        K::Watch => G::Watch,
        K::Phone => G::Phone,
        K::Other => G::Bluetooth,
    }
}

/// Battery ring colour: green like macOS, amber when getting low, red when low.
pub fn wireless_ring_color(
    tokens: &crate::theme::ThemeTokens,
    percent: u8,
    is_low: bool,
) -> crate::theme::ColorRgba {
    if is_low || percent <= 10 {
        tokens.danger
    } else if percent <= 20 {
        tokens.warning
    } else {
        tokens.success
    }
}

use crate::hardware::{
    AiProviderId, AiQuotaInfo, HardwareSnapshot, MarketSnapshot, RemovableDrive, TopProcessStats,
    WeatherService, WeatherSnapshot, WirelessDeviceBattery,
};
use crate::media::{AudioSessionInfo, MediaPlaybackState, MediaSnapshot, VisualizerSnapshot};
use crate::productivity::{
    calendar::{format_time_until, next_upcoming_event, CalendarEvent},
    sunrise::{format_duration_hm, format_hours_hhmm, today_solar_snapshot},
    NoteItem, ScreenTimeTracker, TodoItem,
};
use chrono::{Datelike, Local, NaiveDate, Timelike, Utc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetCategory {
    TimeAndWeather,
    SystemAndHardware,
    AiQuotas,
    MediaAndControls,
    Productivity,
    DeveloperAndFinance,
}

impl WidgetCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::TimeAndWeather => "Time & Weather",
            Self::SystemAndHardware => "System & Hardware",
            Self::AiQuotas => "AI Quotas",
            Self::MediaAndControls => "Media & Controls",
            Self::Productivity => "Productivity",
            Self::DeveloperAndFinance => "Developer & Finance",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WidgetDescriptor {
    pub id: &'static str,
    pub label_key: &'static str,
    pub category: WidgetCategory,
    pub dock_order: i32,
    pub has_settings: bool,
}

pub const WIDGET_CATALOG: &[WidgetDescriptor] = &[
    // Time & Weather
    WidgetDescriptor {
        id: "Clock",
        label_key: "WidgetClock",
        category: WidgetCategory::TimeAndWeather,
        dock_order: 18,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "WorldClocks",
        label_key: "World Clocks",
        category: WidgetCategory::TimeAndWeather,
        dock_order: 22,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "SunriseSunset",
        label_key: "Sunrise & Sunset",
        category: WidgetCategory::TimeAndWeather,
        dock_order: 23,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "Weather",
        label_key: "WidgetWeather",
        category: WidgetCategory::TimeAndWeather,
        dock_order: 3,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "DayProgress",
        label_key: "WidgetDayProgress",
        category: WidgetCategory::TimeAndWeather,
        dock_order: 8,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "Stopwatch",
        label_key: "WidgetStopwatch",
        category: WidgetCategory::TimeAndWeather,
        dock_order: 20,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "Countdown",
        label_key: "WidgetCountdown",
        category: WidgetCategory::TimeAndWeather,
        dock_order: 21,
        has_settings: false,
    },
    // System & Hardware
    WidgetDescriptor {
        id: "SystemStats",
        label_key: "WidgetSystemStats",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 1,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "TopCpu",
        label_key: "Top CPU App",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 24,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "TopRam",
        label_key: "Top RAM App",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 25,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "Brightness",
        label_key: "Brightness",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 26,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "NetSpeed",
        label_key: "WidgetNetSpeed",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 4,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "Battery",
        label_key: "WidgetBattery",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 6,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "BluetoothBattery",
        label_key: "WidgetBluetoothBattery",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 5,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "Storage",
        label_key: "WidgetStorage",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 7,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "UsbEject",
        label_key: "USB Eject",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 27,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "OnScreenKeyboard",
        label_key: "On-Screen Keyboard",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 28,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "Notifications",
        label_key: "Notifications",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 29,
        has_settings: false,
    },
    // AI Quotas (12 providers + unified AiLimits)
    WidgetDescriptor {
        id: "AiLimits",
        label_key: "AI Limits (Combined)",
        category: WidgetCategory::AiQuotas,
        dock_order: 30,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "AiUsageClaude",
        label_key: "WidgetAiUsageClaude",
        category: WidgetCategory::AiQuotas,
        dock_order: 9,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "AiUsageChatGpt",
        label_key: "ChatGPT / Codex Quota",
        category: WidgetCategory::AiQuotas,
        dock_order: 31,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "AiUsageGemini",
        label_key: "Gemini CLI Quota",
        category: WidgetCategory::AiQuotas,
        dock_order: 32,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "AiUsageGrok",
        label_key: "Grok Quota",
        category: WidgetCategory::AiQuotas,
        dock_order: 33,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "AiUsageGlm",
        label_key: "GLM Coding Plan",
        category: WidgetCategory::AiQuotas,
        dock_order: 34,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "AiUsageCodex",
        label_key: "WidgetAiUsageCodex",
        category: WidgetCategory::AiQuotas,
        dock_order: 10,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "AiUsageAntigravity",
        label_key: "WidgetAiUsageAntigravity",
        category: WidgetCategory::AiQuotas,
        dock_order: 11,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "AiUsageOpenCode",
        label_key: "WidgetAiUsageOpenCode",
        category: WidgetCategory::AiQuotas,
        dock_order: 12,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "AiUsageCopilot",
        label_key: "WidgetAiUsageCopilot",
        category: WidgetCategory::AiQuotas,
        dock_order: 13,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "AiUsageDeepSeek",
        label_key: "WidgetAiUsageDeepSeek",
        category: WidgetCategory::AiQuotas,
        dock_order: 14,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "AiUsageOpenRouter",
        label_key: "WidgetAiUsageOpenRouter",
        category: WidgetCategory::AiQuotas,
        dock_order: 15,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "AiUsageCursor",
        label_key: "WidgetAiUsageCursor",
        category: WidgetCategory::AiQuotas,
        dock_order: 16,
        has_settings: true,
    },
    // Media & Controls
    WidgetDescriptor {
        id: "Media",
        label_key: "WidgetMedia",
        category: WidgetCategory::MediaAndControls,
        dock_order: 0,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "Audio",
        label_key: "WidgetAudio",
        category: WidgetCategory::MediaAndControls,
        dock_order: 17,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "Microphone",
        label_key: "Microphone Mute",
        category: WidgetCategory::MediaAndControls,
        dock_order: 35,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "QuickSettings",
        label_key: "WidgetQuickSettings",
        category: WidgetCategory::MediaAndControls,
        dock_order: 18,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "NightLight",
        label_key: "Night Light",
        category: WidgetCategory::MediaAndControls,
        dock_order: 37,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "DoNotDisturb",
        label_key: "Do Not Disturb",
        category: WidgetCategory::MediaAndControls,
        dock_order: 36,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "KeyboardLayout",
        label_key: "WidgetKeyboardLayout",
        category: WidgetCategory::MediaAndControls,
        dock_order: 19,
        has_settings: false,
    },
    // Productivity
    WidgetDescriptor {
        id: "Focus",
        label_key: "WidgetFocus",
        category: WidgetCategory::Productivity,
        dock_order: 2,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "ScreenTime",
        label_key: "Screen Time",
        category: WidgetCategory::Productivity,
        dock_order: 37,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "Todos",
        label_key: "To-Dos",
        category: WidgetCategory::Productivity,
        dock_order: 38,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "Notes",
        label_key: "Notes",
        category: WidgetCategory::Productivity,
        dock_order: 39,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "Calendar",
        label_key: "Calendar",
        category: WidgetCategory::Productivity,
        dock_order: 40,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "RecentFiles",
        label_key: "Recent Files",
        category: WidgetCategory::Productivity,
        dock_order: 41,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "ActiveWindow",
        label_key: "Active Window",
        category: WidgetCategory::Productivity,
        dock_order: 46,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "ClipboardQuick",
        label_key: "Clipboard Quick",
        category: WidgetCategory::Productivity,
        dock_order: 49,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "VirtualDesktops",
        label_key: "Virtual Desktops",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 47,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "PowerMenu",
        label_key: "Power Menu",
        category: WidgetCategory::SystemAndHardware,
        dock_order: 48,
        has_settings: false,
    },
    // Developer & Finance
    WidgetDescriptor {
        id: "Crypto",
        label_key: "Crypto Watchlist",
        category: WidgetCategory::DeveloperAndFinance,
        dock_order: 42,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "Currency",
        label_key: "Currency Converter",
        category: WidgetCategory::DeveloperAndFinance,
        dock_order: 43,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "GitHubActivity",
        label_key: "GitHub Activity",
        category: WidgetCategory::DeveloperAndFinance,
        dock_order: 44,
        has_settings: true,
    },
    WidgetDescriptor {
        id: "Screenshot",
        label_key: "Screenshot",
        category: WidgetCategory::Productivity,
        dock_order: 50,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "ColorPicker",
        label_key: "Color Picker",
        category: WidgetCategory::DeveloperAndFinance,
        dock_order: 51,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "PowerToys",
        label_key: "PowerToys Hub",
        category: WidgetCategory::Productivity,
        dock_order: 52,
        has_settings: false,
    },
    WidgetDescriptor {
        id: "CustomScript",
        label_key: "WidgetCustomScript",
        category: WidgetCategory::DeveloperAndFinance,
        dock_order: 55,
        has_settings: true,
    },
];

pub fn find_descriptor(id: &str) -> Option<&'static WidgetDescriptor> {
    let norm = if id.eq_ignore_ascii_case("Date") {
        "Clock"
    } else {
        id
    };
    WIDGET_CATALOG
        .iter()
        .find(|w| w.id.eq_ignore_ascii_case(norm))
}

pub fn effective_density(settings: &AppSettings, widget_id: &str) -> WidgetDensityMode {
    settings
        .widget_density_overrides
        .get(widget_id)
        .copied()
        .unwrap_or(settings.global_widget_density)
}

fn trunc_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars || max_chars <= 1 {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DayProgressSnapshot {
    pub now_hhmm: String,
    pub now_hhmmss: String,
    pub phase_label: &'static str,
    pub day_frac: f32,
    pub elapsed_sec: u32,
    pub remaining_sec: u32,
    pub week_frac: f32,
    pub week_day: u32,
    pub weekday_short: String,
    pub month_frac: f32,
    pub month_day: u32,
    pub month_days: u32,
    pub month_short: String,
    pub year_frac: f32,
    pub year_day: u32,
    pub year_days: u32,
    pub year: i32,
}

impl DayProgressSnapshot {
    pub fn from_local(now: chrono::DateTime<Local>) -> Self {
        let elapsed_sec = (now.hour() * 3600 + now.minute() * 60 + now.second()).min(86_400);
        let remaining_sec = 86_400u32.saturating_sub(elapsed_sec);
        let day_frac = (elapsed_sec as f32 / 86_400.0).clamp(0.0, 1.0);
        let phase_label = match now.hour() {
            5..=11 => "Morning",
            12..=16 => "Afternoon",
            17..=20 => "Evening",
            _ => "Night",
        };

        let week_day = now.weekday().num_days_from_monday() + 1;
        let week_frac = (((week_day - 1) as f32 + day_frac) / 7.0).clamp(0.0, 1.0);

        let month_day = now.day();
        let first_month = NaiveDate::from_ymd_opt(now.year(), now.month(), 1).unwrap_or_default();
        let next_month = if now.month() == 12 {
            NaiveDate::from_ymd_opt(now.year() + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(now.year(), now.month() + 1, 1)
        }
        .unwrap_or_default();
        let month_days = (next_month - first_month).num_days().max(28) as u32;
        let month_frac = (((month_day - 1) as f32 + day_frac) / month_days as f32).clamp(0.0, 1.0);

        let year = now.year();
        let year_day = now.ordinal();
        let first_year = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or_default();
        let next_year = NaiveDate::from_ymd_opt(year + 1, 1, 1).unwrap_or_default();
        let year_days = (next_year - first_year).num_days().max(365) as u32;
        let year_frac = (((year_day - 1) as f32 + day_frac) / year_days as f32).clamp(0.0, 1.0);

        Self {
            now_hhmm: now.format("%H:%M").to_string(),
            now_hhmmss: now.format("%H:%M:%S").to_string(),
            phase_label,
            day_frac,
            elapsed_sec,
            remaining_sec,
            week_frac,
            week_day,
            weekday_short: now.format("%a").to_string(),
            month_frac,
            month_day,
            month_days,
            month_short: now.format("%b").to_string(),
            year_frac,
            year_day,
            year_days,
            year,
        }
    }

    pub fn now() -> Self {
        Self::from_local(Local::now())
    }
}

#[derive(Debug, Clone)]
pub struct WidgetRenderText {
    pub id: String,
    pub primary: String,
    pub secondary: String,
    pub progress_frac: Option<f32>,
    pub desired_width: f32,
}

pub struct WidgetDataContext<'a> {
    pub settings: &'a AppSettings,
    pub hw: &'a HardwareSnapshot,
    pub top_procs: &'a TopProcessStats,
    pub brightness_pct: u32,
    pub usb_drives: &'a [RemovableDrive],
    pub media: &'a MediaSnapshot,
    pub visualizer: &'a VisualizerSnapshot,
    pub weather: Option<&'a WeatherSnapshot>,
    pub wireless: &'a [WirelessDeviceBattery],
    pub ai_quotas: &'a [AiQuotaInfo],
    pub market: &'a MarketSnapshot,
    pub master_volume: f32,
    pub master_muted: bool,
    pub mic_muted: bool,
    pub night_light_on: bool,
    pub focus: &'a focus::FocusTimerState,
    pub stopwatch: &'a focus::StopwatchState,
    pub countdown: &'a focus::CountdownState,
    pub screen_time: &'a ScreenTimeTracker,
    pub todos: &'a [TodoItem],
    pub notes: &'a [NoteItem],
    pub calendar_events: &'a [CalendarEvent],
    pub active_window_title: &'a str,
    pub active_window_app: &'a str,
    pub virtual_desktop_index: u32,
    pub virtual_desktop_count: u32,
    pub clipboard_preview: &'a str,
    /// Newest entries of the Windows "Recent" folder (refreshed in the background).
    pub recent_files: &'a [crate::platform::shell::RecentFileEntry],
    pub audio_sessions: &'a [AudioSessionInfo],
    pub custom_script: &'a CustomScriptOutput,
    pub custom_widget_outputs: &'a std::collections::HashMap<String, CustomScriptOutput>,
}

/// One labelled value inside a multi-column dock tile (e.g. CPU / RAM / GPU meters).
#[derive(Debug, Clone, PartialEq)]
pub struct WidgetColumn {
    /// Small caption drawn above the value ("CPU", "IST", ...).
    pub label: String,
    /// The value itself ("22%", "17:31", ...).
    pub value: String,
    /// Optional 0..1 load used for a thin meter under the value.
    pub frac: Option<f32>,
    /// Widest value this column is expected to show; reserves width so the dock
    /// does not jitter when digits change.
    pub template: String,
}

/// Structured column layout for widgets that read better as small labelled meters
/// than as a single crammed text line. `None` means "use the regular two-line tile".
pub fn widget_columns(id: &str, ctx: &WidgetDataContext<'_>) -> Option<Vec<WidgetColumn>> {
    match id {
        "SystemStats" => {
            let mut cols = Vec::new();
            let pct_col = |label: &str, v: f32| WidgetColumn {
                label: label.into(),
                value: format!("{:.0}%", v.clamp(0.0, 100.0)),
                frac: Some((v / 100.0).clamp(0.0, 1.0)),
                template: "00%".into(),
            };
            if ctx.settings.stats_meters.cpu {
                cols.push(pct_col("CPU", ctx.hw.cpu_percent));
            }
            if ctx.settings.stats_meters.memory {
                cols.push(pct_col("RAM", ctx.hw.ram_percent));
            }
            if ctx.settings.stats_meters.gpu {
                if let Some(g) = ctx.hw.gpu_percent {
                    cols.push(pct_col("GPU", g));
                }
            }
            if ctx.settings.stats_meters.gpu_temperature
                && (ctx.hw.gpu_available || ctx.hw.gpu_temp_c.is_some())
            {
                // Keep the column even when a reading is missing so the tile width
                // (and with it the whole dock layout) stays stable.
                cols.push(WidgetColumn {
                    label: "TEMP".into(),
                    value: ctx
                        .hw
                        .gpu_temp_c
                        .map(|t| format!("{:.0}°", t))
                        .unwrap_or_else(|| "—".into()),
                    frac: ctx.hw.gpu_temp_c.map(|t| (t / 100.0).clamp(0.0, 1.0)),
                    template: "00°".into(),
                });
            }
            if ctx.settings.stats_meters.battery {
                if let Some(b) = ctx.hw.battery_percent {
                    cols.push(WidgetColumn {
                        label: "BAT".into(),
                        value: format!("{b}%"),
                        frac: Some(b as f32 / 100.0),
                        template: "100%".into(),
                    });
                }
            }
            (!cols.is_empty()).then_some(cols)
        }
        "WorldClocks" => {
            let utc_now = Utc::now();
            let cols: Vec<WidgetColumn> = ctx
                .settings
                .world_clock_cities
                .iter()
                .take(3)
                .map(|(city, off)| {
                    let h = ((utc_now.hour() as i32 + off).rem_euclid(24)) as u32;
                    // "TOK +1": that city is already on tomorrow.
                    let label = match world_day_shift(*off) {
                        0 => city_abbr(city),
                        d if d > 0 => format!("{} +{d}", city_abbr(city)),
                        d => format!("{} −{}", city_abbr(city), -d),
                    };
                    WidgetColumn {
                        label,
                        value: format!("{:02}:{:02}", h, utc_now.minute()),
                        frac: None,
                        template: "00:00".into(),
                    }
                })
                .collect();
            (!cols.is_empty()).then_some(cols)
        }
        _ => None,
    }
}

/// "VENTOY (E:)" rather than "VENTOY (E:) VENTOY": the volume name is added only
/// when the label does not already carry it.
pub fn usb_drive_title(d: &RemovableDrive) -> String {
    let label = d.label.trim();
    let vol = d.volume_name.trim();
    if vol.is_empty() || label.to_lowercase().contains(&vol.to_lowercase()) {
        if label.is_empty() {
            format!("{}: USB drive", d.letter)
        } else {
            label.to_string()
        }
    } else {
        format!("{label} {vol}")
    }
}

/// "main.rs — bettertaskbar — Visual Studio Code" -> "main.rs — bettertaskbar":
/// the app is already shown on the line above, so its trailing name goes.
pub fn window_title_without_app(title: &str) -> String {
    const SEPS: [&str; 3] = [" — ", " - ", " | "];
    const APPS: [&str; 10] = [
        "Visual Studio Code",
        "Google Chrome",
        "Microsoft Edge",
        "Mozilla Firefox",
        "Brave",
        "Opera",
        "Notepad",
        "File Explorer",
        "Word",
        "Excel",
    ];
    let t = title.trim();
    for sep in SEPS {
        if let Some((head, tail)) = t.rsplit_once(sep) {
            let tail = tail.trim();
            if APPS
                .iter()
                .any(|a| tail.eq_ignore_ascii_case(a) || tail.ends_with(a))
                && !head.trim().is_empty()
            {
                return head.trim().to_string();
            }
        }
    }
    t.to_string()
}

/// Short city tag for clock columns: initials for multi-word names ("New York"
/// -> "NY", "Los Angeles" -> "LA"), else the first three letters ("IST").
pub fn city_abbr(city: &str) -> String {
    let words: Vec<&str> = city
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|w| w.chars().next().is_some_and(|c| c.is_uppercase()))
        .collect();
    if words.len() >= 2 {
        words
            .iter()
            .take(3)
            .filter_map(|w| w.chars().next())
            .collect::<String>()
            .to_uppercase()
    } else {
        city.trim()
            .chars()
            .take(3)
            .collect::<String>()
            .to_uppercase()
    }
}

/// Calendar-day difference between a UTC-offset city and here (+1 = tomorrow there).
pub fn world_day_shift(offset_hours: i32) -> i64 {
    let utc = Utc::now();
    let there = (utc + chrono::Duration::hours(offset_hours as i64)).date_naive();
    (there - Local::now().date_naive()).num_days()
}

/// Speed for the dock tile: background chatter under 1 KB/s reads "0 KB/s"
/// instead of flickering "640 B/s" / "0 B/s".
fn net_speed_tile(bps: u64) -> String {
    if bps < 1024 {
        "0 KB/s".into()
    } else {
        crate::hardware::stats::format_net_speed(bps)
    }
}

/// The wireless device the Bluetooth Battery tile leads with: the emptiest one
/// when any is low (a dying controller must not hide behind "+2"), else the first.
pub fn featured_wireless(wireless: &[WirelessDeviceBattery]) -> Option<&WirelessDeviceBattery> {
    wireless
        .iter()
        .filter(|d| d.is_low)
        .min_by_key(|d| d.percent)
        .or_else(|| wireless.first())
}

/// The wireless audio device (headset / earbuds / speaker) the Audio widget talks
/// about, if one is connected.
pub fn audio_output_device(wireless: &[WirelessDeviceBattery]) -> Option<&WirelessDeviceBattery> {
    wireless.iter().find(|d| {
        matches!(
            d.kind,
            crate::hardware::wireless_battery::WirelessDeviceKind::Headset
                | crate::hardware::wireless_battery::WirelessDeviceKind::Earbuds
                | crate::hardware::wireless_battery::WirelessDeviceKind::Speaker
        )
    })
}

/// "Headphones (soundcore Q30)" -> "soundcore Q30"; keeps short names whole and
/// cuts long ones on a word boundary so the dock never shows "soundco…".
pub fn short_device_name(name: &str, max_chars: usize) -> String {
    let mut n = name.trim();
    if let (Some(a), Some(b)) = (n.find('('), n.rfind(')')) {
        if b > a + 1 {
            n = n[a + 1..b].trim();
        }
    }
    if n.chars().count() <= max_chars {
        return n.to_string();
    }
    let mut out = String::new();
    for word in n.split_whitespace() {
        let next = if out.is_empty() {
            word.to_string()
        } else {
            format!("{out} {word}")
        };
        if next.chars().count() > max_chars {
            break;
        }
        out = next;
    }
    if out.is_empty() {
        trunc_chars(n, max_chars)
    } else {
        out
    }
}

/// Second line of the Audio tile, most useful fact first: a muted mic, the
/// connected headset (with its battery only when it runs low), the one app
/// making sound, or how many are.
fn audio_secondary(ctx: &WidgetDataContext<'_>, active_apps: usize) -> String {
    if ctx.mic_muted {
        return "Mic muted".into();
    }
    if let Some(dev) = audio_output_device(ctx.wireless) {
        let name = short_device_name(&dev.name, 14);
        return if dev.is_low {
            format!("{name} · {}%", dev.percent)
        } else {
            name
        };
    }
    let active: Vec<&AudioSessionInfo> =
        ctx.audio_sessions.iter().filter(|s| s.is_active).collect();
    match active.as_slice() {
        [one] if !one.display_name.trim().is_empty() => trunc_chars(one.display_name.trim(), 14),
        [] => "Volume".into(),
        _ => format!("{active_apps} apps"),
    }
}

pub fn format_widget_tile(id: &str, ctx: &WidgetDataContext<'_>) -> WidgetRenderText {
    let compact = effective_density(ctx.settings, id) == WidgetDensityMode::Compact;
    match id {
        "Clock" | "Date" => {
            let (time, date) = clock::format_clock_parts(ctx.settings, Local::now());
            let date_empty = date.is_empty();
            WidgetRenderText {
                id: "Clock".into(),
                primary: time,
                secondary: if compact { String::new() } else { date },
                progress_frac: None,
                desired_width: if compact || date_empty { 68.0 } else { 118.0 },
            }
        }
        "WorldClocks" => {
            let utc_now = Utc::now();
            let local_h = Local::now().offset().local_minus_utc() / 3600;
            // Cities in your own time zone say nothing the Clock does not; the
            // short tile leads with the ones that differ.
            let mut cities: Vec<&(String, i32)> = ctx.settings.world_clock_cities.iter().collect();
            cities.sort_by_key(|(_, off)| *off == local_h);
            let parts: Vec<String> = cities
                .iter()
                .take(2)
                .map(|(city, off)| {
                    let h = ((utc_now.hour() as i32 + off).rem_euclid(24)) as u32;
                    format!("{} {:02}:{:02}", city_abbr(city), h, utc_now.minute())
                })
                .collect();
            WidgetRenderText {
                id: "WorldClocks".into(),
                // No cities configured: show UTC itself rather than the bare word.
                primary: parts.first().cloned().unwrap_or_else(|| {
                    format!("UTC {:02}:{:02}", utc_now.hour(), utc_now.minute())
                }),
                secondary: parts.get(1).cloned().unwrap_or_default(),
                progress_frac: None,
                desired_width: 96.0,
            }
        }
        "SunriseSunset" => {
            let snap = today_solar_snapshot(ctx.settings.sunrise_lat, ctx.settings.sunrise_lon);
            let sr = format_hours_hhmm(snap.sunrise_hours);
            let ss = format_hours_hhmm(snap.sunset_hours);
            // Far north / south there may be no sunrise or sunset at all today;
            // the old tile invented 06:30 / 18:30.
            let (primary, polar_sub) = match snap.polar {
                Some(crate::productivity::sunrise::PolarDay::PolarNight) => {
                    ("Polar night".to_string(), "No sunrise today")
                }
                Some(crate::productivity::sunrise::PolarDay::MidnightSun) => {
                    ("Midnight sun".to_string(), "No sunset today")
                }
                None => (format!("↑ {sr}  ↓ {ss}"), ""),
            };
            let secondary = if compact {
                String::new()
            } else if !polar_sub.is_empty() {
                polar_sub.into()
            } else {
                // "Set in 4h 00m · 9h 30m" left the second number unexplained.
                let ev = if snap.next_is_sunset {
                    "Sunset"
                } else {
                    "Sunrise"
                };
                format!("{ev} in {}", format_duration_hm(snap.minutes_until_next))
            };
            WidgetRenderText {
                id: "SunriseSunset".into(),
                primary,
                secondary,
                progress_frac: Some(snap.arc_progress),
                desired_width: 152.0,
            }
        }
        "Weather" => {
            // Typographic minus: "−4°" reads as a temperature, "-4°" as a dash.
            let primary = ctx
                .weather
                .map(|w| {
                    WeatherService::format_temp_short(w.temp_c, ctx.settings.weather_unit)
                        .replace('-', "−")
                })
                .unwrap_or_else(|| "—".into());
            let secondary = ctx
                .weather
                .map(|w| match w.precip_chance_now {
                    // "Moderate rain · 85% rain" said rain twice; only add the chance
                    // when the sky itself does not already say it.
                    Some(p)
                        if p >= 30
                            && !crate::render::primitives::weather_is_wet(w.weather_code) =>
                    {
                        format!("{} · {p}% rain", w.condition_label)
                    }
                    _ => w.condition_label.clone(),
                })
                .unwrap_or_else(|| "No data yet".into());
            WidgetRenderText {
                id: "Weather".into(),
                primary,
                secondary: if compact { String::new() } else { secondary },
                progress_frac: None,
                desired_width: if compact { 58.0 } else { 104.0 },
            }
        }
        "DayProgress" => {
            let snap = DayProgressSnapshot::now();
            let left_hm = format_duration_hm(snap.remaining_sec / 60);
            let primary = if compact {
                format!("{:.0}%", snap.day_frac * 100.0)
            } else {
                format!("{:.0}% · {left_hm} left", snap.day_frac * 100.0)
            };
            let secondary = if compact {
                String::new()
            } else {
                format!(
                    "W {:.0}% · M {:.0}% · Y {:.0}%",
                    snap.week_frac * 100.0,
                    snap.month_frac * 100.0,
                    snap.year_frac * 100.0
                )
            };
            WidgetRenderText {
                id: "DayProgress".into(),
                primary,
                secondary,
                progress_frac: Some(snap.day_frac),
                desired_width: if compact { 74.0 } else { 156.0 },
            }
        }
        "Stopwatch" => {
            let secondary = if compact {
                String::new()
            } else {
                match (
                    ctx.stopwatch.running,
                    ctx.stopwatch.elapsed_sec > 0,
                    ctx.stopwatch.laps.len(),
                ) {
                    (true, _, l) if l > 0 => {
                        format!("Running · {l} lap{}", if l == 1 { "" } else { "s" })
                    }
                    (true, _, _) => "Running".into(),
                    (false, true, l) if l > 0 => {
                        format!("Paused · {l} lap{}", if l == 1 { "" } else { "s" })
                    }
                    (false, true, _) => "Paused".into(),
                    _ => "Stopwatch".into(),
                }
            };
            WidgetRenderText {
                id: "Stopwatch".into(),
                primary: ctx.stopwatch.formatted(),
                secondary,
                progress_frac: Some((ctx.stopwatch.elapsed_sec % 60) as f32 / 60.0),
                desired_width: 144.0,
            }
        }
        "Countdown" => {
            let secondary = if compact {
                String::new()
            } else if ctx.countdown.is_finished() {
                "Finished!".into()
            } else if ctx.countdown.running {
                // When it rings is what you plan around; "Left · 10m" was the total.
                let end =
                    Local::now() + chrono::Duration::seconds(ctx.countdown.remaining_sec as i64);
                format!(
                    "Ends {}",
                    end.format(if ctx.settings.clock_24_hour {
                        "%H:%M"
                    } else {
                        "%-I:%M %p"
                    })
                )
            } else if ctx.countdown.remaining_sec < ctx.countdown.total_sec {
                format!("Paused · {}", ctx.countdown.total_label())
            } else {
                format!("Timer · {}", ctx.countdown.total_label())
            };
            WidgetRenderText {
                id: "Countdown".into(),
                primary: ctx.countdown.formatted(),
                secondary,
                progress_frac: Some(ctx.countdown.remaining_fraction()),
                desired_width: 144.0,
            }
        }
        "SystemStats" => {
            let mut parts = Vec::new();
            if ctx.settings.stats_meters.cpu {
                parts.push(format!("C {:.0}%", ctx.hw.cpu_percent));
            }
            if ctx.settings.stats_meters.memory {
                parts.push(format!("R {:.0}%", ctx.hw.ram_percent));
            }
            if ctx.settings.stats_meters.gpu {
                if let Some(g) = ctx.hw.gpu_percent {
                    parts.push(format!("G {:.0}%", g));
                }
            }
            let primary = if parts.is_empty() {
                "Stats".into()
            } else {
                parts.join(" · ")
            };
            let secondary = ctx
                .hw
                .gpu_temp_c
                .filter(|_| ctx.settings.stats_meters.gpu_temperature)
                .map(|t| format!("{:.0}°C GPU", t))
                .unwrap_or_default();
            WidgetRenderText {
                id: "SystemStats".into(),
                primary,
                secondary,
                progress_frac: Some(ctx.hw.cpu_percent / 100.0),
                desired_width: if compact { 96.0 } else { 142.0 },
            }
        }
        "TopCpu" => WidgetRenderText {
            id: "TopCpu".into(),
            // App name, not file name; "Sys" spelled as what it is.
            primary: if ctx.top_procs.top_cpu_name.is_empty() {
                "CPU idle".into()
            } else {
                trunc_chars(
                    &crate::productivity::screentime::friendly_app_name(
                        &ctx.top_procs.top_cpu_name,
                    ),
                    16,
                )
            },
            secondary: if compact {
                String::new()
            } else if ctx.top_procs.top_cpu_name.is_empty() {
                format!("{:.0}% total", ctx.hw.cpu_percent)
            } else {
                format!(
                    "{:.0}% · CPU {:.0}% total",
                    ctx.top_procs.top_cpu_percent, ctx.hw.cpu_percent
                )
            },
            progress_frac: Some((ctx.top_procs.top_cpu_percent / 100.0).clamp(0.0, 1.0)),
            desired_width: 118.0,
        },
        "TopRam" => {
            let ram_frac = if ctx.hw.ram_total_gb > 0.1 {
                (ctx.top_procs.top_ram_mb as f32 / (ctx.hw.ram_total_gb * 1024.0)).clamp(0.0, 1.0)
            } else {
                (ctx.hw.ram_percent / 100.0).clamp(0.0, 1.0)
            };
            WidgetRenderText {
                id: "TopRam".into(),
                primary: if ctx.top_procs.top_ram_name.is_empty() {
                    "Memory".into()
                } else {
                    trunc_chars(
                        &crate::productivity::screentime::friendly_app_name(
                            &ctx.top_procs.top_ram_name,
                        ),
                        16,
                    )
                },
                secondary: if compact {
                    String::new()
                } else if ctx.top_procs.top_ram_name.is_empty() {
                    format!("{:.0}% in use", ctx.hw.ram_percent)
                } else {
                    format!(
                        "{} · {:.0}% RAM",
                        crate::hardware::processes::format_ram_mb(ctx.top_procs.top_ram_mb),
                        ctx.hw.ram_percent
                    )
                },
                progress_frac: Some(ram_frac),
                desired_width: 120.0,
            }
        }
        "Brightness" => WidgetRenderText {
            id: "Brightness".into(),
            primary: format!("{}%", ctx.brightness_pct),
            secondary: if compact {
                String::new()
            } else {
                "Display".into()
            },
            progress_frac: Some(ctx.brightness_pct as f32 / 100.0),
            desired_width: 82.0,
        },
        "NetSpeed" => WidgetRenderText {
            id: "NetSpeed".into(),
            primary: format!("↓ {}", net_speed_tile(ctx.hw.net_down_bps)),
            secondary: format!("↑ {}", net_speed_tile(ctx.hw.net_up_bps)),
            progress_frac: None,
            desired_width: 112.0,
        },
        "Battery" => {
            let pct = ctx.hw.battery_percent;
            let primary = pct.map(|p| format!("{p}%")).unwrap_or_else(|| "AC".into());
            let secondary = if compact {
                String::new()
            } else if ctx.hw.battery_charging {
                "Charging".into()
            } else if ctx.hw.energy_saver_active {
                "Energy Saver".into()
            } else if let Some(secs) = ctx.hw.battery_life_secs {
                format!("{} left", format_duration_hm(secs / 60))
            } else if pct.is_some() {
                if ctx.hw.battery_ac_online && pct.is_some_and(|p| p >= 99) {
                    "Fully charged".into()
                } else if ctx.hw.battery_ac_online {
                    "Plugged in".into()
                } else {
                    "Battery".into()
                }
            } else {
                "AC Power".into()
            };
            WidgetRenderText {
                id: "Battery".into(),
                primary,
                secondary,
                progress_frac: pct.map(|p| p as f32 / 100.0),
                desired_width: 96.0,
            }
        }
        "BluetoothBattery" => {
            let first = featured_wireless(ctx.wireless);
            let primary = first
                .map(|d| format!("{}%", d.percent))
                .unwrap_or_else(|| "Wireless".into());
            let secondary = if compact {
                String::new()
            } else if let Some(d) = first {
                let name = short_device_name(&d.name, 16);
                if ctx.wireless.len() > 1 {
                    format!("{name} +{}", ctx.wireless.len() - 1)
                } else {
                    name
                }
            } else {
                "No device".into()
            };
            WidgetRenderText {
                id: "BluetoothBattery".into(),
                primary,
                secondary,
                progress_frac: first.map(|d| d.percent as f32 / 100.0),
                desired_width: 112.0,
            }
        }
        "Storage" => {
            let first = ctx.hw.drives.first();
            // "C 184 GB" did not say free or used.
            let primary = first
                .map(|d| {
                    format!(
                        "{}: {:.0} GB free",
                        d.letter.trim_end_matches(':'),
                        d.free_gb
                    )
                })
                .unwrap_or_else(|| "Disk".into());
            let secondary = if compact {
                String::new()
            } else if let Some(d) = first {
                if d.used_percent >= 90.0 {
                    format!("Almost full · {:.0}% used", d.used_percent)
                } else if ctx.hw.drives.len() > 1 {
                    format!(
                        "{:.0}% used · {} drives",
                        d.used_percent,
                        ctx.hw.drives.len()
                    )
                } else {
                    format!("{:.0}% used of {:.0} GB", d.used_percent, d.total_gb)
                }
            } else {
                "Storage".into()
            };
            let frac = first.map(|d| (d.used_percent / 100.0).clamp(0.0, 1.0));
            WidgetRenderText {
                id: "Storage".into(),
                primary,
                secondary,
                progress_frac: frac,
                desired_width: 118.0,
            }
        }
        "UsbEject" => {
            let count = ctx.usb_drives.len();
            let first = ctx.usb_drives.first();
            let primary = if count > 1 {
                format!("{count} USB drives")
            } else if let Some(d) = first {
                trunc_chars(&usb_drive_title(d), 20)
            } else {
                "USB".into()
            };
            let secondary = if compact {
                String::new()
            } else if count > 1 {
                "Click to eject".into()
            } else if let Some(d) = first {
                if d.total_gb > 0.05 {
                    format!("Eject · {:.0}G free", d.free_gb)
                } else {
                    "Eject safely".into()
                }
            } else {
                "No drives".into()
            };
            WidgetRenderText {
                id: "UsbEject".into(),
                primary,
                secondary,
                progress_frac: None,
                desired_width: 108.0,
            }
        }
        "OnScreenKeyboard" => {
            let open = crate::platform::shell::is_on_screen_keyboard_open();
            WidgetRenderText {
                id: "OnScreenKeyboard".into(),
                primary: "Keyboard".into(),
                secondary: if compact {
                    String::new()
                } else if open {
                    "On screen".into()
                } else {
                    "Click to show".into()
                },
                progress_frac: None,
                desired_width: 92.0,
            }
        }
        "Notifications" => WidgetRenderText {
            id: "Notifications".into(),
            primary: "Notifications".into(),
            secondary: if compact {
                String::new()
            } else if ctx.settings.focus_mode_enabled {
                "Do not disturb on".into()
            } else {
                "Win+N".into()
            },
            progress_frac: None,
            desired_width: 84.0,
        },
        "Audio" => {
            let pct = (ctx.master_volume * 100.0).round() as i32;
            let active_apps = ctx.audio_sessions.iter().filter(|s| s.is_active).count();
            WidgetRenderText {
                id: "Audio".into(),
                primary: if ctx.master_muted {
                    "Muted".into()
                } else {
                    format!("{pct}%")
                },
                secondary: if compact {
                    String::new()
                } else {
                    audio_secondary(ctx, active_apps)
                },
                progress_frac: Some(if ctx.master_muted {
                    0.0
                } else {
                    ctx.master_volume
                }),
                desired_width: 96.0,
            }
        }
        // State first, then the one thing a click does. The old "Mic On / Live ·
        // Input / LIVE" said "on" three times and cut "Click un…" in half.
        "Microphone" => WidgetRenderText {
            id: "Microphone".into(),
            primary: if ctx.mic_muted {
                "Mic muted".into()
            } else {
                "Mic on".into()
            },
            secondary: if compact {
                String::new()
            } else if ctx.mic_muted {
                "Click to unmute".into()
            } else {
                "Click to mute".into()
            },
            progress_frac: None,
            desired_width: 112.0,
        },
        "QuickSettings" => {
            // Volume is the value people check; the second line lists what is
            // switched on. "Quick" / "Night ON" named the widget, not its state.
            let primary = if ctx.master_muted {
                "Muted".to_string()
            } else {
                format!("Vol {:.0}%", (ctx.master_volume * 100.0).round())
            };
            let mut on: Vec<&str> = Vec::new();
            if ctx.night_light_on {
                on.push("Night light");
            }
            if ctx.settings.focus_mode_enabled {
                on.push("DND");
            }
            if ctx.mic_muted {
                on.push("Mic off");
            }
            let sec = if compact {
                String::new()
            } else if on.is_empty() {
                "Quick settings".into()
            } else {
                on.join(" · ")
            };
            WidgetRenderText {
                id: "QuickSettings".into(),
                primary,
                secondary: sec,
                progress_frac: None,
                desired_width: 108.0,
            }
        }
        "NightLight" => WidgetRenderText {
            id: "NightLight".into(),
            primary: "Night light".into(),
            secondary: if compact {
                String::new()
            } else if ctx.night_light_on {
                "On · warm screen".into()
            } else {
                "Off".into()
            },
            progress_frac: None,
            desired_width: 116.0,
        },
        "DoNotDisturb" => WidgetRenderText {
            id: "DoNotDisturb".into(),
            // Spelled out: "DND" is jargon to many people.
            primary: "Do not disturb".into(),
            secondary: if compact {
                String::new()
            } else if ctx.settings.focus_mode_enabled {
                "On · alerts silenced".into()
            } else {
                "Off".into()
            },
            progress_frac: None,
            desired_width: 112.0,
        },
        "KeyboardLayout" => {
            let code = if ctx.hw.keyboard_layout.is_empty() {
                "ENG"
            } else {
                ctx.hw.keyboard_layout.as_str()
            };
            WidgetRenderText {
                id: "KeyboardLayout".into(),
                primary: code.to_string(),
                secondary: if compact {
                    String::new()
                } else {
                    crate::hardware::stats::keyboard_layout_name_for_code(code).into()
                },
                progress_frac: None,
                desired_width: 96.0,
            }
        }
        "Focus" => WidgetRenderText {
            id: "Focus".into(),
            primary: ctx.focus.formatted(),
            secondary: if compact {
                String::new()
            } else if !ctx.focus.running && ctx.focus.remaining_sec < ctx.focus.total_sec {
                // Paused mid-session: say so, the amber ring alone was easy to miss.
                format!(
                    "Paused · {}/{}",
                    ctx.focus.session_index, ctx.focus.total_sessions
                )
            } else {
                ctx.focus.session_label()
            },
            progress_frac: Some(ctx.focus.progress()),
            desired_width: 112.0,
        },
        "ScreenTime" => {
            let total = ctx.screen_time.today_total_secs();
            let top = ctx.screen_time.top_apps(1);
            let sub = if compact {
                String::new()
            } else if let Some((app, secs)) = top.first() {
                let name = crate::productivity::screentime::friendly_app_name(app);
                if total > 0 {
                    let share = (*secs as f32 / total as f32 * 100.0).clamp(0.0, 100.0);
                    format!("{} · {:.0}%", trunc_chars(&name, 12), share)
                } else {
                    trunc_chars(&name, 14)
                }
            } else {
                "Today".into()
            };
            WidgetRenderText {
                id: "ScreenTime".into(),
                primary: ctx.screen_time.formatted_total(),
                secondary: sub,
                progress_frac: Some((total as f32 / (8.0 * 3600.0)).clamp(0.0, 1.0)),
                desired_width: 114.0,
            }
        }
        "Todos" => {
            let done = ctx.todos.iter().filter(|t| t.done).count();
            let total = ctx.todos.len();
            let open = total - done;
            let frac = if total > 0 {
                done as f32 / total as f32
            } else {
                0.0
            };
            // Lead with the task itself; the counts follow. "1/3 To-Do" + a "2"
            // badge + a bar said the same number three ways and left 16 chars
            // for the thing you actually have to do.
            let next = ctx.todos.iter().find(|t| !t.done);
            let (primary, secondary) = match next {
                Some(t) => (
                    trunc_chars(&t.text, 24),
                    if done > 0 {
                        format!("{open} left · {done} done")
                    } else if open == 1 {
                        "1 task".into()
                    } else {
                        format!("{open} tasks")
                    },
                ),
                None if total > 0 => (
                    "All done".into(),
                    if total == 1 {
                        "1 task completed".into()
                    } else {
                        format!("{total} tasks completed")
                    },
                ),
                None => ("To-do".into(), "Add a task".into()),
            };
            WidgetRenderText {
                id: "Todos".into(),
                primary,
                secondary: if compact { String::new() } else { secondary },
                progress_frac: Some(frac),
                desired_width: 122.0,
            }
        }
        "Notes" => {
            let count = ctx.notes.len();
            // The latest note is the content; "Notes (2)" was only a label.
            let (primary, secondary) = match ctx.notes.first() {
                Some(n) => (trunc_chars(n.text.lines().next().unwrap_or(""), 24), {
                    let what = if count == 1 {
                        "1 note".to_string()
                    } else {
                        format!("{count} notes")
                    };
                    if n.updated_at.trim().is_empty() {
                        what
                    } else {
                        format!("{what} · {}", n.updated_at.trim())
                    }
                }),
                None => ("Notes".into(), "Add a note".into()),
            };
            WidgetRenderText {
                id: "Notes".into(),
                primary,
                secondary: if compact { String::new() } else { secondary },
                progress_frac: None,
                desired_width: 114.0,
            }
        }
        "Calendar" => {
            let now_ep = Utc::now().timestamp();
            if let Some(ev) = next_upcoming_event(ctx.calendar_events, now_ep) {
                let live = ev.start_epoch <= now_ep;
                WidgetRenderText {
                    id: "Calendar".into(),
                    primary: trunc_chars(&ev.title, 22),
                    secondary: if compact {
                        String::new()
                    } else if live {
                        let left = ((ev.end_epoch - now_ep) / 60).max(1) as u32;
                        format!("Now · {} left", format_duration_hm(left))
                    } else {
                        format_time_until(ev.start_epoch, now_ep, ctx.settings.clock_24_hour)
                    },
                    progress_frac: None,
                    desired_width: 124.0,
                }
            } else {
                WidgetRenderText {
                    id: "Calendar".into(),
                    primary: "Calendar".into(),
                    secondary: if compact {
                        String::new()
                    } else if ctx.settings.ical_urls.is_empty() {
                        "Add .ics".into()
                    } else {
                        "All clear".into()
                    },
                    progress_frac: None,
                    desired_width: 102.0,
                }
            }
        }
        // The newest file is the point of the widget; "Recent / Files" named it.
        "RecentFiles" => match ctx.recent_files.first() {
            Some(f) => WidgetRenderText {
                id: "RecentFiles".into(),
                primary: trunc_chars(&f.name, 22),
                secondary: if compact {
                    String::new()
                } else if f.modified_label.trim().is_empty() {
                    "Recent file".into()
                } else {
                    f.modified_label.trim().to_string()
                },
                progress_frac: None,
                desired_width: 140.0,
            },
            None => WidgetRenderText {
                id: "RecentFiles".into(),
                primary: "Recent files".into(),
                secondary: if compact {
                    String::new()
                } else {
                    "None yet".into()
                },
                progress_frac: None,
                desired_width: 96.0,
            },
        },
        "Crypto" => {
            if let Some(first) = ctx.market.crypto.first() {
                let sym = first.symbol.trim_end_matches("USDT");
                let price_s = crate::hardware::market::format_crypto_price(first.price);
                // The change already sits in the coloured pill; the second line
                // shows the next coins instead of repeating it.
                let others: Vec<String> = ctx
                    .market
                    .crypto
                    .iter()
                    .skip(1)
                    .take(2)
                    .map(|c| {
                        format!(
                            "{} {}",
                            c.symbol.trim_end_matches("USDT"),
                            crate::hardware::market::format_crypto_price(c.price)
                        )
                    })
                    .collect();
                let secondary = if compact {
                    String::new()
                } else if !others.is_empty() {
                    others.join(" · ")
                } else {
                    format!("{:+.1}% in 24h", first.change_24h_pct)
                };
                WidgetRenderText {
                    id: "Crypto".into(),
                    primary: format!("{sym} {price_s}"),
                    secondary,
                    progress_frac: None,
                    desired_width: 126.0,
                }
            } else {
                WidgetRenderText {
                    id: "Crypto".into(),
                    primary: "Crypto".into(),
                    secondary: if compact {
                        String::new()
                    } else {
                        "Loading prices…".into()
                    },
                    progress_frac: None,
                    desired_width: 102.0,
                }
            }
        }
        "Currency" => WidgetRenderText {
            id: "Currency".into(),
            primary: format!(
                "{} {} → {}",
                crate::hardware::market::group_thousands(ctx.settings.currency_amount, 0),
                ctx.settings.currency_from,
                ctx.settings.currency_to
            ),
            secondary: if compact {
                String::new()
            } else {
                ctx.market
                    .currency_rate
                    .map(|r| {
                        format!(
                            "{} {}",
                            crate::hardware::market::group_thousands(
                                ctx.settings.currency_amount * r,
                                2
                            ),
                            ctx.settings.currency_to
                        )
                    })
                    .unwrap_or_else(|| "Loading rate…".into())
            },
            progress_frac: None,
            desired_width: 112.0,
        },
        "GitHubActivity" => {
            let user = ctx.settings.github_username.trim();
            WidgetRenderText {
                id: "GitHubActivity".into(),
                primary: if user.is_empty() {
                    "GitHub".into()
                } else {
                    trunc_chars(user, 14)
                },
                secondary: if compact {
                    String::new()
                } else if user.is_empty() {
                    // No account: never show someone else's (or cached) activity.
                    "Set a username".into()
                } else if !ctx.market.github_summary.is_empty() {
                    trunc_chars(&ctx.market.github_summary, 24)
                } else {
                    "Loading…".into()
                },
                progress_frac: None,
                desired_width: 116.0,
            }
        }
        "ActiveWindow" => {
            let app_name =
                crate::productivity::screentime::friendly_app_name(ctx.active_window_app);
            let app = if ctx.active_window_app.is_empty() {
                "Desktop".to_string()
            } else {
                trunc_chars(&app_name, 18)
            };
            let title = if ctx.active_window_title.is_empty() {
                "Nothing focused".to_string()
            } else {
                trunc_chars(&window_title_without_app(ctx.active_window_title), 26)
            };
            WidgetRenderText {
                id: "ActiveWindow".into(),
                primary: app,
                secondary: if compact { String::new() } else { title },
                progress_frac: None,
                desired_width: 148.0,
            }
        }
        "VirtualDesktops" => {
            let idx = ctx.virtual_desktop_index.max(1);
            let cnt = ctx.virtual_desktop_count.max(idx);
            WidgetRenderText {
                id: "VirtualDesktops".into(),
                primary: if cnt > 1 {
                    format!("Desk {idx}/{cnt}")
                } else {
                    format!("Desk {idx}")
                },
                secondary: if compact {
                    String::new()
                } else {
                    "Switch".into()
                },
                progress_frac: None,
                desired_width: 82.0,
            }
        }
        "PowerMenu" => WidgetRenderText {
            id: "PowerMenu".into(),
            primary: "Power".into(),
            secondary: if compact {
                String::new()
            } else {
                "Lock · Sleep".into()
            },
            progress_frac: None,
            desired_width: 96.0,
        },
        "Screenshot" => WidgetRenderText {
            id: "Screenshot".into(),
            // "Snip" is tool jargon; say what it makes.
            primary: "Screenshot".into(),
            secondary: if compact {
                String::new()
            } else {
                "Win+Shift+S".into()
            },
            progress_frac: None,
            desired_width: 92.0,
        },
        "ColorPicker" => {
            let clip_hex = ctx.clipboard_preview.trim();
            let valid_hex = clip_hex.len() == 7
                && clip_hex.starts_with('#')
                && crate::theme::ColorRgba::from_hex(clip_hex).is_some();
            WidgetRenderText {
                id: "ColorPicker".into(),
                // "#HEX / Pick Color" read like a placeholder left in.
                primary: if valid_hex {
                    clip_hex.to_ascii_uppercase()
                } else {
                    "Color picker".into()
                },
                secondary: if compact {
                    String::new()
                } else if valid_hex {
                    "Copied · click to pick".into()
                } else {
                    "Click to pick".into()
                },
                progress_frac: None,
                desired_width: 96.0,
            }
        }
        "PowerToys" => WidgetRenderText {
            id: "PowerToys".into(),
            primary: "PowerToys".into(),
            secondary: if compact {
                String::new()
            } else if !crate::platform::powertoys::is_powertoys_installed() {
                "Not installed".into()
            } else if ctx.settings.powertoys_always_awake {
                // The one PowerToys state that matters at a glance.
                "Always Awake on".into()
            } else {
                "Tools & shortcuts".into()
            },
            progress_frac: None,
            desired_width: 96.0,
        },
        "CustomScript" => {
            let label = if ctx.settings.custom_script_label.trim().is_empty() {
                "Script".to_string()
            } else {
                trunc_chars(ctx.settings.custom_script_label.trim(), 14)
            };
            let primary = if ctx.custom_script.primary.trim().is_empty() {
                label.clone()
            } else {
                trunc_chars(ctx.custom_script.primary.trim(), 20)
            };
            let error = ctx
                .custom_script
                .last_error
                .as_deref()
                .map(str::trim)
                .filter(|e| !e.is_empty());
            let secondary = if compact {
                String::new()
            } else if let Some(e) = error {
                // A failing script said "Deploy / Deploy" with a stale bar; now it
                // says it failed and why.
                trunc_chars(&format!("Failed · {e}"), 24)
            } else if !ctx.custom_script.secondary.trim().is_empty() {
                trunc_chars(ctx.custom_script.secondary.trim(), 18)
            } else if ctx.settings.custom_script_command.trim().is_empty() {
                "Set a command".into()
            } else {
                "Waiting for output".into()
            };
            WidgetRenderText {
                id: "CustomScript".into(),
                primary,
                secondary,
                progress_frac: if error.is_some() {
                    None
                } else {
                    ctx.custom_script.progress
                },
                desired_width: 118.0,
            }
        }
        "ClipboardQuick" => {
            let has = !ctx.clipboard_preview.is_empty();
            let clip = if has {
                // One line of the copied text, newlines and runs of spaces folded.
                let one_line = ctx
                    .clipboard_preview
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                trunc_chars(&one_line, 22)
            } else {
                "Clipboard".to_string()
            };
            WidgetRenderText {
                id: "ClipboardQuick".into(),
                primary: clip,
                secondary: if compact {
                    String::new()
                } else if has {
                    format!("{} chars · Win+V", ctx.clipboard_preview.chars().count())
                } else {
                    "Empty · Win+V".into()
                },
                progress_frac: None,
                desired_width: 118.0,
            }
        }
        "AiLimits" => {
            let mode = ctx.settings.ai_usage_ring;
            // Only providers with a real figure compete for the headline.
            let mut active: Vec<&AiQuotaInfo> =
                ctx.ai_quotas.iter().filter(|q| q.known()).collect();
            active.sort_by(|a, b| {
                b.ring_percent(mode)
                    .partial_cmp(&a.ring_percent(mode))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            if let Some(peak) = active.first() {
                let peak_pct = peak.ring_percent(mode).clamp(0.0, 100.0);
                let primary = format!("{} {:.0}%", peak.provider.short_name(), peak_pct);
                let secondary = if compact {
                    String::new()
                } else if active.len() > 1 {
                    let second = active[1];
                    let second_pct = second.ring_percent(mode).clamp(0.0, 100.0);
                    format!(
                        "{} {:.0}% · {} active",
                        second.provider.short_name(),
                        second_pct,
                        active.len()
                    )
                } else {
                    trunc_chars(&format!("Resets in {}", peak.reset_countdown), 20)
                };
                WidgetRenderText {
                    id: "AiLimits".into(),
                    primary,
                    secondary,
                    progress_frac: Some(peak_pct / 100.0),
                    desired_width: 132.0,
                }
            } else {
                WidgetRenderText {
                    id: "AiLimits".into(),
                    primary: "AI Quotas".into(),
                    secondary: if compact {
                        String::new()
                    } else if ctx.ai_quotas.is_empty() {
                        "Checking…".into()
                    } else {
                        "None set up".into()
                    },
                    progress_frac: Some(0.0),
                    desired_width: 118.0,
                }
            }
        }
        "Media" => {
            let active = ctx.media.active();
            let title = active
                .map(|m| {
                    if m.title.is_empty() {
                        m.player_name.clone()
                    } else {
                        m.title.clone()
                    }
                })
                .unwrap_or_else(|| "No Media".into());
            let artist = active.map(|m| m.artist.clone()).unwrap_or_default();
            let base_w = if ctx.settings.taskbar_widget_fixed_width {
                230.0
            } else {
                let text_w = (title.len().max(artist.len()) as f32 * 6.5).clamp(70.0, 150.0);
                let ctrl_w = if ctx.settings.taskbar_widget_controls_enabled {
                    66.0
                } else {
                    0.0
                };
                let viz_w = if ctx.settings.taskbar_visualizer_enabled
                    && (ctx.visualizer.has_content || ctx.settings.taskbar_visualizer_baseline)
                {
                    54.0
                } else {
                    0.0
                };
                44.0 + text_w + ctrl_w + viz_w
            };
            let is_playing = active.is_some_and(|m| m.status == MediaPlaybackState::Playing);
            WidgetRenderText {
                id: "Media".into(),
                primary: title,
                secondary: if active.is_none() || is_playing || !artist.is_empty() {
                    artist
                } else {
                    "Paused".into()
                },
                progress_frac: active.and_then(|m| {
                    if m.duration_sec > 0.1 {
                        Some((m.position_sec / m.duration_sec) as f32)
                    } else {
                        None
                    }
                }),
                desired_width: base_w,
            }
        }
        other => {
            if let Some(cfg) = ctx.settings.custom_widgets.iter().find(|c| c.id == other) {
                let out = ctx.custom_widget_outputs.get(other);
                let primary = out
                    .map(|o| o.primary.trim())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| {
                        if cfg.title.trim().is_empty() {
                            "Script"
                        } else {
                            cfg.title.trim()
                        }
                    });
                let secondary = if compact {
                    String::new()
                } else {
                    out.map(|o| o.secondary.trim())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| {
                            if cfg.command.trim().is_empty() {
                                "Configure"
                            } else {
                                cfg.title.trim()
                            }
                        })
                        .to_string()
                };
                return WidgetRenderText {
                    id: other.to_string(),
                    primary: trunc_chars(primary, 20),
                    secondary: trunc_chars(&secondary, 18),
                    progress_frac: out.and_then(|o| o.progress),
                    desired_width: cfg.max_width.clamp(64.0, 240.0),
                };
            }
            if let Some(provider) = AiProviderId::from_widget_id(other) {
                if let Some(q) = ctx.ai_quotas.iter().find(|q| q.provider == provider) {
                    if q.configured && !q.exact {
                        // Signed in, but no exact quota: no made-up percentage.
                        return WidgetRenderText {
                            id: other.to_string(),
                            primary: provider.short_name().to_string(),
                            secondary: if compact {
                                String::new()
                            } else {
                                trunc_chars(&q.reset_countdown, 18)
                            },
                            progress_frac: None,
                            desired_width: 114.0,
                        };
                    }
                    if q.configured {
                        let pct = q.ring_percent(ctx.settings.ai_usage_ring).clamp(0.0, 100.0);
                        return WidgetRenderText {
                            id: other.to_string(),
                            primary: format!("{} {:.0}%", provider.short_name(), pct),
                            secondary: if compact {
                                String::new()
                            } else {
                                trunc_chars(&q.reset_countdown, 16)
                            },
                            progress_frac: Some(pct / 100.0),
                            desired_width: 114.0,
                        };
                    }
                    return WidgetRenderText {
                        id: other.to_string(),
                        primary: provider.short_name().to_string(),
                        secondary: if compact {
                            String::new()
                        } else {
                            "Not set".into()
                        },
                        progress_frac: Some(0.0),
                        desired_width: 104.0,
                    };
                }
                return WidgetRenderText {
                    id: other.to_string(),
                    primary: provider.short_name().to_string(),
                    secondary: if compact {
                        String::new()
                    } else {
                        "Checking…".into()
                    },
                    progress_frac: None,
                    desired_width: 104.0,
                };
            }
            WidgetRenderText {
                id: other.to_string(),
                primary: other.to_string(),
                secondary: String::new(),
                progress_frac: None,
                desired_width: 72.0,
            }
        }
    }
}
