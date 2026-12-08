use bettertaskbar::config::{AppSettings, EasingStyle};
use bettertaskbar::hardware::processes::{format_ram_compact, format_ram_mb};
use bettertaskbar::hardware::stats::{
    format_bytes_total, format_net_speed_compact, StorageDriveInfo,
};
use bettertaskbar::hardware::usb::RemovableDrive;
use bettertaskbar::hardware::{
    AiProviderId, AiUsageService, HardwareSnapshot, MarketSnapshot, TopProcessStats,
};
use bettertaskbar::media::{MediaSnapshot, VisualizerSnapshot};
use bettertaskbar::productivity::sunrise::{compute_solar_snapshot, format_duration_hm};
use bettertaskbar::productivity::ScreenTimeTracker;
use bettertaskbar::render::animation::{ease, SpringScalar, TweenScalar};
use bettertaskbar::widgets::focus::{CountdownState, FocusPhase, FocusTimerState, StopwatchState};
use bettertaskbar::widgets::{
    find_descriptor, format_widget_tile, DayProgressSnapshot, WidgetDataContext, WIDGET_CATALOG,
};
use chrono::{Local, TimeZone};

#[test]
fn widget_catalog_contains_all_expected_widgets() {
    assert!(WIDGET_CATALOG.len() >= 50);
    for id in [
        "Clock",
        "Date",
        "Weather",
        "DayProgress",
        "Stopwatch",
        "Countdown",
        "SystemStats",
        "NetSpeed",
        "Battery",
        "BluetoothBattery",
        "Storage",
        "AiUsageClaude",
        "AiUsageCodex",
        "AiUsageAntigravity",
        "AiUsageOpenCode",
        "AiUsageCopilot",
        "AiUsageDeepSeek",
        "AiUsageOpenRouter",
        "AiUsageCursor",
        "Media",
        "Audio",
        "QuickSettings",
        "KeyboardLayout",
        "Focus",
    ] {
        assert!(
            find_descriptor(id).is_some(),
            "Missing widget descriptor: {id}"
        );
    }
}

#[test]
fn focus_stopwatch_countdown_timers_advance_cleanly() {
    let mut focus = FocusTimerState::new(1, 1, 2);
    focus.toggle();
    for _ in 0..60 {
        focus.tick_one_second();
    }
    assert_eq!(focus.phase, FocusPhase::Break);

    let mut sw = StopwatchState::default();
    sw.toggle();
    for _ in 0..65 {
        sw.tick_one_second();
    }
    assert_eq!(sw.formatted(), "01:05");

    let mut cd = CountdownState::default();
    cd.set_minutes(1);
    cd.toggle();
    cd.tick_one_second();
    assert_eq!(cd.formatted(), "00:59");
}

#[test]
fn widget_formatters_and_animations_work() {
    let s = AppSettings::default();
    let hw = HardwareSnapshot {
        cpu_percent: 12.5,
        ram_percent: 45.0,
        keyboard_layout: "ENG".into(),
        ..Default::default()
    };
    let media = MediaSnapshot::default();
    let viz = VisualizerSnapshot::default();
    let focus = FocusTimerState::new(25, 5, 4);
    let sw = StopwatchState::default();
    let cd = CountdownState::default();
    let quotas = [AiUsageService::query_provider(
        AiProviderId::Claude,
        s.antigravity_groups,
    )];
    let top_procs = TopProcessStats::default();
    let market = MarketSnapshot::default();
    let screen_time = ScreenTimeTracker::load_from(std::env::temp_dir().join("bt_wt_st.json"));

    let ctx = WidgetDataContext {
        settings: &s,
        hw: &hw,
        top_procs: &top_procs,
        brightness_pct: 80,
        usb_drives: &[],
        media: &media,
        visualizer: &viz,
        weather: None,
        wireless: &[],
        ai_quotas: &quotas,
        market: &market,
        master_volume: 0.72,
        master_muted: false,
        mic_muted: false,
        night_light_on: true,
        focus: &focus,
        stopwatch: &sw,
        countdown: &cd,
        screen_time: &screen_time,
        todos: &[],
        notes: &[],
        calendar_events: &[],
        active_window_title: "main.rs - bettertaskbar",
        active_window_app: "code",
        virtual_desktop_index: 2,
        virtual_desktop_count: 4,
        clipboard_preview: "cargo test",
        recent_files: &[],
        audio_sessions: &[],
        custom_script: &bettertaskbar::widgets::CustomScriptOutput::default(),
        custom_widget_outputs: &std::collections::HashMap::new(),
    };

    let stats_tile = format_widget_tile("SystemStats", &ctx);
    assert!(stats_tile.primary.contains("12%") || stats_tile.primary.contains("13%"));
    let audio_tile = format_widget_tile("Audio", &ctx);
    assert_eq!(audio_tile.primary, "72%");
    let qs_tile = format_widget_tile("QuickSettings", &ctx);
    assert_eq!(qs_tile.primary, "Vol 72%");
    assert!(qs_tile.secondary.contains("Night light"));

    // Verify spring & tween settle
    let mut sp = SpringScalar::new(1.0, 1.5);
    sp.set_target(1.4);
    for _ in 0..100 {
        sp.step(0.016);
    }
    assert!(!sp.active);

    let mut tw = TweenScalar::new(0.0);
    tw.start(1.0, 200, EasingStyle::CubicOut);
    for _ in 0..15 {
        tw.step(20.0);
    }
    assert!(!tw.active);
    assert!((tw.current - 1.0).abs() < 0.001);
    assert!((ease(EasingStyle::Linear, 0.5) - 0.5).abs() < 0.001);

    // Rich tile formatting for SunriseSunset, DayProgress, Stopwatch, Countdown
    let sun_tile = format_widget_tile("SunriseSunset", &ctx);
    assert!(sun_tile.primary.contains('↑') && sun_tile.primary.contains('↓'));
    assert!(sun_tile.progress_frac.is_some());

    let day_tile = format_widget_tile("DayProgress", &ctx);
    assert!(day_tile.primary.contains("left"));
    assert!(day_tile.secondary.contains("W ") && day_tile.secondary.contains("Y "));
    assert!(day_tile.progress_frac.is_some());

    let sw_tile = format_widget_tile("Stopwatch", &ctx);
    assert_eq!(sw_tile.primary, "00:00");
    assert_eq!(sw_tile.secondary, "Stopwatch");

    let cd_tile = format_widget_tile("Countdown", &ctx);
    assert_eq!(cd_tile.primary, "05:00");
    assert_eq!(cd_tile.secondary, "Timer · 5m");
}

