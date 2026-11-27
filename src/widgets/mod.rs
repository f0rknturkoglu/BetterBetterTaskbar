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
    sunrise::{format_hours_hhmm, today_sunrise_sunset},
    NoteItem, ScreenTimeTracker, TodoItem,
};
use chrono::{Local, Timelike, Utc};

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
        has_settings: false,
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
                    WidgetColumn {
                        label: city.chars().take(3).collect::<String>().to_uppercase(),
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
            let parts: Vec<String> = ctx
                .settings
                .world_clock_cities
                .iter()
                .take(2)
                .map(|(city, off)| {
                    let h = ((utc_now.hour() as i32 + off).rem_euclid(24)) as u32;
                    let abbr: String = city.chars().take(3).collect();
                    format!("{abbr} {:02}:{:02}", h, utc_now.minute())
                })
                .collect();
            WidgetRenderText {
                id: "WorldClocks".into(),
                primary: parts.first().cloned().unwrap_or_else(|| "UTC".into()),
                secondary: parts.get(1).cloned().unwrap_or_default(),
                progress_frac: None,
                desired_width: 96.0,
            }
        }
        "SunriseSunset" => {
            let (sr, ss) = today_sunrise_sunset(ctx.settings.sunrise_lat, ctx.settings.sunrise_lon)
                .map(|(r, s)| (format_hours_hhmm(r), format_hours_hhmm(s)))
                .unwrap_or_else(|| ("06:30".into(), "18:30".into()));
            WidgetRenderText {
                id: "SunriseSunset".into(),
                primary: format!("↑ {sr}"),
                secondary: format!("↓ {ss}"),
                progress_frac: None,
                desired_width: 82.0,
            }
        }
        "Weather" => {
            let primary = ctx
                .weather
                .map(|w| WeatherService::format_temp_short(w.temp_c, ctx.settings.weather_unit))
                .unwrap_or_else(|| "—°".into());
            let secondary = ctx
                .weather
                .map(|w| match w.precip_chance_now {
                    Some(p) if p >= 30 => format!("{} · {p}% rain", w.condition_label),
                    _ => w.condition_label.clone(),
                })
                .unwrap_or_else(|| "Weather".into());
            WidgetRenderText {
                id: "Weather".into(),
                primary,
                secondary: if compact { String::new() } else { secondary },
                progress_frac: None,
                desired_width: if compact { 58.0 } else { 104.0 },
            }
        }
        "DayProgress" => {
            let now = Local::now();
            let secs = (now.hour() * 3600 + now.minute() * 60 + now.second()) as f32;
            let frac = (secs / 86400.0).clamp(0.0, 1.0);
            WidgetRenderText {
                id: "DayProgress".into(),
                primary: format!("{:.0}%", frac * 100.0),
                secondary: "Day".into(),
                progress_frac: Some(frac),
                desired_width: 74.0,
            }
        }
        "Stopwatch" => WidgetRenderText {
            id: "Stopwatch".into(),
            primary: ctx.stopwatch.formatted(),
            secondary: if ctx.stopwatch.running {
                "Running".into()
            } else {
                "Stopwatch".into()
            },
            progress_frac: None,
            desired_width: 86.0,
        },
        "Countdown" => WidgetRenderText {
            id: "Countdown".into(),
            primary: ctx.countdown.formatted(),
            secondary: if ctx.countdown.running {
                "Left".into()
            } else {
                "Timer".into()
            },
            progress_frac: Some(ctx.countdown.progress()),
            desired_width: 86.0,
        },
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
            primary: if ctx.top_procs.top_cpu_name.is_empty() {
                "CPU".into()
            } else {
                trunc_chars(ctx.top_procs.top_cpu_name.trim_end_matches(".exe"), 14)
            },
            secondary: format!("{:.1}% CPU", ctx.top_procs.top_cpu_percent),
            progress_frac: Some(ctx.top_procs.top_cpu_percent / 100.0),
            desired_width: 106.0,
        },
        "TopRam" => WidgetRenderText {
            id: "TopRam".into(),
            primary: if ctx.top_procs.top_ram_name.is_empty() {
                "RAM".into()
            } else {
                trunc_chars(ctx.top_procs.top_ram_name.trim_end_matches(".exe"), 14)
            },
            secondary: format!("{} MB", ctx.top_procs.top_ram_mb),
            progress_frac: None,
            desired_width: 104.0,
        },
        "Brightness" => WidgetRenderText {
            id: "Brightness".into(),
            primary: format!("☀ {}%", ctx.brightness_pct),
            secondary: "Display".into(),
            progress_frac: Some(ctx.brightness_pct as f32 / 100.0),
            desired_width: 82.0,
        },
        "NetSpeed" => WidgetRenderText {
            id: "NetSpeed".into(),
            primary: format!(
                "↓ {}",
                crate::hardware::stats::format_net_speed(ctx.hw.net_down_bps)
            ),
            secondary: format!(
                "↑ {}",
                crate::hardware::stats::format_net_speed(ctx.hw.net_up_bps)
            ),
            progress_frac: None,
            desired_width: 112.0,
        },
        "Battery" => {
            let pct = ctx.hw.battery_percent;
            let primary = pct.map(|p| format!("{p}%")).unwrap_or_else(|| "AC".into());
            let secondary = if ctx.hw.battery_charging {
                "Charging".into()
            } else if ctx.hw.energy_saver_active {
                "Saver".into()
            } else if pct.is_some() {
                "Battery".into()
            } else {
                "Plugged".into()
            };
            WidgetRenderText {
                id: "Battery".into(),
                primary,
                secondary,
                progress_frac: pct.map(|p| p as f32 / 100.0),
                desired_width: 78.0,
            }
        }
        "BluetoothBattery" => {
            let first = ctx.wireless.first();
            let primary = first
                .map(|d| format!("{}%", d.percent))
                .unwrap_or_else(|| "BT —".into());
            let secondary = first
                .map(|d| d.name.clone())
                .unwrap_or_else(|| "No device".into());
            WidgetRenderText {
                id: "BluetoothBattery".into(),
                primary,
                secondary,
                progress_frac: first.map(|d| d.percent as f32 / 100.0),
                desired_width: 98.0,
            }
        }
        "Storage" => {
            let first = ctx.hw.drives.first();
            let primary = first
                .map(|d| format!("{} {:.0}G", d.letter, d.free_gb))
                .unwrap_or_else(|| "Disk".into());
            let frac = first.map(|d| d.used_percent / 100.0);
            WidgetRenderText {
                id: "Storage".into(),
                primary,
                secondary: "Free".into(),
                progress_frac: frac,
                desired_width: 84.0,
            }
        }
        "UsbEject" => {
            let first = ctx.usb_drives.first();
            WidgetRenderText {
                id: "UsbEject".into(),
                primary: first
                    .map(|d| format!("⏏ {}", d.label))
                    .unwrap_or_else(|| "USB".into()),
                secondary: if first.is_some() {
                    "Eject".into()
                } else {
                    "None".into()
                },
                progress_frac: None,
                desired_width: 72.0,
            }
        }
        "OnScreenKeyboard" => WidgetRenderText {
            id: "OnScreenKeyboard".into(),
            primary: "⌨ OSK".into(),
            secondary: String::new(),
            progress_frac: None,
            desired_width: 64.0,
        },
        "Notifications" => WidgetRenderText {
            id: "Notifications".into(),
            primary: "🔔".into(),
            secondary: String::new(),
            progress_frac: None,
            desired_width: 44.0,
        },
        "Audio" => {
            let pct = (ctx.master_volume * 100.0).round() as i32;
            WidgetRenderText {
                id: "Audio".into(),
                primary: if ctx.master_muted {
                    "Muted".into()
                } else {
                    format!("{pct}%")
                },
                secondary: "Audio".into(),
                progress_frac: Some(if ctx.master_muted {
                    0.0
                } else {
                    ctx.master_volume
                }),
                desired_width: 76.0,
            }
        }
        "Microphone" => WidgetRenderText {
            id: "Microphone".into(),
            primary: if ctx.mic_muted {
                "Muted".into()
            } else {
                "On".into()
            },
            secondary: "Microphone".into(),
            progress_frac: None,
            desired_width: 78.0,
        },
        "QuickSettings" => WidgetRenderText {
            id: "QuickSettings".into(),
            primary: if ctx.night_light_on {
                "Night ON".into()
            } else {
                "Quick".into()
            },
            secondary: "Wi-Fi · BT".into(),
            progress_frac: None,
            desired_width: 92.0,
        },
        "NightLight" => WidgetRenderText {
            id: "NightLight".into(),
            primary: "Night light".into(),
            secondary: if ctx.night_light_on {
                "On".into()
            } else {
                "Off".into()
            },
            progress_frac: None,
            desired_width: 92.0,
        },
        "DoNotDisturb" => WidgetRenderText {
            id: "DoNotDisturb".into(),
            primary: if ctx.settings.focus_mode_enabled {
                "DND ON".into()
            } else {
                "DND".into()
            },
            secondary: "Focus".into(),
            progress_frac: None,
            desired_width: 72.0,
        },
        "KeyboardLayout" => WidgetRenderText {
            id: "KeyboardLayout".into(),
            primary: if ctx.hw.keyboard_layout.is_empty() {
                "ENG".into()
            } else {
                ctx.hw.keyboard_layout.clone()
            },
            secondary: String::new(),
            progress_frac: None,
            desired_width: 54.0,
        },
        "Focus" => WidgetRenderText {
            id: "Focus".into(),
            primary: ctx.focus.formatted(),
            secondary: ctx.focus.phase_label().into(),
            progress_frac: Some(ctx.focus.progress()),
            desired_width: 88.0,
        },
        "ScreenTime" => {
            let top = ctx.screen_time.top_apps(1);
            let sub = top
                .first()
                .map(|(app, _)| app.clone())
                .unwrap_or_else(|| "Today".into());
            WidgetRenderText {
                id: "ScreenTime".into(),
                primary: ctx.screen_time.formatted_total(),
                secondary: sub,
                progress_frac: None,
                desired_width: 92.0,
            }
        }
        "Todos" => {
            let done = ctx.todos.iter().filter(|t| t.done).count();
            let total = ctx.todos.len();
            let next_txt = ctx
                .todos
                .iter()
                .find(|t| !t.done)
                .map(|t| t.text.chars().take(14).collect())
                .unwrap_or_else(|| "All done".into());
            let frac = if total > 0 {
                Some(done as f32 / total as f32)
            } else {
                Some(0.0)
            };
            WidgetRenderText {
                id: "Todos".into(),
                primary: format!("{done}/{total} To-Do"),
                secondary: next_txt,
                progress_frac: frac,
                desired_width: 108.0,
            }
        }
        "Notes" => {
            let preview = ctx
                .notes
                .first()
                .map(|n| n.text.chars().take(15).collect())
                .unwrap_or_else(|| "Quick note".into());
            WidgetRenderText {
                id: "Notes".into(),
                primary: "Notes".into(),
                secondary: preview,
                progress_frac: None,
                desired_width: 102.0,
            }
        }
        "Calendar" => {
            let now_ep = Utc::now().timestamp();
            if let Some(ev) = next_upcoming_event(ctx.calendar_events, now_ep) {
                WidgetRenderText {
                    id: "Calendar".into(),
                    primary: ev.title.chars().take(14).collect(),
                    secondary: format_time_until(ev.start_epoch, now_ep),
                    progress_frac: None,
                    desired_width: 112.0,
                }
            } else {
                WidgetRenderText {
                    id: "Calendar".into(),
                    primary: "Calendar".into(),
                    secondary: "No events".into(),
                    progress_frac: None,
                    desired_width: 96.0,
                }
            }
        }
        "RecentFiles" => WidgetRenderText {
            id: "RecentFiles".into(),
            primary: "Recent".into(),
            secondary: "Files".into(),
            progress_frac: None,
            desired_width: 72.0,
        },
        "Crypto" => {
            let first = ctx.market.crypto.first();
            WidgetRenderText {
                id: "Crypto".into(),
                primary: first
                    .map(|c| format!("{} ${:.0}", c.symbol.trim_end_matches("USDT"), c.price))
                    .unwrap_or_else(|| "BTC —".into()),
                secondary: ctx
                    .market
                    .crypto
                    .get(1)
                    .map(|c| format!("{} ${:.0}", c.symbol.trim_end_matches("USDT"), c.price))
                    .unwrap_or_else(|| "Crypto".into()),
                progress_frac: None,
                desired_width: 106.0,
            }
        }
        "Currency" => WidgetRenderText {
            id: "Currency".into(),
            primary: format!(
                "{:.0} {}→{}",
                ctx.settings.currency_amount, ctx.settings.currency_from, ctx.settings.currency_to
            ),
            secondary: ctx
                .market
                .currency_rate
                .map(|r| format!("{:.2}", ctx.settings.currency_amount * r))
                .unwrap_or_else(|| "—".into()),
            progress_frac: None,
            desired_width: 98.0,
        },
        "GitHubActivity" => WidgetRenderText {
            id: "GitHubActivity".into(),
            primary: "GitHub".into(),
            secondary: if ctx.market.github_summary.is_empty() {
                "Connect user".into()
            } else {
                ctx.market.github_summary.clone()
            },
            progress_frac: None,
            desired_width: 106.0,
        },
        "ActiveWindow" => {
            let app = if ctx.active_window_app.is_empty() {
                "Desktop".to_string()
            } else {
                trunc_chars(ctx.active_window_app, 18)
            };
            let title = if ctx.active_window_title.is_empty() {
                "Workspace".to_string()
            } else {
                trunc_chars(ctx.active_window_title, 22)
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
            primary: "⏻ Power".into(),
            secondary: String::new(),
            progress_frac: None,
            desired_width: 74.0,
        },
        "Screenshot" => WidgetRenderText {
            id: "Screenshot".into(),
            primary: "Snip".into(),
            secondary: if compact {
                String::new()
            } else {
                "Capture".into()
            },
            progress_frac: None,
            desired_width: 78.0,
        },
        "ColorPicker" => WidgetRenderText {
            id: "ColorPicker".into(),
            primary: "#HEX".into(),
            secondary: if compact {
                String::new()
            } else {
                "Color".into()
            },
            progress_frac: None,
            desired_width: 78.0,
        },
        "PowerToys" => WidgetRenderText {
            id: "PowerToys".into(),
            primary: "PowerToys".into(),
            secondary: if compact {
                String::new()
            } else if crate::platform::powertoys::is_powertoys_installed() {
                "Hub".into()
            } else {
                "Install".into()
            },
            progress_frac: None,
            desired_width: 86.0,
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
            let secondary = if compact {
                String::new()
            } else if !ctx.custom_script.secondary.trim().is_empty() {
                trunc_chars(ctx.custom_script.secondary.trim(), 18)
            } else if ctx.settings.custom_script_command.trim().is_empty() {
                "Configure".into()
            } else {
                label
            };
            WidgetRenderText {
                id: "CustomScript".into(),
                primary,
                secondary,
                progress_frac: ctx.custom_script.progress,
                desired_width: 118.0,
            }
        }
        "ClipboardQuick" => {
            let clip = if ctx.clipboard_preview.is_empty() {
                "Clip: Empty".to_string()
            } else {
                trunc_chars(ctx.clipboard_preview, 15)
            };
            WidgetRenderText {
                id: "ClipboardQuick".into(),
                primary: clip,
                secondary: if compact {
                    String::new()
                } else {
                    "Win+V".into()
                },
                progress_frac: None,
                desired_width: 112.0,
            }
        }
        "AiLimits" => {
            let mut active: Vec<&AiQuotaInfo> =
                ctx.ai_quotas.iter().filter(|q| q.configured).collect();
            if active.is_empty() {
                active = ctx.ai_quotas.iter().take(2).collect();
            }
            let p0 = active
                .first()
                .map(|q| {
                    format!(
                        "{} {:.0}%",
                        q.provider.short_name(),
                        q.ring_percent(ctx.settings.ai_usage_ring)
                    )
                })
                .unwrap_or_else(|| "AI".into());
            let p1 = active
                .get(1)
                .map(|q| {
                    format!(
                        "{} {:.0}%",
                        q.provider.short_name(),
                        q.ring_percent(ctx.settings.ai_usage_ring)
                    )
                })
                .unwrap_or_else(|| "Limits".into());
            WidgetRenderText {
                id: "AiLimits".into(),
                primary: p0,
                secondary: p1,
                progress_frac: active
                    .first()
                    .map(|q| q.ring_percent(ctx.settings.ai_usage_ring) / 100.0),
                desired_width: 108.0,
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
            if let Some(q) = ctx
                .ai_quotas
                .iter()
                .find(|q| q.provider.widget_id().eq_ignore_ascii_case(other))
            {
                let pct = q.ring_percent(ctx.settings.ai_usage_ring);
                return WidgetRenderText {
                    id: other.to_string(),
                    primary: q.provider.short_name().to_string(),
                    secondary: if q.configured {
                        format!("{pct:.0}%")
                    } else {
                        "—".into()
                    },
                    progress_frac: Some(pct / 100.0),
                    desired_width: 82.0,
                };
            }
            let _ = AiProviderId::Claude;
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
