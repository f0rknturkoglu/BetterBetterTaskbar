use bettertaskbar::config::{AppSettings, EasingStyle};
use bettertaskbar::hardware::{
    AiProviderId, AiUsageService, HardwareSnapshot, MarketSnapshot, TopProcessStats,
};
use bettertaskbar::media::{MediaSnapshot, VisualizerSnapshot};
use bettertaskbar::productivity::ScreenTimeTracker;
use bettertaskbar::render::animation::{ease, SpringScalar, TweenScalar};
use bettertaskbar::widgets::focus::{CountdownState, FocusPhase, FocusTimerState, StopwatchState};
use bettertaskbar::widgets::{
    find_descriptor, format_widget_tile, WidgetDataContext, WIDGET_CATALOG,
};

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
        audio_sessions: &[],
        custom_script: &bettertaskbar::widgets::CustomScriptOutput::default(),
        custom_widget_outputs: &std::collections::HashMap::new(),
    };

    let stats_tile = format_widget_tile("SystemStats", &ctx);
    assert!(stats_tile.primary.contains("12%") || stats_tile.primary.contains("13%"));
    let audio_tile = format_widget_tile("Audio", &ctx);
    assert_eq!(audio_tile.primary, "72%");
    let qs_tile = format_widget_tile("QuickSettings", &ctx);
    assert_eq!(qs_tile.primary, "Night ON");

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
}