#[test]
fn solar_day_progress_stopwatch_and_countdown_helpers_work() {
    assert_eq!(format_duration_hm(42), "42m");
    assert_eq!(format_duration_hm(134), "2h 14m");

    let mid = compute_solar_snapshot(41.0082, 28.9784, 172, 3.0, 13.0);
    assert!(mid.is_daytime);
    assert!(mid.next_is_sunset);
    assert!(mid.arc_progress > 0.2 && mid.arc_progress < 0.8);
    assert!(mid.daylight_hours > 13.0);
    assert!(mid.civil_dawn_hours.is_some() && mid.civil_dusk_hours.is_some());

    let night = compute_solar_snapshot(41.0082, 28.9784, 172, 3.0, 2.0);
    assert!(!night.is_daytime);
    assert!(!night.next_is_sunset);

    let leap_dt = Local.with_ymd_and_hms(2024, 6, 15, 12, 0, 0).unwrap();
    let dp = DayProgressSnapshot::from_local(leap_dt);
    assert_eq!(dp.elapsed_sec + dp.remaining_sec, 86_400);
    assert_eq!(dp.year_days, 366);
    assert_eq!(dp.month_days, 30);
    assert!((dp.day_frac - 0.5).abs() < 0.01);

    let mut sw = StopwatchState::default();
    sw.toggle();
    for _ in 0..25 {
        sw.tick_one_second();
    }
    sw.lap();
    for _ in 0..40 {
        sw.tick_one_second();
    }
    sw.lap();
    assert_eq!(sw.laps.len(), 2);
    assert_eq!(sw.lap_split(0), 25);
    assert_eq!(sw.lap_split(1), 40);
    assert_eq!(sw.short_label(), "01:05");
    sw.reset();
    assert_eq!(sw.elapsed_sec, 0);
    assert!(sw.laps.is_empty());

    let mut cd = CountdownState::default();
    assert_eq!(cd.total_label(), "5m");
    assert_eq!(cd.short_label(), "5m");
    cd.adjust_seconds(60);
    assert_eq!(cd.total_sec, 360);
    assert_eq!(cd.remaining_sec, 360);
    cd.set_seconds(3665);
    assert_eq!(cd.formatted(), "1:01:05");
    assert_eq!(cd.short_label(), "1h01");
    cd.set_seconds(10);
    cd.toggle();
    for _ in 0..10 {
        cd.tick_one_second();
    }
    assert!(cd.is_finished());
    assert_eq!(cd.short_label(), "00:00");
    assert!((cd.remaining_fraction() - 0.0).abs() < 0.001);
    cd.reset();
    assert!(!cd.is_finished());
    assert_eq!(cd.remaining_sec, 60);
}

#[test]
fn system_and_hardware_widgets_format_all_states_cleanly() {
    assert_eq!(format_net_speed_compact(500), "0K");
    assert_eq!(format_net_speed_compact(42 * 1024), "42K");
    assert_eq!(format_net_speed_compact(12 * 1024 * 1024), "12M");
    assert_eq!(format_bytes_total(512), "512 B");
    assert_eq!(format_bytes_total(3 * 1024 * 1024), "3.0 MB");
    assert_eq!(format_ram_mb(512), "512 MB");
    assert_eq!(format_ram_mb(2048), "2.0 GB");
    assert_eq!(format_ram_compact(1536), "1.5G");

    let s = AppSettings::default();
    let hw = HardwareSnapshot {
        cpu_percent: 34.0,
        ram_percent: 62.0,
        ram_used_gb: 9.9,
        ram_total_gb: 16.0,
        net_down_bps: 2_500_000,
        net_up_bps: 350_000,
        battery_percent: Some(82),
        battery_charging: false,
        battery_life_secs: Some(7_200),
        drives: vec![StorageDriveInfo {
            letter: "C:".into(),
            free_gb: 120.0,
            total_gb: 500.0,
            used_percent: 76.0,
            ..Default::default()
        }],
        ..Default::default()
    };
    let top_procs = TopProcessStats {
        top_cpu_name: "rustc".into(),
        top_cpu_percent: 28.5,
        top_ram_name: "chrome".into(),
        top_ram_mb: 2048,
        ..Default::default()
    };
    let usb = [RemovableDrive {
        letter: 'E',
        label: "E:".into(),
        volume_name: "BACKUP".into(),
        free_gb: 14.2,
        total_gb: 32.0,
    }];
    let media = MediaSnapshot::default();
    let viz = VisualizerSnapshot::default();
    let focus = FocusTimerState::new(25, 5, 4);
    let sw = StopwatchState::default();
    let cd = CountdownState::default();
    let quotas = [AiUsageService::query_provider(
        AiProviderId::Claude,
        s.antigravity_groups,
    )];
    let market = MarketSnapshot::default();
    let screen_time = ScreenTimeTracker::load_from(std::env::temp_dir().join("bt_wt_sys.json"));

    let ctx = WidgetDataContext {
        settings: &s,
        hw: &hw,
        top_procs: &top_procs,
        brightness_pct: 65,
        usb_drives: &usb,
        media: &media,
        visualizer: &viz,
        weather: None,
        wireless: &[],
        ai_quotas: &quotas,
        market: &market,
        master_volume: 0.5,
        master_muted: false,
        mic_muted: false,
        night_light_on: false,
        focus: &focus,
        stopwatch: &sw,
        countdown: &cd,
        screen_time: &screen_time,
        todos: &[],
        notes: &[],
        calendar_events: &[],
        active_window_title: "",
        active_window_app: "",
        virtual_desktop_index: 2,
        virtual_desktop_count: 3,
        clipboard_preview: "",
        recent_files: &[],
        audio_sessions: &[],
        custom_script: &bettertaskbar::widgets::CustomScriptOutput::default(),
        custom_widget_outputs: &std::collections::HashMap::new(),
    };

    let cpu_t = format_widget_tile("TopCpu", &ctx);
    assert_eq!(cpu_t.primary, "rustc");
    assert!(
        (cpu_t.secondary.starts_with("28%") || cpu_t.secondary.starts_with("29%"))
            && cpu_t.secondary.contains("total")
    );

    let ram_t = format_widget_tile("TopRam", &ctx);
    // Known apps get their product name.
    assert_eq!(ram_t.primary, "Chrome");
    assert!(ram_t.secondary.contains("2.0 GB"));

    let br_t = format_widget_tile("Brightness", &ctx);
    assert_eq!(br_t.primary, "65%");

    let bat_t = format_widget_tile("Battery", &ctx);
    assert_eq!(bat_t.primary, "82%");
    assert!(bat_t.secondary.contains("2h 00m left"));

    let st_t = format_widget_tile("Storage", &ctx);
    assert_eq!(st_t.primary, "C: 120 GB free");
    assert!(st_t.secondary.contains("76%"));

    let usb_t = format_widget_tile("UsbEject", &ctx);
    assert!(usb_t.primary.contains("E:"));
    assert!(usb_t.secondary.contains("14G free"));

    let vd_t = format_widget_tile("VirtualDesktops", &ctx);
    assert_eq!(vd_t.primary, "Desk 2/3");

    let pwr_t = format_widget_tile("PowerMenu", &ctx);
    assert_eq!(pwr_t.primary, "Power");
    assert!(!pwr_t.secondary.is_empty());
}

