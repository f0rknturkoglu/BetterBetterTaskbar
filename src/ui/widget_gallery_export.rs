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
use crate::widgets::{
    CustomScriptOutput, DayProgressSnapshot, WidgetDataContext, WIDGET_CATALOG,
};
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
        net_down_history: vec![2.4, 3.8, 6.1, 11.5, 9.2, 14.2, 12.8, 13.4, 15.1, 14.2],
        net_up_history: vec![0.4, 0.9, 1.2, 1.8, 2.1, 2.8, 2.2, 1.9, 2.5, 2.8],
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

    let quotas_raw = [
        (AiProviderId::Claude, true, 42.0, 68.0, "2h 14m", "Sonnet 4 · 1.2M tok"),
        (AiProviderId::Gemini, true, 68.0, 51.0, "3h 40m", "Gemini 2.5 Pro · Local CLI"),
        (AiProviderId::ChatGpt, true, 28.0, 44.0, "4h 05m", "Plus · Codex sync"),
        (AiProviderId::Antigravity, true, 54.0, 39.0, "1h 50m", "Flash/Pro · Connected"),
        (AiProviderId::Copilot, true, 31.0, 58.0, "11d", "Pro · 310/1000 req"),
        (AiProviderId::Cursor, true, 64.0, 64.0, "14d", "Pro · 320/500 fast"),
        (AiProviderId::DeepSeek, true, 18.0, 22.0, "$12.40", "Balance remaining"),
        (AiProviderId::OpenRouter, true, 24.0, 35.0, "$18.90", "Credits available"),
        (AiProviderId::Codex, true, 22.0, 41.0, "3h 12m", "CLI session active"),
        (AiProviderId::Grok, false, 0.0, 0.0, "—", "Add API key in Settings"),
        (AiProviderId::Glm, false, 0.0, 0.0, "—", "Coding Plan idle"),
        (AiProviderId::OpenCode, true, 15.0, 27.0, "5h 00m", "Local logs synced"),
    ];
    let ai_quotas = quotas_raw
        .into_iter()
        .map(|(provider, configured, sess, week, reset, detail)| AiQuotaInfo {
            provider,
            configured,
            session_used_pct: sess,
            weekly_used_pct: week,
            reset_countdown: reset.into(),
            detail_lines: vec![detail.into()],
        })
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
                kind: "PushEvent".into(),
                repo: "f0rknturkoglu/BetterBetterTaskbar".into(),
                created_at: "Today 12:09".into(),
            },
            GitHubEventSummary {
                kind: "PullRequestEvent".into(),
                repo: "f0rknturkoglu/BetterBetterTaskbar".into(),
                created_at: "Yesterday".into(),
            },
            GitHubEventSummary {
                kind: "IssuesEvent".into(),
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

pub fn marketplace_samples() -> Vec<(&'static str, &'static str, &'static str, CustomScriptOutput)> {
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

fn build_popover_list(
    d: &SampleData,
    s: &AppSettings,
) -> Vec<(&'static str, PopoverContent)> {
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
        ("Todos", PopoverContent::Todos { items: d.todos.clone() }),
        ("Notes", PopoverContent::Notes { items: d.notes.clone() }),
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
