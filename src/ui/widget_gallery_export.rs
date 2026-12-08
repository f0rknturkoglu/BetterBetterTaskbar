use crate::config::{
    AppSettings, AppTheme, CustomWidgetConfig, ScriptMode, ScriptShell, TemperatureUnit,
};
use crate::hardware::bluetooth_devices::BtDevice;
use crate::hardware::brightness::MonitorBrightnessEntry;
use crate::hardware::market::{CryptoTicker, GitHubEventSummary, MarketSnapshot};
use crate::hardware::processes::TopProcessStats;
use crate::hardware::stats::{HardwareSnapshot, KeyboardLayoutEntry, StorageDriveInfo};
use crate::hardware::usb::RemovableDrive;
use crate::hardware::weather::{WeatherForecastDay, WeatherSnapshot};
use crate::hardware::wifi::WifiNetwork;
use crate::hardware::wireless_battery::{WirelessDeviceBattery, WirelessDeviceKind};
use crate::hardware::{AiProviderId, AiQuotaInfo};
use crate::media::audio::{AudioDeviceInfo, AudioSessionInfo, AudioSnapshot};
use crate::media::smtc::{MediaPlaybackState, MediaRepeatMode, MediaSessionInfo, MediaSnapshot};
use crate::media::visualizer::VisualizerSnapshot;
use crate::platform::powertoys;
use crate::platform::shell::RecentFileEntry;
use crate::productivity::calendar::CalendarEvent;
use crate::productivity::sunrise::today_solar_snapshot;
use crate::productivity::{NoteItem, ScreenTimeTracker, TodoItem};
use crate::theme::ThemeManager;
use crate::ui::dock_window::{render_widget_pair_png, render_widget_showcase_png};
use crate::ui::volume_flyout::render_volume_flyout_png;
use crate::ui::widget_popover::{render_popover_png, PopoverContent};
use crate::widgets::focus::{CountdownState, FocusPhase, FocusTimerState, StopwatchState};
use crate::widgets::{CustomScriptOutput, DayProgressSnapshot, WidgetDataContext, WIDGET_CATALOG};
use chrono::{Duration as ChronoDuration, Local};
use std::collections::HashMap;
use std::path::Path;

struct SampleData {
    hw: HardwareSnapshot,
    top_procs: TopProcessStats,
    usb_drives: Vec<RemovableDrive>,
    media: MediaSnapshot,
    visualizer: VisualizerSnapshot,
    weather: WeatherSnapshot,
    wireless: Vec<WirelessDeviceBattery>,
    bt_devices: Vec<BtDevice>,
    wifi_nets: Vec<WifiNetwork>,
    ai_quotas: Vec<AiQuotaInfo>,
    market: MarketSnapshot,
    audio: AudioSnapshot,
    focus: FocusTimerState,
    stopwatch: StopwatchState,
    countdown: CountdownState,
    screen_time: ScreenTimeTracker,
    todos: Vec<TodoItem>,
    notes: Vec<NoteItem>,
    calendar_events: Vec<CalendarEvent>,
    recent_files: Vec<RecentFileEntry>,
    custom_script: CustomScriptOutput,
    color_history: Vec<(String, u8, u8, u8)>,
    layouts: Vec<KeyboardLayoutEntry>,
    monitors_bright: Vec<MonitorBrightnessEntry>,
}