#[test]
fn ai_quota_widgets_format_and_metadata_work() {
    use bettertaskbar::hardware::AiQuotaInfo;
    use std::collections::HashSet;

    assert_eq!(AiProviderId::ALL.len(), 12);
    let mut ids = HashSet::new();
    let mut codes = HashSet::new();
    for &p in AiProviderId::ALL {
        assert!(ids.insert(p.widget_id()));
        assert!(codes.insert(p.badge_code()));
        assert_eq!(AiProviderId::from_widget_id(p.widget_id()), Some(p));
        assert!(p.brand_color().a > 0.5);
    }

    let s = AppSettings::default();
    let hw = HardwareSnapshot::default();
    let top_procs = TopProcessStats::default();
    let media = MediaSnapshot::default();
    let viz = VisualizerSnapshot::default();
    let focus = FocusTimerState::new(25, 5, 4);
    let sw = StopwatchState::default();
    let cd = CountdownState::default();
    let market = MarketSnapshot::default();
    let screen_time = ScreenTimeTracker::load_from(std::env::temp_dir().join("bt_wt_ai.json"));
    let quotas = vec![
        AiQuotaInfo {
            provider: AiProviderId::Claude,
            exact: true,
            configured: true,
            session_used_pct: 42.0,
            weekly_used_pct: 18.0,
            reset_countdown: "420k tok".into(),
            detail_lines: vec!["5h: 420k · 7d: 1.2M".into()],
        },
        AiQuotaInfo {
            provider: AiProviderId::Gemini,
            exact: true,
            configured: true,
            session_used_pct: 68.0,
            weekly_used_pct: 30.0,
            reset_countdown: "900k tok".into(),
            detail_lines: vec!["5h: 900k · 7d: 2.0M".into()],
        },
        AiQuotaInfo {
            provider: AiProviderId::Cursor,
            exact: false,
            configured: false,
            session_used_pct: 0.0,
            weekly_used_pct: 0.0,
            reset_countdown: "—".into(),
            detail_lines: vec!["Not detected locally".into()],
        },
    ];

    let ctx = WidgetDataContext {
        settings: &s,
        hw: &hw,
        top_procs: &top_procs,
        brightness_pct: 80,
        usb_drives: &[],
        media: &media,
        visualizer: &viz,
        weather: None,
        wireless: &[],
        ai_quotas: &quotas,
        market: &market,
        master_volume: 0.5,
        master_muted: false,
        mic_muted: false,
        night_light_on: false,
        focus: &focus,
        stopwatch: &sw,
        countdown: &cd,
        screen_time: &screen_time,
        todos: &[],
        notes: &[],
        calendar_events: &[],
        active_window_title: "",
        active_window_app: "",
        virtual_desktop_index: 1,
        virtual_desktop_count: 1,
        clipboard_preview: "",
        recent_files: &[],
        audio_sessions: &[],
        custom_script: &bettertaskbar::widgets::CustomScriptOutput::default(),
        custom_widget_outputs: &std::collections::HashMap::new(),
    };

    let limits_t = format_widget_tile("AiLimits", &ctx);
    assert_eq!(limits_t.primary, "Gemini 68%");
    assert!(limits_t.secondary.contains("Claude 42%"));
    assert!(limits_t.secondary.contains("2 active"));

    let claude_t = format_widget_tile("AiUsageClaude", &ctx);
    assert_eq!(claude_t.primary, "Claude 42%");
    // Signed in but no exact figure: name only, never a made-up percentage.
    let mut unknown = quotas.clone();
    unknown[0].exact = false;
    let ctx_unknown = WidgetDataContext {
        ai_quotas: &unknown,
        ..ctx
    };
    let cu = format_widget_tile("AiUsageClaude", &ctx_unknown);
    assert_eq!(cu.primary, "Claude");
    assert_eq!(cu.progress_frac, None);
    assert_eq!(claude_t.secondary, "420k tok");

    let cursor_t = format_widget_tile("AiUsageCursor", &ctx);
    assert_eq!(cursor_t.primary, "Cursor");
    assert_eq!(cursor_t.secondary, "Not set");

    let unpolled_t = format_widget_tile("AiUsageDeepSeek", &ctx);
    assert_eq!(unpolled_t.primary, "DeepSeek");
    assert_eq!(unpolled_t.secondary, "Checking…");
}