fn build_sample_data() -> SampleData {
    let hw = HardwareSnapshot {
        cpu_percent: 34.0,
        ram_percent: 61.0,
        ram_used_gb: 9.8,
        ram_total_gb: 16.0,
        gpu_percent: Some(46.0),
        gpu_temp_c: Some(61.0),
        gpu_available: true,
        net_down_bps: 14_200_000,
        net_up_bps: 2_800_000,
        // The app records history in KB/s; samples are written in MB/s for reading.
        net_down_history: [2.4f32, 3.8, 6.1, 11.5, 9.2, 14.2, 12.8, 13.4, 15.1, 14.2]
            .iter()
            .map(|mb| mb * 1024.0)
            .collect(),
        net_up_history: [0.4f32, 0.9, 1.2, 1.8, 2.1, 2.8, 2.2, 1.9, 2.5, 2.8]
            .iter()
            .map(|mb| mb * 1024.0)
            .collect(),
        net_session_rx: 4_820_000_000,
        net_session_tx: 640_000_000,
        battery_percent: Some(84),
        battery_charging: false,
        battery_ac_online: false,
        battery_life_secs: Some(15_600),
        energy_saver_active: false,
        keyboard_layout: "TUR".into(),
        drives: vec![
            StorageDriveInfo {
                letter: "C".into(),
                free_gb: 184.0,
                total_gb: 512.0,
                used_percent: 64.0,
                label: "Windows".into(),
                kind: "NVMe SSD".into(),
                model: "Samsung SSD 980 PRO".into(),
                fs: "NTFS".into(),
            },
            StorageDriveInfo {
                letter: "D".into(),
                free_gb: 612.0,
                total_gb: 1000.0,
                used_percent: 39.0,
                label: "Projects".into(),
                kind: "NVMe SSD".into(),
                model: "WD Black SN850X".into(),
                fs: "NTFS".into(),
            },
        ],
        cpu_history: vec![18.0, 24.0, 29.0, 38.0, 31.0, 35.0, 42.0, 36.0, 33.0, 34.0],
        ram_history: vec![56.0, 57.0, 58.0, 59.0, 60.0, 60.0, 61.0, 61.0, 61.0, 61.0],
        gpu_history: vec![22.0, 28.0, 34.0, 41.0, 48.0, 44.0, 45.0, 47.0, 46.0, 46.0],
    };

    let top_procs = TopProcessStats {
        top_cpu_name: "Code.exe".into(),
        top_cpu_percent: 16.4,
        top_ram_name: "chrome.exe".into(),
        top_ram_mb: 1840,
        top_cpu_list: vec![
            ("Code.exe".into(), 8140, 16.4),
            ("rust-analyzer.exe".into(), 12044, 11.2),
            ("chrome.exe".into(), 4312, 5.1),
            ("Spotify.exe".into(), 9912, 2.3),
            ("explorer.exe".into(), 3108, 1.1),
        ],
        top_ram_list: vec![
            ("chrome.exe".into(), 4312, 1840),
            ("Code.exe".into(), 8140, 1290),
            ("rust-analyzer.exe".into(), 12044, 980),
            ("Discord.exe".into(), 6520, 490),
            ("Spotify.exe".into(), 9912, 310),
        ],
    };

    let usb_drives = vec![RemovableDrive {
        letter: 'E',
        label: "VENTOY (E:)".into(),
        volume_name: "VENTOY".into(),
        free_gb: 24.5,
        total_gb: 64.0,
    }];

    let media_sessions = vec![MediaSessionInfo {
        id: "Spotify.exe".into(),
        player_name: "Spotify".into(),
        title: "Midnight Glass".into(),
        artist: "M83".into(),
        album: "Hurry Up, We're Dreaming".into(),
        status: MediaPlaybackState::Playing,
        is_shuffle: false,
        repeat_mode: MediaRepeatMode::None,
        can_play_pause: true,
        can_next: true,
        can_prev: true,
        can_seek: true,
        position_sec: 112.0,
        duration_sec: 243.0,
        thumbnail_rgba: None,
        dominant_accent: None,
    }];
    let media = MediaSnapshot {
        sessions: media_sessions,
        active_index: 0,
        pinned_session_id: None,
        next_up_track: None,
    };
    let visualizer = VisualizerSnapshot {
        bars: vec![0.28, 0.55, 0.82, 0.64, 0.92, 0.78, 0.51, 0.69, 0.44, 0.24],
        has_content: true,
    };

    let weather = WeatherSnapshot {
        city: "Istanbul".into(),
        temp_c: 19.0,
        apparent_c: 18.0,
        humidity: 58,
        wind_kph: 14.0,
        weather_code: 2,
        condition_label: "Partly Cloudy".into(),
        precip_chance_now: Some(12),
        forecast: vec![
            WeatherForecastDay {
                date: "2026-11-30".into(),
                temp_min_c: 13.0,
                temp_max_c: 20.0,
                weather_code: 2,
                precip_chance: Some(10),
            },
            WeatherForecastDay {
                date: "2026-12-01".into(),
                temp_min_c: 12.0,
                temp_max_c: 19.0,
                weather_code: 1,
                precip_chance: Some(5),
            },
            WeatherForecastDay {
                date: "2026-12-02".into(),
                temp_min_c: 11.0,
                temp_max_c: 16.0,
                weather_code: 61,
                precip_chance: Some(65),
            },
            WeatherForecastDay {
                date: "2026-12-03".into(),
                temp_min_c: 10.0,
                temp_max_c: 15.0,
                weather_code: 3,
                precip_chance: Some(25),
            },
            WeatherForecastDay {
                date: "2026-12-04".into(),
                temp_min_c: 13.0,
                temp_max_c: 18.0,
                weather_code: 0,
                precip_chance: Some(0),
            },
        ],
    };

    let wireless = vec![
        WirelessDeviceBattery {
            id: "bt:q30".into(),
            name: "soundcore Q30".into(),
            percent: 86,
            kind: WirelessDeviceKind::Headset,
            is_low: false,
        },
        WirelessDeviceBattery {
            id: "bt:mx".into(),
            name: "MX Master 3S".into(),
            percent: 72,
            kind: WirelessDeviceKind::Mouse,
            is_low: false,
        },
        WirelessDeviceBattery {
            id: "xi:pad".into(),
            name: "Xbox Controller".into(),
            percent: 18,
            kind: WirelessDeviceKind::Controller,
            is_low: true,
        },
    ];
    let bt_devices = vec![
        BtDevice::named("soundcore Q30", true),
        BtDevice::named("Sony WH-1000XM5", false),
        BtDevice::named("MX Master 3S", true),
    ];
    let wifi_nets = vec![
        WifiNetwork::preview("Fiber-5G", 94, true),
        WifiNetwork::preview("Studio-Guest", 68, false),
    ];

    // Mirrors what the app shows: real figures for providers that report them,
    // activity for the ones that do not.
    let quotas_raw = [
        (
            AiProviderId::Claude,
            true,
            42.0,
            68.0,
            "Resets in 2h 14m",
            "5h 42% (resets 16:20) · 7d 68% (resets in 3d 4h)",
        ),
        (
            AiProviderId::Gemini,
            true,
            51.0,
            51.0,
            "Resets in 3h 40m",
            "51% used · resets 17:46 · 20 models",
        ),
        (
            AiProviderId::ChatGpt,
            true,
            0.0,
            0.0,
            "312k tok · 5h",
            "Activity: 312k tokens in 5h · 2.1M in 7d",
        ),
        (
            AiProviderId::Antigravity,
            true,
            51.0,
            22.0,
            "Resets in 3h 40m",
            "Gemini 51% used · resets 17:46",
        ),
        (
            AiProviderId::Copilot,
            true,
            0.0,
            0.0,
            "Signed in",
            "Copilot does not report a quota locally",
        ),
        (
            AiProviderId::Cursor,
            true,
            0.0,
            0.0,
            "Signed in",
            "Cursor does not report a quota locally",
        ),
        (
            AiProviderId::DeepSeek,
            true,
            0.0,
            0.0,
            "$12.40 left",
            "Balance remaining",
        ),
        (
            AiProviderId::OpenRouter,
            true,
            35.0,
            35.0,
            "$8.75 / $25.00",
            "OpenRouter key spending limit",
        ),
        (
            AiProviderId::Codex,
            true,
            0.0,
            0.0,
            "540k tok · 5h",
            "Activity: 540k tokens in 5h · 3.8M in 7d",
        ),
        (
            AiProviderId::Grok,
            false,
            0.0,
            0.0,
            "—",
            "Add API key in Settings",
        ),
        (AiProviderId::Glm, false, 0.0, 0.0, "—", "Coding Plan idle"),
        (
            AiProviderId::OpenCode,
            true,
            0.0,
            0.0,
            "120k tok · 5h",
            "Activity: 120k tokens in 5h · 900k in 7d",
        ),
    ];
    let ai_quotas = quotas_raw
        .into_iter()
        .map(
            |(provider, configured, sess, week, reset, detail)| AiQuotaInfo {
                provider,
                // Only providers that report a real figure show a percentage in the app;
                // the gallery shows the others the same way (name + activity).
                exact: configured
                    && matches!(
                        provider,
                        AiProviderId::Claude
                            | AiProviderId::Gemini
                            | AiProviderId::Antigravity
                            | AiProviderId::OpenRouter
                    ),
                configured,
                session_used_pct: sess,
                weekly_used_pct: week,
                reset_countdown: reset.into(),
                detail_lines: vec![detail.into()],
            },
        )
        .collect();

    let market = MarketSnapshot {
        crypto: vec![
            CryptoTicker {
                symbol: "BTCUSDT".into(),
                price: 94_250.0,
                change_24h_pct: 3.42,
                high_24h: 95_120.0,
                low_24h: 90_840.0,
            },
            CryptoTicker {
                symbol: "ETHUSDT".into(),
                price: 3_420.0,
                change_24h_pct: -1.18,
                high_24h: 3_510.0,
                low_24h: 3_355.0,
            },
            CryptoTicker {
                symbol: "SOLUSDT".into(),
                price: 214.5,
                change_24h_pct: 5.75,
                high_24h: 219.0,
                low_24h: 201.4,
            },
        ],
        currency_rate: Some(34.85),
        currency_date: "2026-11-30".into(),
        github_summary: "14 events · 6 pushes".into(),
        github_push_count: 6,
        github_events: vec![
            GitHubEventSummary {
                kind: "PUSH".into(),
                repo: "f0rknturkoglu/BetterBetterTaskbar".into(),
                created_at: "Today 12:09".into(),
            },
            GitHubEventSummary {
                kind: "PR".into(),
                repo: "f0rknturkoglu/BetterBetterTaskbar".into(),
                created_at: "Yesterday".into(),
            },
            GitHubEventSummary {
                kind: "ISSUE".into(),
                repo: "f0rknturkoglu/BetterBetterTaskbar".into(),
                created_at: "2d ago".into(),
            },
        ],
        last_updated: "12:25".into(),
    };

    let audio = AudioSnapshot {
        master_volume: 0.68,
        master_muted: false,
        mic_muted: false,
        mic_volume: 0.85,
        default_output_name: "Headphones (soundcore Q30)".into(),
        default_input_name: "Studio USB Microphone".into(),
        output_devices: vec![
            AudioDeviceInfo {
                id: "dev:q30".into(),
                name: "Headphones (soundcore Q30)".into(),
                is_default: true,
                is_input: false,
            },
            AudioDeviceInfo {
                id: "dev:realtek".into(),
                name: "Speakers (Realtek Audio)".into(),
                is_default: false,
                is_input: false,
            },
        ],
        input_devices: Vec::new(),
        app_sessions: vec![
            AudioSessionInfo {
                pid: 9912,
                display_name: "Spotify".into(),
                exe_path: String::new(),
                volume: 0.82,
                muted: false,
                peak: 0.45,
                is_active: true,
            },
            AudioSessionInfo {
                pid: 4312,
                display_name: "Chrome".into(),
                exe_path: String::new(),
                volume: 0.60,
                muted: false,
                peak: 0.12,
                is_active: true,
            },
        ],
    };

    let focus = FocusTimerState {
        phase: FocusPhase::Work,
        running: true,
        remaining_sec: 18 * 60 + 24,
        total_sec: 25 * 60,
        session_index: 2,
        total_sessions: 4,
        work_minutes: 25,
        break_minutes: 5,
    };
    let stopwatch = StopwatchState {
        running: true,
        elapsed_sec: 142,
        laps: vec![41, 89, 142],
    };
    let countdown = CountdownState {
        running: true,
        total_sec: 600,
        remaining_sec: 274,
    };

    let temp_st = std::env::temp_dir().join("bt_gallery_screentime.json");
    let _ = std::fs::remove_file(&temp_st);
    let mut screen_time = ScreenTimeTracker::load_from(temp_st.clone());
    screen_time.record_tick("Code.exe", 9420);
    screen_time.record_tick("chrome.exe", 4680);
    screen_time.record_tick("WindowsTerminal.exe", 2340);
    screen_time.record_tick("Spotify.exe", 1120);
    screen_time.record_tick("explorer.exe", 640);
    let _ = std::fs::remove_file(&temp_st);

    let todos = vec![
        TodoItem {
            id: 1,
            text: "Ship widget marketplace page".into(),
            done: false,
        },
        TodoItem {
            id: 2,
            text: "Test Bluetooth & Mic mixer".into(),
            done: true,
        },
        TodoItem {
            id: 3,
            text: "Capture Direct2D 2x screens".into(),
            done: false,
        },
    ];
    let notes = vec![
        NoteItem {
            id: 1,
            text: "Alt+Space toggle for Flow Launcher users".into(),
            updated_at: "12:10".into(),
        },
        NoteItem {
            id: 2,
            text: "Always Awake persists across restarts".into(),
            updated_at: "11:45".into(),
        },
    ];
    let now_ts = Local::now().timestamp();
    let calendar_events = vec![
        CalendarEvent {
            title: "Design Sync · Direct2D".into(),
            start_epoch: now_ts + 25 * 60,
            end_epoch: now_ts + 55 * 60,
            source: "Work.ics".into(),
        },
        CalendarEvent {
            title: "Release v0.2 Review".into(),
            start_epoch: now_ts + 3 * 3600,
            end_epoch: now_ts + 4 * 3600,
            source: "Team.ics".into(),
        },
    ];
    let recent_files = vec![
        RecentFileEntry {
            name: "widgets.md".into(),
            path: "C:\\Users\\furka\\Desktop\\bettertaskbar\\widgets.md".into(),
            ext: "MD".into(),
            modified_label: "5m ago".into(),
        },
        RecentFileEntry {
            name: "widget_popover.rs".into(),
            path: "C:\\Users\\furka\\Desktop\\bettertaskbar\\src\\ui\\widget_popover.rs".into(),
            ext: "RS".into(),
            modified_label: "18m ago".into(),
        },
        RecentFileEntry {
            name: "Architecture-Notes.pdf".into(),
            path: "C:\\Users\\furka\\Documents\\Architecture-Notes.pdf".into(),
            ext: "PDF".into(),
            modified_label: "2h ago".into(),
        },
    ];
    let custom_script = CustomScriptOutput {
        primary: "Deploy OK".into(),
        secondary: "0 failed · 18ms".into(),
        progress: Some(0.84),
        tooltip: "Main pipeline healthy · 18ms latency".into(),
        state: Some("ok".into()),
        color_hex: Some("#10B981".into()),
        last_error: None,
    };
    let color_history = vec![
        ("#1D6B57".into(), 0x1D, 0x6B, 0x57),
        ("#60A5FA".into(), 0x60, 0xA5, 0xFA),
        ("#7FD3B8".into(), 0x7F, 0xD3, 0xB8),
        ("#F59E0B".into(), 0xF5, 0x9E, 0x0B),
    ];
    let layouts = vec![
        KeyboardLayoutEntry {
            hkl: 1,
            code: "TUR".into(),
            name: "Türkçe Q".into(),
            active: true,
        },
        KeyboardLayoutEntry {
            hkl: 2,
            code: "ENG".into(),
            name: "English (US)".into(),
            active: false,
        },
    ];
    let monitors_bright = vec![
        MonitorBrightnessEntry {
            id: "mon:0".into(),
            name: "LG UltraGear 27\"".into(),
            percent: 78,
            is_internal: false,
            hmon_raw: 0,
        },
        MonitorBrightnessEntry {
            id: "mon:1".into(),
            name: "Built-in Display".into(),
            percent: 64,
            is_internal: true,
            hmon_raw: 1,
        },
    ];

    SampleData {
        hw,
        top_procs,
        usb_drives,
        media,
        visualizer,
        weather,
        wireless,
        bt_devices,
        wifi_nets,
        ai_quotas,
        market,
        audio,
        focus,
        stopwatch,
        countdown,
        screen_time,
        todos,
        notes,
        calendar_events,
        recent_files,
        custom_script,
        color_history,
        layouts,
        monitors_bright,
    }
}

pub fn marketplace_samples() -> Vec<(&'static str, &'static str, &'static str, CustomScriptOutput)>
{
    vec![
        (
            "docker-count",
            "Docker Containers",
            "docker ps",
            CustomScriptOutput {
                primary: "Docker: 4".into(),
                secondary: "4 running".into(),
                progress: Some(0.55),
                tooltip: "postgres · redis · api · worker".into(),
                state: Some("ok".into()),
                color_hex: Some("#0EA5E9".into()),
                last_error: None,
            },
        ),
        (
            "github-prs",
            "GitHub Review PRs",
            "gh search prs",
            CustomScriptOutput {
                primary: "PRs: 3".into(),
                secondary: "2 review".into(),
                progress: Some(0.60),
                tooltip: "BetterBetterTaskbar #42, #44, #45".into(),
                state: Some("warn".into()),
                color_hex: Some("#F59E0B".into()),
                last_error: None,
            },
        ),
        (
            "gmail-unread",
            "Gmail Unread",
            "Gmail API",
            CustomScriptOutput {
                primary: "Mail: 5".into(),
                secondary: "Inbox unread".into(),
                progress: None,
                tooltip: "Unread messages in INBOX: 5".into(),
                state: Some("warn".into()),
                color_hex: Some("#EF4444".into()),
                last_error: None,
            },
        ),
        (
            "leetcode-daily",
            "LeetCode Daily",
            "leetcode.com/graphql",
            CustomScriptOutput {
                primary: "LC Daily".into(),
                secondary: "Med · Two Sum II".into(),
                progress: None,
                tooltip: "2026-11-30 - Two Sum II".into(),
                state: Some("ok".into()),
                color_hex: Some("#F59E0B".into()),
                last_error: None,
            },
        ),
        (
            "stripe-mrr",
            "Stripe Balance",
            "api.stripe.com",
            CustomScriptOutput {
                primary: "USD 4280".into(),
                secondary: "Stripe Balance".into(),
                progress: Some(0.76),
                tooltip: "Available: 4280 USD".into(),
                state: Some("ok".into()),
                color_hex: Some("#6366F1".into()),
                last_error: None,
            },
        ),
        (
            "vpn-ping",
            "VPN & Host Ping",
            "Test-Connection",
            CustomScriptOutput {
                primary: "Ping 18ms".into(),
                secondary: "1.1.1.1".into(),
                progress: Some(0.12),
                tooltip: "ICMP RTT to 1.1.1.1: 18 ms".into(),
                state: Some("ok".into()),
                color_hex: Some("#10B981".into()),
                last_error: None,
            },
        ),
        (
            "ollama-models",
            "Ollama Local LLMs",
            "ollama ps",
            CustomScriptOutput {
                primary: "Ollama: 2".into(),
                secondary: "qwen2.5 · 6.4G".into(),
                progress: Some(0.64),
                tooltip: "qwen2.5-coder:7b (VRAM 6.4 GB)".into(),
                state: Some("ok".into()),
                color_hex: Some("#8B5CF6".into()),
                last_error: None,
            },
        ),
        (
            "winget-updates",
            "WinGet Updates",
            "winget upgrade",
            CustomScriptOutput {
                primary: "WinGet: 4".into(),
                secondary: "updates ready".into(),
                progress: Some(0.40),
                tooltip: "Git, Rustup, PowerToys, Windows Terminal".into(),
                state: Some("warn".into()),
                color_hex: Some("#3B82F6".into()),
                last_error: None,
            },
        ),
        (
            "dev-ports",
            "Local Dev Ports",
            "netstat / TCP",
            CustomScriptOutput {
                primary: "Ports: 5".into(),
                secondary: ":3000 :5173 :8080".into(),
                progress: None,
                tooltip: "Listening dev ports: 3000, 5173, 8080, 5432, 6379".into(),
                state: Some("ok".into()),
                color_hex: Some("#06B6D4".into()),
                last_error: None,
            },
        ),
        (
            "disk-smart",
            "NVMe SMART Health",
            "Get-PhysicalDisk",
            CustomScriptOutput {
                primary: "NVMe 39°C".into(),
                secondary: "98% Health".into(),
                progress: Some(0.98),
                tooltip: "Samsung 980 PRO · Wear 2% · 39°C".into(),
                state: Some("ok".into()),
                color_hex: Some("#22C55E".into()),
                last_error: None,
            },
        ),
    ]
}

fn build_popover_list(d: &SampleData, s: &AppSettings) -> Vec<(&'static str, PopoverContent)> {
    let solar = today_solar_snapshot(s.sunrise_lat, s.sunrise_lon);
    let dp = DayProgressSnapshot::from_local(Local::now());
    let sc_formatted = d.screen_time.formatted_total();
    let sc_total = d.screen_time.today_total_secs();
    let sc_hourly = *d.screen_time.hourly_secs();
    let sc_top = d.screen_time.top_apps(6);

    vec![
        (
            "Clock",
            PopoverContent::Clock {
                world: s.world_clock_cities.clone(),
                h24: s.clock_24_hour,
            },
        ),
        (
            "SunriseSunset",
            PopoverContent::SunriseSunset {
                snap: solar,
                lat: s.sunrise_lat,
                lon: s.sunrise_lon,
            },
        ),
        (
            "Weather",
            PopoverContent::Weather {
                snap: Some(d.weather.clone()),
                unit: TemperatureUnit::Celsius,
            },
        ),
        ("DayProgress", PopoverContent::DayProgress { snap: dp }),
        (
            "Stopwatch",
            PopoverContent::Stopwatch {
                running: d.stopwatch.running,
                elapsed_sec: d.stopwatch.elapsed_sec,
                laps: d.stopwatch.laps.clone(),
            },
        ),
        (
            "Countdown",
            PopoverContent::Countdown {
                running: d.countdown.running,
                total_sec: d.countdown.total_sec,
                remaining_sec: d.countdown.remaining_sec,
            },
        ),
        ("SystemStats", PopoverContent::System { hw: d.hw.clone() }),
        (
            "TopCpu",
            PopoverContent::TopProcesses {
                mode_cpu: true,
                hw: d.hw.clone(),
                procs: d.top_procs.clone(),
            },
        ),
        (
            "TopRam",
            PopoverContent::TopProcesses {
                mode_cpu: false,
                hw: d.hw.clone(),
                procs: d.top_procs.clone(),
            },
        ),
        (
            "Brightness",
            PopoverContent::Brightness {
                percent: 78,
                monitors: d.monitors_bright.clone(),
                night_light_on: false,
            },
        ),
        ("NetSpeed", PopoverContent::NetSpeed { hw: d.hw.clone() }),
        ("Battery", PopoverContent::Battery { hw: d.hw.clone() }),
        (
            "BluetoothBattery",
            PopoverContent::BluetoothBattery {
                devices: d.wireless.clone(),
            },
        ),
        (
            "Storage",
            PopoverContent::Storage {
                drives: d.hw.drives.clone(),
            },
        ),
        (
            "UsbEject",
            PopoverContent::UsbEject {
                drives: d.usb_drives.clone(),
            },
        ),
        (
            "VirtualDesktops",
            PopoverContent::VirtualDesktops { index: 2, count: 4 },
        ),
        (
            "PowerMenu",
            PopoverContent::PowerMenu {
                battery_pct: Some(84),
                charging: false,
            },
        ),
        (
            "AiLimits",
            PopoverContent::AiLimits {
                quotas: d.ai_quotas.clone(),
                focused: Some(AiProviderId::Claude),
                ring_mode: s.ai_usage_ring,
                refreshing: false,
                last_updated: "12:25".into(),
                show_all: true,
            },
        ),
        (
            "QuickSettings",
            PopoverContent::QuickSettings {
                night_light_on: false,
                dnd_on: false,
                wifi_on: true,
                bt_on: true,
                brightness_pct: 78,
                master_volume: 0.68,
                master_muted: false,
                mic_muted: false,
                battery_pct: Some(84),
                battery_charging: false,
                wireless: d.wireless.clone(),
            },
        ),
        (
            "KeyboardLayout",
            PopoverContent::KeyboardLayout {
                layouts: d.layouts.clone(),
                active_code: "TUR".into(),
            },
        ),
        (
            "Focus",
            PopoverContent::Focus {
                running: d.focus.running,
                is_break: false,
                remaining_sec: d.focus.remaining_sec,
                total_sec: d.focus.total_sec,
                session_index: d.focus.session_index,
                total_sessions: d.focus.total_sessions,
                work_minutes: d.focus.work_minutes,
                break_minutes: d.focus.break_minutes,
            },
        ),
        (
            "ScreenTime",
            PopoverContent::ScreenTime {
                total_formatted: sc_formatted,
                total_secs: sc_total,
                hourly_secs: sc_hourly,
                top_apps: sc_top,
            },
        ),
        (
            "Todos",
            PopoverContent::Todos {
                items: d.todos.clone(),
            },
        ),
        (
            "Notes",
            PopoverContent::Notes {
                items: d.notes.clone(),
            },
        ),
        (
            "Calendar",
            PopoverContent::Calendar {
                events: d.calendar_events.clone(),
            },
        ),
        (
            "RecentFiles",
            PopoverContent::RecentFiles {
                files: d.recent_files.clone(),
            },
        ),
        (
            "ClipboardQuick",
            PopoverContent::Clipboard {
                preview: "cargo run -- --export-widget-screens docs/assets/widgets".into(),
                char_count: 58,
            },
        ),
        (
            "PowerToys",
            PopoverContent::PowerToys {
                installed: true,
                awake_on: true,
            },
        ),
        (
            "Crypto",
            PopoverContent::Crypto {
                tickers: d.market.crypto.clone(),
                last_updated: "12:25".into(),
            },
        ),
        (
            "Currency",
            PopoverContent::Currency {
                from: "USD".into(),
                to: "TRY".into(),
                amount: 100.0,
                rate: d.market.currency_rate,
                date: "2026-11-30".into(),
            },
        ),
        (
            "GitHubActivity",
            PopoverContent::GitHubActivity {
                username: "f0rknturkoglu".into(),
                summary: d.market.github_summary.clone(),
                push_count: d.market.github_push_count,
                events: d.market.github_events.clone(),
            },
        ),
        (
            "ColorPicker",
            PopoverContent::ColorPicker {
                history: d.color_history.clone(),
            },
        ),
        (
            "CustomScript",
            PopoverContent::CustomScript {
                label: "Deploy".into(),
                command: "pwsh -NoProfile -File deploy-status.ps1".into(),
                interval_secs: 30,
                output: d.custom_script.clone(),
            },
        ),
    ]
}

/// Exports real Direct2D widget tile pairs (Medium + Small), popover screens,
/// and marketplace custom script widget captures in both Dark and Light themes.
pub fn export_all_widget_screens(out_dir: &Path) -> Result<usize, String> {
    let data = build_sample_data();
    let prev_awake = powertoys::is_always_awake_enabled();
    powertoys::set_always_awake(true);

    let mut settings = AppSettings {
        language: "en-US".into(),
        github_username: "f0rknturkoglu".into(),
        currency_from: "USD".into(),
        currency_to: "TRY".into(),
        currency_amount: 100.0,
        custom_script_label: "Deploy".into(),
        custom_script_command: "pwsh -NoProfile -File deploy-status.ps1".into(),
        powertoys_always_awake: true,
        ical_urls: vec!["https://example.com/work.ics".into()],
        ..Default::default()
    };
    let next_ev = Local::now() + ChronoDuration::minutes(25);
    let _ = next_ev;

    let mut custom_outputs: HashMap<String, CustomScriptOutput> = HashMap::new();
    let mkt = marketplace_samples();
    for (slug, title, cmd, out) in &mkt {
        let id = format!("custom:{slug}");
        settings.custom_widgets.push(CustomWidgetConfig {
            id: id.clone(),
            title: (*title).into(),
            command: (*cmd).into(),
            shell: ScriptShell::PowerShell,
            mode: ScriptMode::Poll,
            interval_secs: 30,
            click_command: String::new(),
            right_click_command: String::new(),
            icon: String::new(),
            max_width: 190.0,
        });
        custom_outputs.insert(id, out.clone());
    }

    let ctx = WidgetDataContext {
        settings: &settings,
        hw: &data.hw,
        top_procs: &data.top_procs,
        brightness_pct: 78,
        usb_drives: &data.usb_drives,
        media: &data.media,
        visualizer: &data.visualizer,
        weather: Some(&data.weather),
        wireless: &data.wireless,
        ai_quotas: &data.ai_quotas,
        market: &data.market,
        master_volume: 0.68,
        master_muted: false,
        mic_muted: false,
        night_light_on: false,
        focus: &data.focus,
        stopwatch: &data.stopwatch,
        countdown: &data.countdown,
        screen_time: &data.screen_time,
        todos: &data.todos,
        notes: &data.notes,
        calendar_events: &data.calendar_events,
        active_window_title: "widget_gallery_export.rs — BBTaskbar",
        active_window_app: "Code",
        virtual_desktop_index: 2,
        virtual_desktop_count: 4,
        clipboard_preview: "#1D6B57",
        recent_files: &data.recent_files,
        audio_sessions: &data.audio.app_sessions,
        custom_script: &data.custom_script,
        custom_widget_outputs: &custom_outputs,
    };

    let scale = 2.0f32;
    let mut exported = 0usize;

    for (theme_name, app_theme) in [("dark", AppTheme::Dark), ("light", AppTheme::Light)] {
        let mut s_theme = settings.clone();
        s_theme.theme = app_theme;
        let tokens = ThemeManager::load_tokens(app_theme, None);

        // 1. All 55 built-in widgets (Medium + Small side by side)
        for desc in WIDGET_CATALOG {
            let p = out_dir
                .join("tiles")
                .join(format!("{}-{theme_name}.png", desc.id));
            render_widget_pair_png(&p, desc.id, &s_theme, &tokens, &ctx, scale)?;
            exported += 1;
        }

        // 2. Popovers (33) + Expanded Audio Flyout with BT & Mic (1) = 34
        for (pid, content) in build_popover_list(&data, &s_theme) {
            let p = out_dir
                .join("popovers")
                .join(format!("{pid}-{theme_name}.png"));
            render_popover_png(
                &p,
                pid,
                content,
                &s_theme,
                &tokens,
                data.wifi_nets.clone(),
                data.bt_devices.clone(),
                scale,
            )?;
            exported += 1;
        }
        let audio_p = out_dir
            .join("popovers")
            .join(format!("Audio-{theme_name}.png"));
        render_volume_flyout_png(
            &audio_p,
            data.audio.clone(),
            data.wireless.clone(),
            data.bt_devices.clone(),
            &s_theme,
            &tokens,
            scale,
        )?;
        exported += 1;

        // 3. 10 Marketplace custom script widgets rendered by real Direct2D CustomScript renderer
        for (slug, _, _, _) in &mkt {
            let cid = format!("custom:{slug}");
            let p = out_dir
                .join("marketplace")
                .join(format!("{slug}-{theme_name}.png"));
            render_widget_showcase_png(&p, &[cid], &s_theme, &tokens, &ctx, scale)?;
            exported += 1;
        }
    }

    powertoys::set_always_awake(prev_awake);
    Ok(exported)
}

fn sample_ctx<'a>(
    d: &'a SampleData,
    s: &'a AppSettings,
    outputs: &'a HashMap<String, CustomScriptOutput>,
    volume: f32,
    muted: bool,
) -> WidgetDataContext<'a> {
    WidgetDataContext {
        settings: s,
        hw: &d.hw,
        top_procs: &d.top_procs,
        brightness_pct: 78,
        usb_drives: &d.usb_drives,
        media: &d.media,
        visualizer: &d.visualizer,
        weather: Some(&d.weather),
        wireless: &d.wireless,
        ai_quotas: &d.ai_quotas,
        market: &d.market,
        master_volume: volume,
        master_muted: muted,
        mic_muted: false,
        night_light_on: false,
        focus: &d.focus,
        stopwatch: &d.stopwatch,
        countdown: &d.countdown,
        screen_time: &d.screen_time,
        todos: &d.todos,
        notes: &d.notes,
        calendar_events: &d.calendar_events,
        active_window_title: "",
        active_window_app: "",
        virtual_desktop_index: 1,
        virtual_desktop_count: 2,
        clipboard_preview: "",
        recent_files: &d.recent_files,
        audio_sessions: &d.audio.app_sessions,
        custom_script: &d.custom_script,
        custom_widget_outputs: outputs,
    }
}