#[test]
fn media_and_controls_widgets_format_and_keyboard_helpers_work() {
    use bettertaskbar::hardware::stats::{
        keyboard_layout_code_name, keyboard_layout_name_for_code,
    };
    use bettertaskbar::media::AudioSessionInfo;

    assert_eq!(keyboard_layout_code_name(0x041F), ("TUR", "Türkçe"));
    assert_eq!(keyboard_layout_code_name(0x0409), ("ENG", "English"));
    assert_eq!(keyboard_layout_code_name(0x0407), ("DEU", "Deutsch"));
    assert_eq!(keyboard_layout_name_for_code("TUR"), "Türkçe");
    assert_eq!(keyboard_layout_name_for_code("ENG"), "English");
    assert_eq!(keyboard_layout_name_for_code("UNKNOWN"), "Keyboard");

    let s = AppSettings {
        focus_mode_enabled: true,
        ..Default::default()
    };
    let hw = HardwareSnapshot {
        keyboard_layout: "TUR".into(),
        ..Default::default()
    };
    let top_procs = TopProcessStats::default();
    let media = MediaSnapshot::default();
    let viz = VisualizerSnapshot::default();
    let focus = FocusTimerState::new(25, 5, 4);
    let sw = StopwatchState::default();
    let cd = CountdownState::default();
    let market = MarketSnapshot::default();
    let screen_time = ScreenTimeTracker::load_from(std::env::temp_dir().join("bt_wt_mc.json"));
    let sessions = [AudioSessionInfo {
        pid: 42,
        display_name: "Spotify".into(),
        exe_path: "spotify.exe".into(),
        volume: 0.9,
        muted: false,
        peak: 0.4,
        is_active: true,
    }];

    let ctx = WidgetDataContext {
        settings: &s,
        hw: &hw,
        top_procs: &top_procs,
        brightness_pct: 80,
        usb_drives: &[],
        media: &media,
        visualizer: &viz,
        weather: None,
        wireless: &[],
        ai_quotas: &[],
        market: &market,
        master_volume: 0.64,
        master_muted: false,
        mic_muted: true,
        night_light_on: true,
        focus: &focus,
        stopwatch: &sw,
        countdown: &cd,
        screen_time: &screen_time,
        todos: &[],
        notes: &[],
        calendar_events: &[],
        active_window_title: "",
        active_window_app: "",
        virtual_desktop_index: 1,
        virtual_desktop_count: 1,
        clipboard_preview: "",
        recent_files: &[],
        audio_sessions: &sessions,
        custom_script: &bettertaskbar::widgets::CustomScriptOutput::default(),
        custom_widget_outputs: &std::collections::HashMap::new(),
    };

    let audio_t = format_widget_tile("Audio", &ctx);
    assert_eq!(audio_t.primary, "64%");
    // A muted mic outranks everything else on the Audio tile's second line.
    assert_eq!(audio_t.secondary, "Mic muted");
    let ctx_mic_on = WidgetDataContext {
        mic_muted: false,
        ..ctx
    };
    // One app making sound is named rather than counted.
    assert_eq!(
        format_widget_tile("Audio", &ctx_mic_on).secondary,
        "Spotify"
    );
    let ctx = WidgetDataContext {
        mic_muted: true,
        ..ctx_mic_on
    };

    let mic_t = format_widget_tile("Microphone", &ctx);
    assert_eq!(mic_t.primary, "Mic muted");
    assert_eq!(mic_t.secondary, "Click to unmute");

    let qs_t = format_widget_tile("QuickSettings", &ctx);
    // Volume leads; the second line lists what is switched on.
    assert_eq!(qs_t.primary, "Vol 64%");
    assert!(qs_t.secondary.contains("Night light") && qs_t.secondary.contains("DND"));

    let nl_t = format_widget_tile("NightLight", &ctx);
    assert_eq!(nl_t.primary, "Night light");
    assert_eq!(nl_t.secondary, "On · warm screen");

    let dnd_t = format_widget_tile("DoNotDisturb", &ctx);
    assert_eq!(dnd_t.primary, "Do not disturb");
    assert_eq!(dnd_t.secondary, "On · alerts silenced");

    let kbd_t = format_widget_tile("KeyboardLayout", &ctx);
    assert_eq!(kbd_t.primary, "TUR");
    assert_eq!(kbd_t.secondary, "Türkçe");
}

#[test]
fn productivity_widgets_format_and_helpers_work() {
    use bettertaskbar::productivity::{CalendarEvent, NoteItem, TodoItem};

    let mut focus = FocusTimerState::new(25, 5, 4);
    assert_eq!(focus.short_label(), "25m");
    assert_eq!(focus.session_label(), "Focus 1/4");
    focus.skip_phase();
    assert_eq!(focus.phase, FocusPhase::Break);
    focus.skip_phase();
    assert_eq!(focus.phase, FocusPhase::Work);
    assert_eq!(focus.session_index, 2);
    focus.set_work_minutes(15, 3);
    assert_eq!(focus.short_label(), "15m");
    assert_eq!(focus.session_index, 1);

    let st_path = std::env::temp_dir().join("bt_wt_prod_st.json");
    let mut screen_time = ScreenTimeTracker::load_from(st_path.clone());
    screen_time.reset_today();
    screen_time.record_tick("Code", 3600);
    screen_time.record_tick("Chrome", 900);
    assert_eq!(screen_time.formatted_total(), "1h 15m");
    assert_eq!(screen_time.formatted_compact(), "1h15");
    assert!(screen_time.hourly_secs().iter().sum::<u64>() >= 4500);
    let _ = std::fs::remove_file(&st_path);

    let s = AppSettings::default();
    let hw = HardwareSnapshot::default();
    let top_procs = TopProcessStats::default();
    let media = MediaSnapshot::default();
    let viz = VisualizerSnapshot::default();
    let sw = StopwatchState::default();
    let cd = CountdownState::default();
    let market = MarketSnapshot::default();
    let todos = [
        TodoItem {
            id: 1,
            text: "Ship UI polish".into(),
            done: true,
        },
        TodoItem {
            id: 2,
            text: "Review widgets".into(),
            done: false,
        },
    ];
    let notes = [NoteItem {
        id: 10,
        text: "Test deployment notes".into(),
        updated_at: "20:00".into(),
    }];
    let now_ep = chrono::Utc::now().timestamp();
    let events = [CalendarEvent {
        title: "Design Sync".into(),
        start_epoch: now_ep + 1800,
        end_epoch: now_ep + 3600,
        source: "work.ics".into(),
    }];

    let ctx = WidgetDataContext {
        settings: &s,
        hw: &hw,
        top_procs: &top_procs,
        brightness_pct: 80,
        usb_drives: &[],
        media: &media,
        visualizer: &viz,
        weather: None,
        wireless: &[],
        ai_quotas: &[],
        market: &market,
        master_volume: 0.5,
        master_muted: false,
        mic_muted: false,
        night_light_on: false,
        focus: &focus,
        stopwatch: &sw,
        countdown: &cd,
        screen_time: &screen_time,
        todos: &todos,
        notes: &notes,
        calendar_events: &events,
        active_window_title: "Cargo.toml",
        active_window_app: "Code",
        virtual_desktop_index: 1,
        virtual_desktop_count: 1,
        clipboard_preview: "hello world",
        recent_files: &[],
        audio_sessions: &[],
        custom_script: &bettertaskbar::widgets::CustomScriptOutput::default(),
        custom_widget_outputs: &std::collections::HashMap::new(),
    };

    let focus_t = format_widget_tile("Focus", &ctx);
    assert_eq!(focus_t.primary, "15:00");
    assert_eq!(focus_t.secondary, "Focus 1/4");

    let st_t = format_widget_tile("ScreenTime", &ctx);
    assert_eq!(st_t.primary, "1h 15m");
    assert!(st_t.secondary.contains("Code") && st_t.secondary.contains("80%"));

    let td_t = format_widget_tile("Todos", &ctx);
    // The next open task leads; counts follow.
    assert_eq!(td_t.primary, "Review widgets");
    assert_eq!(td_t.secondary, "1 left · 1 done");

    let nt_t = format_widget_tile("Notes", &ctx);
    // The latest note is the content; the count moves to the second line.
    assert!(nt_t.primary.contains("Test deployment"));
    assert!(nt_t.secondary.starts_with("1 note"));

    let cal_t = format_widget_tile("Calendar", &ctx);
    assert_eq!(cal_t.primary, "Design Sync");
    assert!(cal_t.secondary.starts_with("in "));

    let aw_t = format_widget_tile("ActiveWindow", &ctx);
    // Product name, not the process name.
    assert_eq!(aw_t.primary, "VS Code");
    assert_eq!(aw_t.secondary, "Cargo.toml");

    let clip_t = format_widget_tile("ClipboardQuick", &ctx);
    assert_eq!(clip_t.primary, "hello world");
    assert!(clip_t.secondary.contains("11 chars"));

    let snip_t = format_widget_tile("Screenshot", &ctx);
    assert_eq!(snip_t.primary, "Screenshot");
    assert_eq!(snip_t.secondary, "Win+Shift+S");
}

#[test]
fn dev_finance_and_powertoys_awake_work() {
    use bettertaskbar::hardware::market::{format_crypto_price, CryptoTicker};

    assert_eq!(format_crypto_price(94_250.0), "$94,250");
    assert_eq!(format_crypto_price(182.5), "$182.50");
    assert_eq!(format_crypto_price(0.3842), "$0.3842");
    assert_eq!(format_crypto_price(0.00045), "$0.000450");

    let s = AppSettings {
        github_username: "octocat".into(),
        currency_amount: 100.0,
        currency_from: "USD".into(),
        currency_to: "TRY".into(),
        ..Default::default()
    };
    let hw = HardwareSnapshot::default();
    let top_procs = TopProcessStats::default();
    let media = MediaSnapshot::default();
    let viz = VisualizerSnapshot::default();
    let focus = FocusTimerState::new(25, 5, 4);
    let sw = StopwatchState::default();
    let cd = CountdownState::default();
    let screen_time = ScreenTimeTracker::load_from(std::env::temp_dir().join("bt_wt_dev.json"));
    let market = MarketSnapshot {
        crypto: vec![CryptoTicker {
            symbol: "BTCUSDT".into(),
            price: 94_250.0,
            change_24h_pct: 3.4,
            high_24h: 95_000.0,
            low_24h: 91_000.0,
        }],
        currency_rate: Some(34.85),
        github_summary: "octocat: 5 pushes".into(),
        github_push_count: 5,
        ..Default::default()
    };

    let ctx = WidgetDataContext {
        settings: &s,
        hw: &hw,
        top_procs: &top_procs,
        brightness_pct: 80,
        usb_drives: &[],
        media: &media,
        visualizer: &viz,
        weather: None,
        wireless: &[],
        ai_quotas: &[],
        market: &market,
        master_volume: 0.5,
        master_muted: false,
        mic_muted: false,
        night_light_on: false,
        focus: &focus,
        stopwatch: &sw,
        countdown: &cd,
        screen_time: &screen_time,
        todos: &[],
        notes: &[],
        calendar_events: &[],
        active_window_title: "",
        active_window_app: "",
        virtual_desktop_index: 1,
        virtual_desktop_count: 1,
        clipboard_preview: "#FF6B4A",
        recent_files: &[],
        audio_sessions: &[],
        custom_script: &bettertaskbar::widgets::CustomScriptOutput {
            primary: "Build OK".into(),
            secondary: "0 warnings".into(),
            progress: Some(0.8),
            ..Default::default()
        },
        custom_widget_outputs: &std::collections::HashMap::new(),
    };

    let crypto_t = format_widget_tile("Crypto", &ctx);
    assert_eq!(crypto_t.primary, "BTC $94,250");
    // Second line: the next coins, or the 24h change when there is only one.
    assert!(crypto_t.secondary.contains('$') || crypto_t.secondary.contains("+3.4%"));

    let fx_t = format_widget_tile("Currency", &ctx);
    assert_eq!(fx_t.primary, "100 USD → TRY");
    assert_eq!(fx_t.secondary, "3,485.00 TRY");

    let gh_t = format_widget_tile("GitHubActivity", &ctx);
    assert_eq!(gh_t.primary, "octocat");
    assert!(gh_t.secondary.contains("5 pushes"));

    let cp_t = format_widget_tile("ColorPicker", &ctx);
    assert_eq!(cp_t.primary, "#FF6B4A");
    assert_eq!(cp_t.secondary, "Copied · click to pick");

    let cs_t = format_widget_tile("CustomScript", &ctx);
    assert_eq!(cs_t.primary, "Build OK");
    assert_eq!(cs_t.progress_frac, Some(0.8));
    // A failed run says so and drops its stale progress.
    let failed = bettertaskbar::widgets::CustomScriptOutput {
        last_error: Some("exit code 1".into()),
        progress: Some(0.8),
        ..Default::default()
    };
    let ctx_failed = WidgetDataContext {
        custom_script: &failed,
        ..ctx
    };
    let cs_err = format_widget_tile("CustomScript", &ctx_failed);
    assert!(cs_err.secondary.starts_with("Failed"));
    assert_eq!(cs_err.progress_frac, None);

    assert!(!bettertaskbar::platform::powertoys::is_always_awake_enabled());
    assert!(bettertaskbar::platform::powertoys::set_always_awake(true));
    assert!(bettertaskbar::platform::powertoys::is_always_awake_enabled());
    assert!(!bettertaskbar::platform::powertoys::set_always_awake(false));
    assert!(!bettertaskbar::platform::powertoys::is_always_awake_enabled());
}