/// Design QA sheet for the four first-run widgets (Media, Audio, Battery, Clock):
/// renders each one in the states a user actually meets day to day, plus the
/// default dock strip and the popovers they open. Read-only: touches no system state.
pub fn export_everyday_widget_states(out_dir: &Path) -> Result<usize, String> {
    use crate::config::ClockStyle;
    let mut data = build_sample_data();
    let outputs: HashMap<String, CustomScriptOutput> = HashMap::new();
    let base = AppSettings {
        language: "en-US".into(),
        ..Default::default()
    };
    let scale = 2.0f32;
    let mut n = 0usize;
    let everyday: Vec<String> = base.widgets.clone();

    for (theme_name, app_theme) in [("dark", AppTheme::Dark), ("light", AppTheme::Light)] {
        let mut s = base.clone();
        s.theme = app_theme;
        let tokens = ThemeManager::load_tokens(app_theme, None);
        let dir = out_dir.join(theme_name);
        let mut shot = |name: &str,
                        ids: &[String],
                        d: &SampleData,
                        s: &AppSettings,
                        vol: f32,
                        muted: bool|
         -> Result<(), String> {
            let ctx = sample_ctx(d, s, &outputs, vol, muted);
            let p = dir.join(format!("{name}.png"));
            if ids.len() == 1 {
                render_widget_pair_png(&p, &ids[0], s, &tokens, &ctx, scale)?;
            } else {
                render_widget_showcase_png(&p, ids, s, &tokens, &ctx, scale)?;
            }
            n += 1;
            Ok(())
        };
        let one = |id: &str| vec![id.to_string()];

        // The strip a new user sees.
        shot("00-default-strip", &everyday, &data, &s, 0.68, false)?;

        // Media
        shot("media-playing", &one("Media"), &data, &s, 0.68, false)?;
        data.media.sessions[0].status = MediaPlaybackState::Paused;
        // Paused within the hide grace period (what the user sees right after pausing).
        let mut sp = s.clone();
        sp.taskbar_widget_hide_when_paused = false;
        shot("media-paused", &one("Media"), &data, &sp, 0.68, false)?;
        data.media.sessions[0].status = MediaPlaybackState::Playing;
        data.media.sessions[0].dominant_accent =
            Some(crate::theme::ColorRgba::new(0.86, 0.32, 0.52, 1.0));
        shot("media-album-tint", &one("Media"), &data, &s, 0.68, false)?;
        data.media.sessions[0].dominant_accent =
            Some(crate::theme::ColorRgba::new(0.95, 0.88, 0.55, 1.0));
        shot("media-album-pale", &one("Media"), &data, &s, 0.68, false)?;
        data.media.sessions[0].dominant_accent = None;
        let orig_title = data.media.sessions[0].title.clone();
        data.media.sessions[0].title =
            "Outro (Extended Version) — Live at the Hollywood Bowl".into();
        shot("media-long-title", &one("Media"), &data, &s, 0.68, false)?;
        data.media.sessions[0].title = orig_title;

        // Audio
        shot("audio-68", &one("Audio"), &data, &s, 0.68, false)?;
        shot("audio-12", &one("Audio"), &data, &s, 0.12, false)?;
        shot("audio-muted", &one("Audio"), &data, &s, 0.68, true)?;
        let wl0 = data.wireless.clone();
        for d in data.wireless.iter_mut() {
            d.percent = 12;
            d.is_low = true;
        }
        shot("audio-bt-low", &one("Audio"), &data, &s, 0.68, false)?;
        data.wireless.clear();
        shot("audio-speakers", &one("Audio"), &data, &s, 0.68, false)?;
        data.wireless = wl0;

        // Battery
        let hw0 = data.hw.clone();
        shot(
            "battery-discharging",
            &one("Battery"),
            &data,
            &s,
            0.68,
            false,
        )?;
        data.hw.battery_charging = true;
        data.hw.battery_ac_online = true;
        data.hw.battery_percent = Some(46);
        data.hw.battery_life_secs = None;
        shot("battery-charging", &one("Battery"), &data, &s, 0.68, false)?;
        data.hw.battery_charging = false;
        data.hw.battery_percent = Some(100);
        shot(
            "battery-full-plugged",
            &one("Battery"),
            &data,
            &s,
            0.68,
            false,
        )?;
        data.hw = hw0.clone();
        data.hw.battery_percent = Some(34);
        data.hw.energy_saver_active = true;
        data.hw.battery_life_secs = Some(5_400);
        shot("battery-saver", &one("Battery"), &data, &s, 0.68, false)?;
        data.hw.energy_saver_active = false;
        data.hw.battery_percent = Some(17);
        data.hw.battery_life_secs = Some(2_100);
        shot("battery-low", &one("Battery"), &data, &s, 0.68, false)?;
        data.hw.battery_percent = Some(6);
        data.hw.battery_life_secs = Some(540);
        shot("battery-critical", &one("Battery"), &data, &s, 0.68, false)?;
        data.hw = hw0;

        // Clock
        shot("clock-standard", &one("Clock"), &data, &s, 0.68, false)?;
        let mut s12 = s.clone();
        s12.clock_24_hour = false;
        shot("clock-12h", &one("Clock"), &data, &s12, 0.68, false)?;
        let mut sa = s.clone();
        sa.clock_style = ClockStyle::AnalogMinimal;
        shot("clock-analog", &one("Clock"), &data, &sa, 0.68, false)?;
        let mut sf = s.clone();
        sf.clock_style = ClockStyle::Flip;
        shot("clock-flip", &one("Clock"), &data, &sf, 0.68, false)?;

        // Popovers / flyouts
        for (pid, content) in build_popover_list(&data, &s) {
            if pid == "Clock" || pid == "Battery" {
                render_popover_png(
                    &dir.join(format!("popover-{pid}.png")),
                    pid,
                    content,
                    &s,
                    &tokens,
                    data.wifi_nets.clone(),
                    data.bt_devices.clone(),
                    scale,
                )?;
                n += 1;
            }
        }
        render_volume_flyout_png(
            &dir.join("popover-Audio.png"),
            data.audio.clone(),
            data.wireless.clone(),
            data.bt_devices.clone(),
            &s,
            &tokens,
            scale,
        )?;
        n += 1;
    }
    Ok(n)
}