#[test]
fn default_everyday_widgets_match_clean_lineup() {
    let settings = bettertaskbar::config::AppSettings::default();
    assert_eq!(
        settings.widgets,
        vec![
            "Media".to_string(),
            "Audio".to_string(),
            "Battery".to_string(),
            "Clock".to_string(),
        ]
    );
}

#[test]
fn audio_device_names_are_shortened_on_word_boundaries() {
    use bettertaskbar::widgets::short_device_name;
    assert_eq!(
        short_device_name("Headphones (soundcore Q30)", 14),
        "soundcore Q30"
    );
    assert_eq!(
        short_device_name("Speakers (Realtek(R) Audio)", 14),
        "Realtek(R)"
    );
    assert_eq!(short_device_name("AirPods Pro", 14), "AirPods Pro");
    assert_eq!(
        short_device_name("Sony WH-1000XM5 Wireless Headset", 14),
        "Sony"
    );
    assert_eq!(short_device_name("Supercalifragilistic", 8), "Superca…");
}

#[test]
fn twelve_hour_clock_has_no_leading_zero() {
    use chrono::TimeZone;
    let s = bettertaskbar::config::AppSettings {
        clock_24_hour: false,
        clock_show_seconds: false,
        ..Default::default()
    };
    let t = chrono::Local
        .with_ymd_and_hms(2026, 11, 30, 13, 5, 0)
        .unwrap();
    let (time, _) = bettertaskbar::widgets::clock::format_clock_parts(&s, t);
    assert_eq!(time, "1:05 PM");
}

#[test]
fn weather_codes_map_to_matching_sky_glyphs() {
    use bettertaskbar::render::primitives::{weather_glyph, weather_is_wet, GlyphKind};
    assert_eq!(weather_glyph(0), GlyphKind::Weather);
    assert_eq!(weather_glyph(2), GlyphKind::CloudSun);
    assert_eq!(weather_glyph(3), GlyphKind::Cloud);
    assert_eq!(weather_glyph(45), GlyphKind::Fog);
    assert_eq!(weather_glyph(63), GlyphKind::CloudRain);
    assert_eq!(weather_glyph(81), GlyphKind::CloudRain);
    assert_eq!(weather_glyph(73), GlyphKind::CloudSnow);
    assert_eq!(weather_glyph(95), GlyphKind::CloudBolt);
    assert!(weather_is_wet(61) && weather_is_wet(96) && !weather_is_wet(3));
}

#[test]
fn low_wireless_device_is_featured_over_the_first() {
    use bettertaskbar::hardware::wireless_battery::{WirelessDeviceBattery, WirelessDeviceKind};
    use bettertaskbar::widgets::featured_wireless;
    let dev = |name: &str, percent: u8, is_low: bool| WirelessDeviceBattery {
        id: name.into(),
        name: name.into(),
        percent,
        kind: WirelessDeviceKind::Other,
        is_low,
    };
    let list = vec![
        dev("Headset", 86, false),
        dev("Pad", 18, true),
        dev("Mouse", 9, true),
    ];
    assert_eq!(featured_wireless(&list).unwrap().name, "Mouse");
    let ok = vec![dev("Headset", 86, false), dev("Mouse", 72, false)];
    assert_eq!(featured_wireless(&ok).unwrap().name, "Headset");
    assert!(featured_wireless(&[]).is_none());
}

#[test]
fn calendar_times_read_like_people_say_them() {
    use bettertaskbar::productivity::calendar::format_time_until;
    use chrono::TimeZone;
    let at = |d: u32, h: u32, m: u32| {
        chrono::Local
            .with_ymd_and_hms(2026, 11, d, h, m, 0)
            .unwrap()
            .timestamp()
    };
    let now = at(30, 10, 0);
    assert_eq!(format_time_until(now - 60, now, true), "Now");
    assert_eq!(format_time_until(at(30, 10, 25), now, true), "in 25m");
    assert_eq!(format_time_until(at(30, 16, 38), now, true), "at 16:38");
    assert_eq!(format_time_until(at(30, 16, 38), now, false), "at 4:38 PM");
    let dec = |d: u32, h: u32| {
        chrono::Local
            .with_ymd_and_hms(2026, 12, d, h, 0, 0)
            .unwrap()
            .timestamp()
    };
    assert_eq!(format_time_until(dec(1, 15), now, true), "Tomorrow 15:00");
    assert_eq!(format_time_until(dec(3, 9), now, true), "Thu 09:00");
    assert_eq!(format_time_until(dec(20, 9), now, true), "20 Dec");
}