#[allow(clippy::too_many_arguments)]
fn render_state(
    dir: &Path,
    tokens: &crate::theme::ThemeTokens,
    name: &str,
    ids: &[&str],
    d: &SampleData,
    s: &AppSettings,
    tweak: &dyn Fn(&mut WidgetDataContext<'_>),
) -> Result<(), String> {
    let outputs: HashMap<String, CustomScriptOutput> = HashMap::new();
    let mut ctx = sample_ctx(d, s, &outputs, 0.68, false);
    tweak(&mut ctx);
    let ids: Vec<String> = ids.iter().map(|i| i.to_string()).collect();
    let p = dir.join(format!("{name}.png"));
    if ids.len() == 1 {
        render_widget_pair_png(&p, &ids[0], s, tokens, &ctx, 2.0)?;
    } else {
        render_widget_showcase_png(&p, &ids, s, tokens, &ctx, 2.0)?;
    }
    Ok(())
}

/// Widget ids reviewed in each design phase (see the phased widget revamp).
pub fn phase_widgets(phase: u32) -> &'static [&'static str] {
    match phase {
        1 => &[
            "Microphone",
            "Weather",
            "NetSpeed",
            "SystemStats",
            "BluetoothBattery",
        ],
        2 => &[
            "WorldClocks",
            "Calendar",
            "DayProgress",
            "SunriseSunset",
            "Focus",
        ],
        3 => &["Stopwatch", "Countdown", "Todos", "Notes", "ScreenTime"],
        4 => &[
            "QuickSettings",
            "NightLight",
            "DoNotDisturb",
            "Brightness",
            "KeyboardLayout",
        ],
        5 => &["TopCpu", "TopRam", "Storage", "UsbEject", "PowerMenu"],
        6 => &[
            "VirtualDesktops",
            "ActiveWindow",
            "RecentFiles",
            "ClipboardQuick",
            "Notifications",
        ],
        7 => &[
            "Screenshot",
            "ColorPicker",
            "PowerToys",
            "OnScreenKeyboard",
            "CustomScript",
        ],
        8 => &["Crypto", "Currency", "GitHubActivity", "AiLimits"],
        9 => &[
            "AiUsageClaude",
            "AiUsageChatGpt",
            "AiUsageGemini",
            "AiUsageGrok",
            "AiUsageGlm",
            "AiUsageCodex",
            "AiUsageAntigravity",
            "AiUsageOpenCode",
            "AiUsageCopilot",
            "AiUsageDeepSeek",
            "AiUsageOpenRouter",
            "AiUsageCursor",
        ],
        _ => &[],
    }
}