#[test]
fn world_clock_city_tags_use_initials_for_multi_word_names() {
    use bettertaskbar::widgets::city_abbr;
    assert_eq!(city_abbr("New York"), "NY");
    assert_eq!(city_abbr("Los Angeles"), "LA");
    assert_eq!(city_abbr("Rio de Janeiro"), "RJ");
    assert_eq!(city_abbr("Istanbul"), "IST");
    assert_eq!(city_abbr("Tokyo"), "TOK");
}

#[test]
fn polar_night_and_midnight_sun_are_detected() {
    use bettertaskbar::productivity::sunrise::{compute_solar_snapshot, polar_state, PolarDay};
    assert_eq!(polar_state(78.2, 334), Some(PolarDay::PolarNight));
    assert_eq!(polar_state(78.2, 172), Some(PolarDay::MidnightSun));
    assert_eq!(polar_state(41.0, 334), None);
    let snap = compute_solar_snapshot(78.2, 15.6, 334, 1.0, 12.0);
    assert_eq!(snap.polar, Some(PolarDay::PolarNight));
    assert!(!snap.is_daytime);
    assert_eq!(snap.daylight_hours, 0.0);
}

#[test]
fn screen_time_shows_app_names_not_file_names() {
    use bettertaskbar::productivity::screentime::friendly_app_name;
    assert_eq!(friendly_app_name("Code.exe"), "VS Code");
    assert_eq!(friendly_app_name("chrome.exe"), "Chrome");
    assert_eq!(friendly_app_name("WindowsTerminal.exe"), "Terminal");
    assert_eq!(friendly_app_name("SnippingTool.exe"), "Snipping Tool");
    assert_eq!(friendly_app_name("Spotify.exe"), "Spotify");
    assert_eq!(friendly_app_name("rustc.exe"), "rustc");
    assert_eq!(friendly_app_name("OneNote.exe"), "OneNote");
}

#[test]
fn usb_titles_do_not_repeat_the_volume_name() {
    use bettertaskbar::hardware::usb::RemovableDrive;
    use bettertaskbar::widgets::usb_drive_title;
    let d = |label: &str, vol: &str| RemovableDrive {
        letter: 'E',
        label: label.into(),
        volume_name: vol.into(),
        free_gb: 1.0,
        total_gb: 8.0,
    };
    assert_eq!(usb_drive_title(&d("VENTOY (E:)", "VENTOY")), "VENTOY (E:)");
    assert_eq!(
        usb_drive_title(&d("Removable (E:)", "BACKUP")),
        "Removable (E:) BACKUP"
    );
    assert_eq!(usb_drive_title(&d("", "")), "E: USB drive");
    assert_eq!(
        bettertaskbar::productivity::screentime::friendly_app_name("rust-analyzer.exe"),
        "rust-analyzer"
    );
}

#[test]
fn window_titles_drop_the_trailing_app_name() {
    use bettertaskbar::widgets::window_title_without_app;
    assert_eq!(
        window_title_without_app("main.rs — bettertaskbar — Visual Studio Code"),
        "main.rs — bettertaskbar"
    );
    assert_eq!(
        window_title_without_app("Rust docs - Google Chrome"),
        "Rust docs"
    );
    assert_eq!(
        window_title_without_app("Untitled - Notes"),
        "Untitled - Notes"
    );
    assert_eq!(window_title_without_app("Settings"), "Settings");
}

#[test]
fn large_prices_are_grouped_by_thousands() {
    use bettertaskbar::hardware::market::{format_crypto_price, group_thousands};
    assert_eq!(group_thousands(94_250.0, 0), "94,250");
    assert_eq!(group_thousands(3485.0, 2), "3,485.00");
    assert_eq!(group_thousands(999.0, 0), "999");
    assert_eq!(group_thousands(1_234_567.891, 2), "1,234,567.89");
    assert_eq!(group_thousands(-1500.0, 0), "-1,500");
    assert_eq!(format_crypto_price(94_250.0), "$94,250");
    assert_eq!(format_crypto_price(214.5), "$214.50");
}

#[test]
fn brand_icon_paths_all_parse() {
    use bettertaskbar::render::svg_icon::{parse_path, BrandIcon, Seg};
    let all = [
        BrandIcon::GitHub,
        BrandIcon::Claude,
        BrandIcon::Anthropic,
        BrandIcon::Gemini,
        BrandIcon::Antigravity,
        BrandIcon::OpenAi,
        BrandIcon::Copilot,
        BrandIcon::Cursor,
        BrandIcon::OpenRouter,
        BrandIcon::DeepSeek,
        BrandIcon::OpenCode,
        BrandIcon::X,
        BrandIcon::Bitcoin,
        BrandIcon::Ethereum,
        BrandIcon::Tether,
        BrandIcon::Solana,
        BrandIcon::Dogecoin,
    ];
    for b in all {
        let segs = parse_path(b.path_data());
        assert!(segs.len() > 3, "{b:?} parsed to {} segments", segs.len());
        assert!(
            matches!(segs[0], Seg::Move(..)),
            "{b:?} must start with a moveto"
        );
        if matches!(b, BrandIcon::Antigravity) {
            assert_eq!(BrandIcon::for_ai_badge("AG"), Some(BrandIcon::Antigravity));
        }
        // Every on-curve point lands inside the 24x24 view box (curve control
        // points may sit a little outside it).
        for s in &segs {
            let end = match *s {
                Seg::Move(x, y) | Seg::Line(x, y) => Some((x, y)),
                Seg::Cubic(_, _, _, _, x, y) | Seg::Quad(_, _, x, y) => Some((x, y)),
                Seg::Arc { x, y, .. } => Some((x, y)),
                Seg::Close => None,
            };
            if let Some((x, y)) = end {
                assert!(
                    (-0.5..=24.5).contains(&x) && (-0.5..=24.5).contains(&y),
                    "{b:?} {x},{y}"
                );
            }
        }
    }
    // Compact arc flags ("a1 1 0 011 1") and implicit linetos.
    let arc = parse_path("M0 0a1 1 0 011 1z");
    assert!(matches!(
        arc[1],
        Seg::Arc {
            large: false,
            sweep: true,
            ..
        }
    ));
    assert_eq!(BrandIcon::for_ai_badge("CL"), Some(BrandIcon::Claude));
    assert_eq!(BrandIcon::for_ai_badge("GK"), None);
    assert_eq!(BrandIcon::for_crypto("BTCUSDT"), Some(BrandIcon::Bitcoin));
}