/// Design QA sheet for one revamp phase: every widget of the phase in the states
/// users meet (busy / idle / warning / empty), in both themes, plus its popover.
/// Read-only: touches no system state.
pub fn export_widget_phase(out_dir: &Path, phase: u32) -> Result<usize, String> {
    let ids = phase_widgets(phase);
    if ids.is_empty() {
        return Err(format!("unknown phase {phase}"));
    }
    let mut data = build_sample_data();
    let base = AppSettings {
        language: "en-US".into(),
        ..Default::default()
    };
    let mut n = 0usize;
    let none = |_: &mut WidgetDataContext<'_>| {};
    for (theme_name, app_theme) in [("dark", AppTheme::Dark), ("light", AppTheme::Light)] {
        let mut s = base.clone();
        s.theme = app_theme;
        let tokens = ThemeManager::load_tokens(app_theme, None);
        let dir = out_dir.join(theme_name);
        let mut shot = |name: &str,
                        ids: &[&str],
                        d: &SampleData,
                        s: &AppSettings,
                        tweak: &dyn Fn(&mut WidgetDataContext<'_>)|
         -> Result<(), String> {
            render_state(&dir, &tokens, name, ids, d, s, tweak)?;
            n += 1;
            Ok(())
        };
        shot("00-strip", ids, &data, &s, &none)?;
        if phase == 1 {
            shot("mic-live", &["Microphone"], &data, &s, &none)?;
            shot("mic-muted", &["Microphone"], &data, &s, &|c| {
                c.mic_muted = true
            })?;

            shot("weather-cloudy", &["Weather"], &data, &s, &none)?;
            let w0 = data.weather.clone();
            data.weather.weather_code = 63;
            data.weather.condition_label = "Moderate rain".into();
            data.weather.temp_c = 9.0;
            data.weather.precip_chance_now = Some(85);
            shot("weather-rain", &["Weather"], &data, &s, &none)?;
            data.weather.weather_code = 0;
            data.weather.condition_label = "Clear sky".into();
            data.weather.temp_c = -4.0;
            data.weather.precip_chance_now = Some(0);
            shot("weather-clear-cold", &["Weather"], &data, &s, &none)?;
            data.weather = w0;
            shot("weather-nodata", &["Weather"], &data, &s, &|c| {
                c.weather = None
            })?;

            shot("net-busy", &["NetSpeed"], &data, &s, &none)?;
            let hw0 = data.hw.clone();
            data.hw.net_down_bps = 0;
            data.hw.net_up_bps = 0;
            data.hw.net_down_history = vec![0.0; 10];
            data.hw.net_up_history = vec![0.0; 10];
            shot("net-idle", &["NetSpeed"], &data, &s, &none)?;
            data.hw.net_down_bps = 640;
            data.hw.net_up_bps = 48_000_000;
            shot("net-upload", &["NetSpeed"], &data, &s, &none)?;
            data.hw = hw0.clone();

            shot("stats-normal", &["SystemStats"], &data, &s, &none)?;
            data.hw.cpu_percent = 96.0;
            data.hw.ram_percent = 91.0;
            data.hw.gpu_percent = Some(99.0);
            data.hw.gpu_temp_c = Some(88.0);
            shot("stats-hot", &["SystemStats"], &data, &s, &none)?;
            data.hw = hw0.clone();
            data.hw.gpu_percent = None;
            data.hw.gpu_temp_c = None;
            data.hw.gpu_available = false;
            shot("stats-nogpu", &["SystemStats"], &data, &s, &none)?;
            data.hw = hw0;

            shot("bt-three", &["BluetoothBattery"], &data, &s, &none)?;
            let wl0 = data.wireless.clone();
            data.wireless.truncate(1);
            shot("bt-one", &["BluetoothBattery"], &data, &s, &none)?;
            data.wireless[0].percent = 9;
            data.wireless[0].is_low = true;
            shot("bt-one-low", &["BluetoothBattery"], &data, &s, &none)?;
            data.wireless.clear();
            shot("bt-none", &["BluetoothBattery"], &data, &s, &none)?;
            data.wireless = wl0;
        }
        if phase == 2 {
            shot("world-three", &["WorldClocks"], &data, &s, &none)?;
            let mut s1 = s.clone();
            s1.world_clock_cities.truncate(1);
            shot("world-one", &["WorldClocks"], &data, &s1, &none)?;
            let mut s0 = s.clone();
            s0.world_clock_cities.clear();
            shot("world-none", &["WorldClocks"], &data, &s0, &none)?;

            shot("cal-soon", &["Calendar"], &data, &s, &none)?;
            let ev0 = data.calendar_events.clone();
            let now_ts = Local::now().timestamp();
            data.calendar_events[0].start_epoch = now_ts - 10 * 60;
            data.calendar_events[0].end_epoch = now_ts + 20 * 60;
            shot("cal-now", &["Calendar"], &data, &s, &none)?;
            data.calendar_events[0].start_epoch = now_ts + 26 * 3600;
            data.calendar_events[0].end_epoch = now_ts + 27 * 3600;
            data.calendar_events.truncate(1);
            shot("cal-tomorrow", &["Calendar"], &data, &s, &none)?;
            data.calendar_events.clear();
            shot("cal-empty", &["Calendar"], &data, &s, &none)?;
            data.calendar_events = ev0;

            shot("day-progress", &["DayProgress"], &data, &s, &none)?;

            shot("sun-istanbul", &["SunriseSunset"], &data, &s, &none)?;
            let mut sp = s.clone();
            sp.sunrise_lat = 78.22;
            sp.sunrise_lon = 15.65;
            shot("sun-polar-night", &["SunriseSunset"], &data, &sp, &none)?;
            if let Some((_, c)) = build_popover_list(&data, &sp)
                .into_iter()
                .find(|(pid, _)| *pid == "SunriseSunset")
            {
                render_popover_png(
                    &dir.join("popover-SunriseSunset-polar.png"),
                    "SunriseSunset",
                    c,
                    &sp,
                    &tokens,
                    Vec::new(),
                    Vec::new(),
                    2.0,
                )?;
            }

            shot("focus-running", &["Focus"], &data, &s, &none)?;
            let f0 = data.focus.clone();
            data.focus.running = false;
            shot("focus-paused", &["Focus"], &data, &s, &none)?;
            data.focus.phase = FocusPhase::Break;
            data.focus.running = true;
            data.focus.total_sec = 5 * 60;
            data.focus.remaining_sec = 3 * 60 + 12;
            shot("focus-break", &["Focus"], &data, &s, &none)?;
            data.focus = FocusTimerState::new(25, 5, 4);
            shot("focus-idle", &["Focus"], &data, &s, &none)?;
            data.focus = f0;
        }
        if phase == 3 {
            shot("sw-running", &["Stopwatch"], &data, &s, &none)?;
            let sw0 = data.stopwatch.clone();
            data.stopwatch.running = false;
            shot("sw-paused", &["Stopwatch"], &data, &s, &none)?;
            data.stopwatch.running = true;
            data.stopwatch.elapsed_sec = 3600 + 5 * 60 + 12;
            shot("sw-long", &["Stopwatch"], &data, &s, &none)?;
            data.stopwatch = StopwatchState::default();
            shot("sw-idle", &["Stopwatch"], &data, &s, &none)?;
            data.stopwatch = sw0;

            shot("cd-running", &["Countdown"], &data, &s, &none)?;
            let cd0 = data.countdown.clone();
            data.countdown.running = false;
            shot("cd-paused", &["Countdown"], &data, &s, &none)?;
            data.countdown.remaining_sec = 0;
            shot("cd-finished", &["Countdown"], &data, &s, &none)?;
            data.countdown = CountdownState::default();
            shot("cd-idle", &["Countdown"], &data, &s, &none)?;
            data.countdown = cd0;

            shot("todo-some", &["Todos"], &data, &s, &none)?;
            let td0 = data.todos.clone();
            for t in data.todos.iter_mut() {
                t.done = true;
            }
            shot("todo-alldone", &["Todos"], &data, &s, &none)?;
            data.todos = vec![crate::productivity::TodoItem {
                id: 9,
                text: "Reply to the landlord about the heating repair before Friday".into(),
                done: false,
            }];
            shot("todo-long", &["Todos"], &data, &s, &none)?;
            data.todos.clear();
            shot("todo-empty", &["Todos"], &data, &s, &none)?;
            data.todos = td0;

            shot("notes-two", &["Notes"], &data, &s, &none)?;
            let nt0 = data.notes.clone();
            data.notes.clear();
            shot("notes-empty", &["Notes"], &data, &s, &none)?;
            data.notes = nt0;

            shot("screen-day", &["ScreenTime"], &data, &s, &none)?;
            let tmp = std::env::temp_dir().join("bt_phase3_empty_st.json");
            let _ = std::fs::remove_file(&tmp);
            let st0 = std::mem::replace(
                &mut data.screen_time,
                ScreenTimeTracker::load_from(tmp.clone()),
            );
            let _ = std::fs::remove_file(&tmp);
            shot("screen-empty", &["ScreenTime"], &data, &s, &none)?;
            data.screen_time = st0;
        }
        if phase == 4 {
            let mut son = s.clone();
            son.focus_mode_enabled = true;
            shot("qs-default", &["QuickSettings"], &data, &s, &none)?;
            shot("qs-night-dnd", &["QuickSettings"], &data, &son, &|c| {
                c.night_light_on = true
            })?;
            shot("qs-muted", &["QuickSettings"], &data, &s, &|c| {
                c.master_muted = true
            })?;

            shot("night-off", &["NightLight"], &data, &s, &none)?;
            shot("night-on", &["NightLight"], &data, &s, &|c| {
                c.night_light_on = true
            })?;

            shot("dnd-off", &["DoNotDisturb"], &data, &s, &none)?;
            shot("dnd-on", &["DoNotDisturb"], &data, &son, &none)?;

            shot("bright-78", &["Brightness"], &data, &s, &none)?;
            shot("bright-15", &["Brightness"], &data, &s, &|c| {
                c.brightness_pct = 15
            })?;
            shot("bright-100", &["Brightness"], &data, &s, &|c| {
                c.brightness_pct = 100
            })?;

            shot("kbd-tur", &["KeyboardLayout"], &data, &s, &none)?;
            let hw0 = data.hw.clone();
            data.hw.keyboard_layout = "ENG".into();
            shot("kbd-eng", &["KeyboardLayout"], &data, &s, &none)?;
            data.hw.keyboard_layout = String::new();
            shot("kbd-unknown", &["KeyboardLayout"], &data, &s, &none)?;
            data.hw = hw0;
        }
        if phase == 5 {
            shot("cpu-normal", &["TopCpu"], &data, &s, &none)?;
            let tp0 = data.top_procs.clone();
            let hw0 = data.hw.clone();
            data.top_procs.top_cpu_name = "rust-analyzer.exe".into();
            data.top_procs.top_cpu_percent = 87.0;
            data.hw.cpu_percent = 94.0;
            shot("cpu-heavy", &["TopCpu"], &data, &s, &none)?;
            data.top_procs.top_cpu_name = String::new();
            data.top_procs.top_cpu_percent = 0.0;
            data.hw.cpu_percent = 2.0;
            shot("cpu-idle", &["TopCpu"], &data, &s, &none)?;
            data.top_procs = tp0.clone();
            data.hw = hw0.clone();

            shot("ram-normal", &["TopRam"], &data, &s, &none)?;
            data.top_procs.top_ram_mb = 6900;
            data.hw.ram_percent = 92.0;
            shot("ram-heavy", &["TopRam"], &data, &s, &none)?;
            data.top_procs.top_ram_name = String::new();
            shot("ram-empty", &["TopRam"], &data, &s, &none)?;
            data.top_procs = tp0;
            data.hw = hw0.clone();

            shot("disk-two", &["Storage"], &data, &s, &none)?;
            data.hw.drives.truncate(1);
            shot("disk-one", &["Storage"], &data, &s, &none)?;
            data.hw.drives[0].free_gb = 12.0;
            data.hw.drives[0].used_percent = 97.6;
            shot("disk-full", &["Storage"], &data, &s, &none)?;
            data.hw = hw0;

            shot("usb-one", &["UsbEject"], &data, &s, &none)?;
            let usb0 = data.usb_drives.clone();
            data.usb_drives.push(RemovableDrive {
                letter: 'F',
                label: "SANDISK (F:)".into(),
                volume_name: "SANDISK".into(),
                free_gb: 3.1,
                total_gb: 32.0,
            });
            shot("usb-two", &["UsbEject"], &data, &s, &none)?;
            data.usb_drives.clear();
            shot("usb-none", &["UsbEject"], &data, &s, &none)?;
            data.usb_drives = usb0;

            shot("power", &["PowerMenu"], &data, &s, &none)?;
        }
        if phase == 6 {
            shot("vd-two-of-four", &["VirtualDesktops"], &data, &s, &|c| {
                c.virtual_desktop_index = 2;
                c.virtual_desktop_count = 4;
            })?;
            shot("vd-single", &["VirtualDesktops"], &data, &s, &|c| {
                c.virtual_desktop_index = 1;
                c.virtual_desktop_count = 1;
            })?;

            shot("aw-code", &["ActiveWindow"], &data, &s, &|c| {
                c.active_window_app = "Code";
                c.active_window_title =
                    "widget_gallery_export.rs — bettertaskbar — Visual Studio Code";
            })?;
            shot("aw-desktop", &["ActiveWindow"], &data, &s, &|c| {
                c.active_window_app = "";
                c.active_window_title = "";
            })?;

            shot("recent", &["RecentFiles"], &data, &s, &none)?;

            shot("clip-text", &["ClipboardQuick"], &data, &s, &|c| {
                c.clipboard_preview = "cargo test --test widgets_tests";
            })?;
            shot("clip-empty", &["ClipboardQuick"], &data, &s, &|c| {
                c.clipboard_preview = ""
            })?;

            shot("notif", &["Notifications"], &data, &s, &none)?;
            let mut son = s.clone();
            son.focus_mode_enabled = true;
            shot("notif-dnd", &["Notifications"], &data, &son, &none)?;
        }
        if phase == 7 {
            shot("snip", &["Screenshot"], &data, &s, &none)?;
            shot("color-copied", &["ColorPicker"], &data, &s, &|c| {
                c.clipboard_preview = "#1D6B57"
            })?;
            shot("color-none", &["ColorPicker"], &data, &s, &|c| {
                c.clipboard_preview = "hello"
            })?;
            shot("powertoys", &["PowerToys"], &data, &s, &none)?;
            shot("osk", &["OnScreenKeyboard"], &data, &s, &none)?;

            let mut sc = s.clone();
            sc.custom_script_label = "Deploy".into();
            sc.custom_script_command = "pwsh -File deploy-status.ps1".into();
            shot("script-ok", &["CustomScript"], &data, &sc, &none)?;
            let cs0 = data.custom_script.clone();
            data.custom_script.last_error = Some("exit code 1: deploy-status.ps1 not found".into());
            data.custom_script.primary = String::new();
            data.custom_script.secondary = String::new();
            shot("script-error", &["CustomScript"], &data, &sc, &none)?;
            {
                if let Some((_, c)) = build_popover_list(&data, &sc)
                    .into_iter()
                    .find(|(pid, _)| *pid == "CustomScript")
                {
                    render_popover_png(
                        &dir.join("popover-CustomScript-error.png"),
                        "CustomScript",
                        c,
                        &sc,
                        &tokens,
                        Vec::new(),
                        Vec::new(),
                        2.0,
                    )?;
                }
            }
            data.custom_script = CustomScriptOutput::default();
            let mut s0 = s.clone();
            s0.custom_script_label = String::new();
            s0.custom_script_command = String::new();
            shot("script-unset", &["CustomScript"], &data, &s0, &none)?;
            data.custom_script = cs0;
        }
        if phase == 8 {
            let mut sg = s.clone();
            sg.github_username = "f0rknturkoglu".into();
            sg.currency_from = "USD".into();
            sg.currency_to = "TRY".into();
            sg.currency_amount = 100.0;
            shot("crypto-btc-up", &["Crypto"], &data, &sg, &none)?;
            let m0 = data.market.clone();
            data.market.crypto.remove(0);
            shot("crypto-eth-down", &["Crypto"], &data, &sg, &none)?;
            data.market.crypto.clear();
            shot("crypto-nodata", &["Crypto"], &data, &sg, &none)?;
            data.market = m0.clone();

            shot("fx", &["Currency"], &data, &sg, &none)?;
            data.market.currency_rate = None;
            shot("fx-nodata", &["Currency"], &data, &sg, &none)?;
            data.market = m0.clone();

            shot("gh", &["GitHubActivity"], &data, &sg, &none)?;
            shot("gh-unset", &["GitHubActivity"], &data, &s, &none)?;

            shot("ai-limits", &["AiLimits"], &data, &sg, &none)?;
            let q0 = data.ai_quotas.clone();
            for q in data.ai_quotas.iter_mut() {
                q.configured = false;
            }
            shot("ai-limits-none", &["AiLimits"], &data, &sg, &none)?;
            data.ai_quotas = q0;
            data.market = m0;
        }
        if phase == 9 {
            for id in ids {
                shot(&format!("tile-{id}"), &[id], &data, &s, &none)?;
            }
            // The three providers this machine really has, with live quota data.
            let live = crate::hardware::AiUsageService::query_all(s.antigravity_groups);
            let sample = std::mem::replace(&mut data.ai_quotas, live);
            let real = ["AiUsageClaude", "AiUsageGemini", "AiUsageAntigravity"];
            shot("live-00-strip", &real, &data, &s, &none)?;
            for id in real {
                shot(&format!("live-{id}"), &[id], &data, &s, &none)?;
            }
            shot("live-AiLimits", &["AiLimits"], &data, &s, &none)?;
            for focus in [
                AiProviderId::Claude,
                AiProviderId::Gemini,
                AiProviderId::Antigravity,
            ] {
                render_popover_png(
                    &dir.join(format!("live-popover-{}.png", focus.short_name())),
                    "AiLimits",
                    PopoverContent::AiLimits {
                        quotas: data.ai_quotas.clone(),
                        focused: Some(focus),
                        ring_mode: s.ai_usage_ring,
                        refreshing: false,
                        last_updated: Local::now().format("%H:%M").to_string(),
                        show_all: false,
                    },
                    &s,
                    &tokens,
                    Vec::new(),
                    Vec::new(),
                    2.0,
                )?;
                n += 1;
            }
            data.ai_quotas = sample;
        }
        for (pid, content) in build_popover_list(&data, &s) {
            if ids.contains(&pid) {
                render_popover_png(
                    &dir.join(format!("popover-{pid}.png")),
                    pid,
                    content,
                    &s,
                    &tokens,
                    data.wifi_nets.clone(),
                    data.bt_devices.clone(),
                    2.0,
                )?;
                n += 1;
            }
        }
    }
    Ok(n)
}

/// Design QA sheet for the top bar: the default bar plus every built-in widget in
/// its compact top-bar form (a few per bar, cropped to the widget area), dark and
/// light, over a mid-tone backdrop. Read-only: touches no system state.
pub fn export_top_bar_widgets(out_dir: &Path) -> Result<usize, String> {
    use crate::ui::dock_window::render_top_bar_image;
    let data = build_sample_data();
    let outputs: HashMap<String, CustomScriptOutput> = HashMap::new();
    let scale = 2.0f32;
    let width = 1500.0f32;
    let mut n = 0usize;
    for (theme_name, app_theme, bg) in [
        ("dark", AppTheme::Dark, image::Rgba([38u8, 46, 58, 255])),
        (
            "light",
            AppTheme::Light,
            image::Rgba([200u8, 210, 222, 255]),
        ),
    ] {
        let tokens = ThemeManager::load_tokens(app_theme, None);
        let mut s = AppSettings {
            language: "en-US".into(),
            ..Default::default()
        };
        s.theme = app_theme;
        s.top_bar.enabled = true;
        let mut ctx = sample_ctx(&data, &s, &outputs, 0.68, false);
        ctx.active_window_app = "Code";
        ctx.active_window_title = "paint.rs — BBTaskbar";
        let dir = out_dir.join(theme_name);
        let save =
            |img: image::RgbaImage, name: &str, crop_from: Option<f32>| -> Result<(), String> {
                let x0 = crop_from
                    .map_or(0, |f| (f * scale) as u32)
                    .min(img.width().saturating_sub(1));
                let img = image::imageops::crop_imm(&img, x0, 0, img.width() - x0, img.height())
                    .to_image();
                let mut canvas = image::RgbaImage::from_pixel(img.width(), img.height(), bg);
                image::imageops::overlay(&mut canvas, &img, 0, 0);
                let _ = std::fs::create_dir_all(&dir);
                canvas
                    .save(dir.join(format!("{name}.png")))
                    .map_err(|e| format!("PNG save: {e}"))
            };
        save(
            render_top_bar_image(&s, &tokens, &ctx, width, scale)?,
            "00-default",
            None,
        )?;
        n += 1;
        // Responsive: a crowded bar at shrinking widths (tight forms, then hidden widgets).
        let mut busy = s.clone();
        busy.top_bar.widgets = [
            "Weather",
            "WorldClocks",
            "Media",
            "NetSpeed",
            "SystemStats",
            "TopCpu",
            "Battery",
            "AiLimits",
            "AiUsageClaude",
            "VirtualDesktops",
            "KeyboardLayout",
            "Calendar",
            "Clock",
        ]
        .iter()
        .map(|w| w.to_string())
        .collect();
        let busy_ctx = WidgetDataContext {
            settings: &busy,
            ..ctx
        };
        for w in [1920.0f32, 1440.0, 1100.0, 820.0] {
            let img = render_top_bar_image(&busy, &tokens, &busy_ctx, w, scale)?;
            save(img, &format!("r-{}", w as u32), None)?;
            n += 1;
        }
        let ids: Vec<&str> = WIDGET_CATALOG.iter().map(|d| d.id).collect();
        for (i, chunk) in ids.chunks(5).enumerate() {
            let mut sc = s.clone();
            sc.top_bar.widgets = chunk.iter().map(|w| w.to_string()).collect();
            sc.top_bar.show_tray = false;
            sc.top_bar.show_quick_settings = false;
            sc.top_bar.show_search = false;
            let ctx2 = WidgetDataContext {
                settings: &sc,
                ..ctx
            };
            let img = render_top_bar_image(&sc, &tokens, &ctx2, width, scale)?;
            save(
                img,
                &format!("{:02}-{}", i + 1, chunk.join("-")),
                Some(width * 0.4),
            )?;
            n += 1;
        }
    }
    Ok(n)
}

/// Design QA sheet for the dock itself: every edge, layout and size, the pure-white
/// pack, a fixed narrow width that overflows, and the vertical docks, each composed
/// over a backdrop. Read-only: touches no system state.
pub fn export_dock_qa(out_dir: &Path) -> Result<usize, String> {
    use crate::config::{DockEdge, DockLayout, DockSize, DockWidthMode};
    use crate::ui::dock_window::render_dock_image;
    let data = build_sample_data();
    let outputs: HashMap<String, CustomScriptOutput> = HashMap::new();
    let scale = 1.5f32;
    let pins: Vec<String> = [
        r"C:\Windows\explorer.exe",
        r"C:\Windows\System32\notepad.exe",
        r"C:\Windows\System32\cmd.exe",
        r"C:\Windows\System32\mspaint.exe",
        r"C:\Windows\regedit.exe",
    ]
    .iter()
    .map(|p| p.to_string())
    .collect();
    let widgets: Vec<String> = [
        "Media",
        "Weather",
        "SystemStats",
        "NetSpeed",
        "Battery",
        "Audio",
        "Clock",
    ]
    .iter()
    .map(|w| w.to_string())
    .collect();
    let mut n = 0usize;
    type Tweak = fn(&mut AppSettings);
    let cases: Vec<(&str, Tweak)> = vec![
        ("bottom-floating", |_| {}),
        ("bottom-fullwidth", |s| s.layout = DockLayout::FullWidth),
        ("bottom-split", |s| s.layout = DockLayout::Split),
        ("bottom-large", |s| s.size = DockSize::Large),
        ("bottom-medium", |s| s.size = DockSize::Medium),
        ("bottom-narrow-pixels", |s| {
            s.dock_width_mode = DockWidthMode::Pixels;
            s.dock_width_pixels = 640;
        }),
        ("pure-white", |s| s.theme_pack = Some("pure-white".into())),
        ("pure-white-fullwidth", |s| {
            s.theme_pack = Some("pure-white".into());
            s.layout = DockLayout::FullWidth;
        }),
        ("left-floating", |s| s.edge = DockEdge::Left),
        ("left-fullwidth", |s| {
            s.edge = DockEdge::Left;
            s.layout = DockLayout::FullWidth;
        }),
        ("left-split", |s| {
            s.edge = DockEdge::Left;
            s.layout = DockLayout::Split;
        }),
        ("left-large", |s| {
            s.edge = DockEdge::Left;
            s.size = DockSize::Large;
        }),
        ("right-floating", |s| s.edge = DockEdge::Right),
        ("right-fullwidth", |s| {
            s.edge = DockEdge::Right;
            s.layout = DockLayout::FullWidth;
        }),
        ("right-split", |s| {
            s.edge = DockEdge::Right;
            s.layout = DockLayout::Split;
        }),
        ("top-floating", |s| s.edge = DockEdge::Top),
        ("left-fullwidth-topbar", |s| {
            s.edge = DockEdge::Left;
            s.layout = DockLayout::FullWidth;
            s.top_bar.enabled = true;
        }),
    ];
    for (theme_name, app_theme, bg) in [
        ("dark", AppTheme::Dark, image::Rgba([52u8, 70, 92, 255])),
        (
            "light",
            AppTheme::Light,
            image::Rgba([170u8, 190, 210, 255]),
        ),
    ] {
        for (name, tweak) in &cases {
            let mut s = AppSettings {
                language: "en-US".into(),
                ..Default::default()
            };
            s.theme = app_theme;
            s.pin_order = pins.clone();
            s.widgets = widgets.clone();
            tweak(&mut s);
            let tokens = ThemeManager::load_tokens(app_theme, s.theme_pack.as_deref());
            let ctx = sample_ctx(&data, &s, &outputs, 0.68, false);
            let img = render_dock_image(&s, &tokens, &ctx, 1600.0, 900.0, scale)?;
            let mut canvas = image::RgbaImage::from_pixel(img.width(), img.height(), bg);
            image::imageops::overlay(&mut canvas, &img, 0, 0);
            let dir = out_dir.join(theme_name);
            let _ = std::fs::create_dir_all(&dir);
            canvas
                .save(dir.join(format!("{name}.png")))
                .map_err(|e| format!("PNG save: {e}"))?;
            n += 1;
        }
    }
    Ok(n)
}