#[test]
fn antigravity_status_groups_models_into_pools() {
    use bettertaskbar::hardware::ai_live::parse_antigravity_status;
    let v: serde_json::Value = serde_json::from_str(
        r#"{"userStatus":{
            "userTier":{"name":"Google AI Pro"},
            "cascadeModelConfigData":{"clientModelConfigs":[
              {"label":"Gemini 4 Neon (High)","modelId":"gemini-4-neon-high",
               "quotaInfo":{"remainingFraction":0.52,"resetTime":"2026-11-30T13:52:49Z"}},
              {"label":"Gemini 4 Argon (Low)","modelId":"gemini-4-argon-low",
               "quotaInfo":{"remainingFraction":0.10,"resetTime":"2026-11-30T13:52:49Z"}},
              {"label":"Claude Sonnet 5.5 (High)","modelId":"claude-sonnet-5-5-high",
               "quotaInfo":{"remainingFraction":1,"resetTime":"2026-11-30T16:20:51Z"}},
              {"label":"GPT-OSS 120B (Medium)","modelId":"gpt-oss-120b-medium",
               "quotaInfo":{"resetTime":"2026-11-30T16:00:00Z"}}
            ]}}}"#,
    )
    .unwrap();
    let st = parse_antigravity_status(&v, true, true, true).unwrap();
    let g = st.gemini.unwrap();
    // The tightest model of a shared pool wins (Argon at 10% left = 90% used).
    assert!((g.used_pct - 90.0).abs() < 0.01);
    assert_eq!(g.models, 2);
    let c = st.claude.unwrap();
    assert!(
        c.used_pct.abs() < 0.01,
        "missing fraction means a full pool"
    );
    // Earliest reset of the pool.
    assert_eq!(
        c.reset_epoch,
        Some(
            chrono::DateTime::parse_from_rfc3339("2026-11-30T16:00:00Z")
                .unwrap()
                .timestamp()
        )
    );
    assert_eq!(st.plan, "Google AI Pro");
    // Argon switched off: only Neon counts.
    let st2 = parse_antigravity_status(&v, true, false, false).unwrap();
    assert!((st2.gemini.unwrap().used_pct - 48.0).abs() < 0.01);
    assert!(st2.claude.is_none());
}

#[test]
fn claude_usage_and_limit_events_parse() {
    use bettertaskbar::hardware::ai_live::{
        parse_claude_limit_events, parse_claude_usage, until_label,
    };
    let u = parse_claude_usage(
        r#"{"five_hour":{"utilization":37.0,"resets_at":"2026-11-30T16:00:00+00:00"},
            "seven_day":{"utilization":12.5,"resets_at":"2026-12-03T09:00:00+00:00"},
            "seven_day_opus":null}"#,
    )
    .unwrap();
    assert_eq!(u.five_hour_pct, 37.0);
    assert_eq!(u.seven_day_pct, 12.5);
    assert!(u.five_hour_reset.is_some());
    assert!(parse_claude_usage(r#"{"error":"unauthorized"}"#).is_none());

    let now = 1_795_700_000i64;
    let line = |reset: i64, status: &str| {
        format!(
            r#"{{"type":"assistant","apiErrorParams":{{"rate_limit_info":{{"status":"{status}","resetsAt":{reset},"rateLimitType":"five_hour"}}}}}}"#
        )
    };
    let lines = [
        line(now - 100, "rejected"),
        line(now + 3_000, "rejected"),
        line(now + 9_000, "allowed"),
    ];
    let got = parse_claude_limit_events(lines.iter().map(|s| s.as_str()), now).unwrap();
    assert_eq!(got, ("five_hour".to_string(), now + 3_000));
    assert!(
        parse_claude_limit_events([line(now - 5, "rejected")].iter().map(|s| s.as_str()), now)
            .is_none()
    );

    assert_eq!(until_label(now + 8_820, now), "2h 27m");
    assert_eq!(until_label(now + 120, now), "2m");
}

#[test]
fn claude_transcript_tokens_count_each_message_once() {
    use bettertaskbar::hardware::ai_usage::parse_claude_jsonl_usage;
    let now = 1_700_000_000i64;
    let ts = chrono::DateTime::from_timestamp(now - 60, 0)
        .unwrap()
        .to_rfc3339();
    let msg = |id: &str| {
        format!(
            r#"{{"timestamp":"{ts}","message":{{"id":"{id}","usage":{{"input_tokens":100,"output_tokens":50,"cache_read_input_tokens":90000}}}}}}"#
        )
    };
    // Same message written for three content blocks + one other message.
    let lines = [msg("a"), msg("a"), msg("a"), msg("b")];
    let (t5, t7) = parse_claude_jsonl_usage(lines.iter().map(|s| s.as_str()), now);
    assert_eq!(t5, 300, "two messages x 150, cache reads excluded");
    assert_eq!(t7, 300);
}

/// Every built-in widget has a top-bar design that renders offscreen in both
/// themes (the export draws the default bar plus all widgets, five per bar).
#[test]
fn top_bar_widget_designs_render_in_both_themes() {
    let dir = std::env::temp_dir().join(format!("bbt-top-bar-{}", std::process::id()));
    let n = bettertaskbar::ui::widget_gallery_export::export_top_bar_widgets(&dir)
        .expect("top bar export");
    let per_theme = 1 + 4 + bettertaskbar::widgets::WIDGET_CATALOG.len().div_ceil(5);
    assert_eq!(n, per_theme * 2);
    let img = image::open(dir.join("dark").join("00-default.png")).expect("default bar png");
    assert!(
        img.width() > 2000 && img.height() > 40,
        "{}x{}",
        img.width(),
        img.height()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
