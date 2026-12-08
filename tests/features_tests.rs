use bettertaskbar::automations::{AutomationEngine, AutomationTrigger};
use bettertaskbar::config::{
    AppSettings, AppTheme, AutomationSettings, DockEdge, DockLayout, DynamicSurfaceState,
    MagnificationSpeed,
};
use bettertaskbar::hardware::{
    AiProviderId, AiUsageService, HardwareSnapshot, MarketSnapshot, TopProcessStats,
};
use bettertaskbar::layout::{DockMetrics, FisheyeLayout, RectF};
use bettertaskbar::media::{MediaSnapshot, VisualizerSnapshot};
use bettertaskbar::platform::windows::{
    evaluate_dynamic_surface_state, extract_unread_badge, TrackedWindow,
};
use bettertaskbar::productivity::calendar::{parse_ics_events, CalendarEvent};
use bettertaskbar::productivity::sunrise::compute_sunrise_sunset;
use bettertaskbar::productivity::{
    parse_smart_command, NotesStore, ScreenTimeTracker, SmartCommand, TodoStore,
};
use bettertaskbar::theme::ThemeManager;
use bettertaskbar::widgets::focus::{CountdownState, FocusPhase, FocusTimerState, StopwatchState};
use bettertaskbar::widgets::{format_widget_tile, WidgetDataContext, WIDGET_CATALOG};

#[test]
fn top_edge_split_layout_and_magnification_speeds() {
    let s = AppSettings {
        edge: DockEdge::Top,
        layout: DockLayout::Split,
        ..Default::default()
    };
    let mon = RectF::new(0.0, 0.0, 1920.0, 1080.0);
    let geom = DockMetrics::compute_geometry(&s, mon, 600.0);
    assert!(geom.bar_rect.y < 60.0);
    assert!(!geom.is_vertical);

    let (slow_v, _, _) = FisheyeLayout::step_spring_with_speed(
        1.0,
        1.38,
        0.0,
        0.016,
        1.38,
        MagnificationSpeed::Slow,
    );
    let (fast_v, _, _) = FisheyeLayout::step_spring_with_speed(
        1.0,
        1.38,
        0.0,
        0.016,
        1.38,
        MagnificationSpeed::Fast,
    );
    assert!(fast_v > slow_v);
}

#[test]
fn smart_command_parses_english_turkish_math_web_and_run() {
    assert_eq!(
        parse_smart_command("volume 65"),
        Some(SmartCommand::SetVolume(0.65))
    );
    assert_eq!(
        parse_smart_command("ses 40%"),
        Some(SmartCommand::SetVolume(0.40))
    );
    assert_eq!(
        parse_smart_command("dock top"),
        Some(SmartCommand::SetDockEdge(DockEdge::Top))
    );
    assert_eq!(
        parse_smart_command("theme dark"),
        Some(SmartCommand::SetTheme(AppTheme::Dark))
    );
    assert_eq!(
        parse_smart_command("timer 10m"),
        Some(SmartCommand::StartCountdownMinutes(10))
    );
    assert_eq!(
        parse_smart_command("todo Buy milk"),
        Some(SmartCommand::AddTodo("Buy milk".into()))
    );
    assert_eq!(
        parse_smart_command("not Deploy v2"),
        Some(SmartCommand::AddNote("Deploy v2".into()))
    );
    assert_eq!(
        parse_smart_command("web: rust direct2d"),
        Some(SmartCommand::WebSearch("rust direct2d".into()))
    );
    assert_eq!(
        parse_smart_command("run: notepad"),
        Some(SmartCommand::RunCommand("notepad".into()))
    );
    match parse_smart_command("= (12 + 8) * 3 / 2") {
        Some(SmartCommand::EvaluateMath { result, .. }) => {
            assert!((result - 30.0).abs() < 1e-6);
        }
        other => panic!("Expected EvaluateMath, got {other:?}"),
    }
}

#[test]
fn productivity_stores_calendar_sunrise_and_unread_badges() {
    let dir = std::env::temp_dir().join("bt_feature_test_suite");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let mut todos = TodoStore::load_from(dir.join("todos.json"));
    let id = todos.add("Finish tests").unwrap();
    assert_eq!(todos.counts(), (0, 1));
    assert!(todos.toggle(id));
    assert_eq!(todos.counts(), (1, 1));

    let mut notes = NotesStore::load_from(dir.join("notes.json"));
    notes.add_or_update(None, "Quick architectural note");
    assert_eq!(notes.notes().len(), 1);

    let mut st = ScreenTimeTracker::load_from(dir.join("screentime.json"));
    st.record_tick("code", 120);
    assert_eq!(st.today_total_secs(), 120);
    assert_eq!(
        st.top_apps(1).first().map(|(a, _)| a.as_str()),
        Some("code")
    );

    let ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20261125T140000Z\nSUMMARY:Architecture Sync\nEND:VEVENT\nEND:VCALENDAR";
    let evs = parse_ics_events(ics, "test", 0);
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].title, "Architecture Sync");

    let sun = compute_sunrise_sunset(41.0082, 28.9784, 329, 3.0);
    assert!(sun.is_some());
    let (sr, ss) = sun.unwrap();
    assert!(sr < ss && sr > 4.0 && ss < 22.0);

    assert_eq!(extract_unread_badge("(7) Discord"), 7);
    assert_eq!(extract_unread_badge("Telegram [12]"), 12);
    assert_eq!(extract_unread_badge("Notepad"), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn automations_dynamic_surface_and_50_widgets_with_12_themes() {
    let mut engine = AutomationEngine::default();
    let cfg = AutomationSettings {
        pause_media_on_meeting: true,
        focus_mode_on_pomodoro: true,
        save_battery_on_energy_saver: true,
    };
    let ev = CalendarEvent {
        title: "Standup".into(),
        start_epoch: 1000,
        end_epoch: 2800,
        source: "test".into(),
    };
    let triggers = engine.evaluate(&cfg, false, true, FocusPhase::Work, Some(&ev), 1015);
    assert!(triggers.contains(&AutomationTrigger::PauseMedia));
    assert!(triggers.contains(&AutomationTrigger::SetFocusMode(true)));
    assert_eq!(AutomationEngine::poll_multiplier(&cfg, true), 3);

    // Dynamic Surface evaluation (per-state surface matrix)
    assert_eq!(
        evaluate_dynamic_surface_state(&[], 0, false),
        DynamicSurfaceState::Desktop
    );
    let max_win = TrackedWindow {
        hwnd_raw: 1,
        pid: 100,
        title: "Editor".into(),
        exe_path: "C:\\code.exe".into(),
        exe_name: "code.exe".into(),
        aumid: None,
        monitor_handle: 42,
        is_minimized: false,
        is_maximized: true,
        is_foreground: true,
        on_current_desktop: true,
        unread_count: 0,
        is_flashing: false,
        is_topmost: false,
        progress_pct: None,
        progress_paused: false,
    };
    assert_eq!(
        evaluate_dynamic_surface_state(std::slice::from_ref(&max_win), 42, false),
        DynamicSurfaceState::MaximizedWindow
    );
    assert_eq!(
        evaluate_dynamic_surface_state(&[max_win], 42, true),
        DynamicSurfaceState::BatterySaver
    );

    // Verify all 12 bundled themes load & 50 widgets render cleanly
    ThemeManager::install_bundled_themes();
    let themes = ThemeManager::list_themes();
    assert!(
        themes.len() >= 12,
        "Expected >= 12 themes, got {}",
        themes.len()
    );
    assert!(WIDGET_CATALOG.len() >= 55);

    let s = AppSettings::default();
    let hw = HardwareSnapshot::default();
    let top_procs = TopProcessStats::default();
    let media = MediaSnapshot::default();
    let viz = VisualizerSnapshot::default();
    let market = MarketSnapshot::default();
    let focus = FocusTimerState::new(25, 5, 4);
    let sw = StopwatchState::default();
    let cd = CountdownState::default();
    let st = ScreenTimeTracker::load_from(std::env::temp_dir().join("bt_dummy_st.json"));
    let quotas = [AiUsageService::query_provider(
        AiProviderId::Claude,
        s.antigravity_groups,
    )];
    let custom_script = bettertaskbar::widgets::CustomScriptOutput::default();
    let ctx = WidgetDataContext {
        settings: &s,
        hw: &hw,
        top_procs: &top_procs,
        brightness_pct: 75,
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
        screen_time: &st,
        todos: &[],
        notes: &[],
        calendar_events: &[],
        active_window_title: "BetterTaskbar",
        active_window_app: "bettertaskbar",
        virtual_desktop_index: 1,
        virtual_desktop_count: 1,
        clipboard_preview: "Hello Rust",
        recent_files: &[],
        audio_sessions: &[],
        custom_script: &custom_script,
        custom_widget_outputs: &std::collections::HashMap::new(),
    };

    for desc in WIDGET_CATALOG {
        let tile = format_widget_tile(desc.id, &ctx);
        assert!(!tile.primary.is_empty(), "Empty primary for {}", desc.id);
        assert!(tile.desired_width > 20.0, "Tiny width for {}", desc.id);
    }
}

#[test]
fn self_healing_heartbeat_and_crash_loop_circuit_breaker() {
    use bettertaskbar::platform::recovery::{
        heartbeat_age_secs_at, record_crash_and_allow_restart_at, write_heartbeat_at,
    };
    let dir = std::env::temp_dir().join("bt_self_heal_test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let hb = dir.join("heartbeat.txt");
    write_heartbeat_at(&hb, 1000).unwrap();
    assert_eq!(heartbeat_age_secs_at(&hb, 1005), Some(5));
    assert_eq!(heartbeat_age_secs_at(&hb, 1020), Some(20));

    let crash_log = dir.join("crash-history.txt");
    assert!(record_crash_and_allow_restart_at(&crash_log, 100, 3, 60));
    assert!(record_crash_and_allow_restart_at(&crash_log, 110, 3, 60));
    assert!(record_crash_and_allow_restart_at(&crash_log, 120, 3, 60));
    // 4th crash within 60s trips the circuit breaker
    assert!(!record_crash_and_allow_restart_at(&crash_log, 130, 3, 60));
    // Once old crashes fall outside the 60s window, restarts are allowed again
    let fresh_log = dir.join("crash-history-expired.txt");
    assert!(record_crash_and_allow_restart_at(&fresh_log, 100, 3, 60));
    assert!(record_crash_and_allow_restart_at(&fresh_log, 105, 3, 60));
    assert!(record_crash_and_allow_restart_at(&fresh_log, 200, 3, 60));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parses_claude_jsonl_token_usage_accurately() {
    use bettertaskbar::hardware::ai_usage::parse_claude_jsonl_usage;
    let now = 1_700_000_000i64;
    let recent_ts = chrono::DateTime::from_timestamp(now - 300, 0)
        .unwrap()
        .to_rfc3339();
    let old_ts = chrono::DateTime::from_timestamp(now - 40_000, 0)
        .unwrap()
        .to_rfc3339();
    let jsonl = format!(
        "{{\"timestamp\":\"{recent_ts}\",\"message\":{{\"usage\":{{\"input_tokens\":1200,\"output_tokens\":800,\"cache_creation_input_tokens\":100}}}}}}\n\
         {{\"timestamp\":\"{old_ts}\",\"message\":{{\"usage\":{{\"input_tokens\":5000,\"output_tokens\":2000}}}}}}\n"
    );
    let (tok_5h, tok_7d) = parse_claude_jsonl_usage(jsonl.lines(), now);
    assert_eq!(tok_5h, 2100);
    assert_eq!(tok_7d, 9100);
}

#[test]
fn extracts_shelllink_paths_from_jumplist_bytes() {
    use bettertaskbar::platform::jumplist::extract_shelllink_paths_from_bytes;
    let sample = b"prefix\0\0C:\\Users\\demo\\project.rs\0trailing\0D:\\Docs\\notes.md\0";
    let mut utf16 = Vec::new();
    for unit in "C:\\Work\\readme.txt\0".encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    let mut blob = sample.to_vec();
    blob.extend_from_slice(&utf16);
    let paths = extract_shelllink_paths_from_bytes(&blob);
    assert!(paths.iter().any(|p| p == "C:\\Users\\demo\\project.rs"));
    assert!(paths.iter().any(|p| p == "D:\\Docs\\notes.md"));
    assert!(paths.iter().any(|p| p == "C:\\Work\\readme.txt"));
}

#[test]
fn parses_virtual_desktop_registry_guids() {
    use bettertaskbar::platform::windows::parse_virtual_desktop_registry;
    let g1 = [1u8; 16];
    let g2 = [2u8; 16];
    let g3 = [3u8; 16];
    let mut ids = Vec::new();
    ids.extend_from_slice(&g1);
    ids.extend_from_slice(&g2);
    ids.extend_from_slice(&g3);
    assert_eq!(parse_virtual_desktop_registry(&ids, &g2), (2, 3));
    assert_eq!(parse_virtual_desktop_registry(&ids, &g3), (3, 3));
    assert_eq!(parse_virtual_desktop_registry(&[], &[]), (1, 1));
}

#[test]
fn settings_rect_clamps_inside_work_area() {
    use bettertaskbar::layout::RectF;
    use bettertaskbar::ui::settings_window::clamp_settings_rect_to_work_area;
    let wa = RectF::new(0.0, 0.0, 1920.0, 1032.0);
    let centered = clamp_settings_rect_to_work_area(wa, 960.0, 720.0);
    assert!(centered.x >= wa.x && centered.right() <= wa.right());
    assert!(centered.y >= wa.y && centered.bottom() <= wa.bottom());

    let small_wa = RectF::new(0.0, 0.0, 800.0, 600.0);
    let shrunk = clamp_settings_rect_to_work_area(small_wa, 960.0, 720.0);
    assert!(shrunk.width <= small_wa.width);
    assert!(shrunk.height <= small_wa.height);
    assert!(shrunk.x >= small_wa.x && shrunk.bottom() <= small_wa.bottom());
}

#[test]
fn quick_settings_button_enabled_by_default() {
    let s = AppSettings::default();
    assert!(s.show_quick_settings_button);
}

#[test]
fn turkish_localization_resolves_new_ui_keys() {
    use bettertaskbar::config::Localization;
    let loc = Localization::new("tr-TR");
    assert_eq!(loc.get("QuickSettings"), "Hızlı Ayarlar");
    assert_eq!(loc.get("ReleaseToUnpin"), "Bırak ve Sabitlemeyi Kaldır");
    assert_eq!(loc.get("GroupStartupRecovery"), "Başlangıç ve kurtarma");
    assert!(!loc.get("LauncherPlaceholder").is_empty());
}

#[test]
fn parses_gemini_chat_tokens_accurately() {
    use bettertaskbar::hardware::ai_usage::parse_gemini_chat_tokens;
    let sample = r#"{
        "messages": [
            { "totalTokenCount": 1200 },
            { "tokens": { "input": 300, "output": 200, "thoughts": 100, "cached": 50 } }
        ]
    }"#;
    assert_eq!(parse_gemini_chat_tokens(sample), 1850);
}

#[test]
fn running_app_group_propagates_flashing_flag() {
    use bettertaskbar::platform::windows::project_running_apps;
    let mut s = AppSettings::default();
    s.pin_order.clear();
    s.group_app_windows = true;
    let w1 = TrackedWindow {
        hwnd_raw: 101,
        pid: 500,
        title: "Chat - Idle".into(),
        exe_path: "C:\\Apps\\chat.exe".into(),
        exe_name: "chat.exe".into(),
        aumid: None,
        monitor_handle: 1,
        is_minimized: false,
        is_maximized: false,
        is_foreground: false,
        on_current_desktop: true,
        unread_count: 0,
        is_flashing: false,
        is_topmost: false,
        progress_pct: None,
        progress_paused: false,
    };
    let mut w2 = w1.clone();
    w2.hwnd_raw = 102;
    w2.is_flashing = true;
    let groups = project_running_apps(&[w1, w2], &s, None);
    assert_eq!(groups.len(), 1);
    assert!(groups[0].has_flashing);
}

#[test]
fn extracts_title_progress_and_paused_state() {
    use bettertaskbar::platform::windows::extract_title_progress;
    assert_eq!(
        extract_title_progress("Downloading 45% - Browser"),
        Some((0.45, false))
    );
    assert_eq!(
        extract_title_progress("[72%] Building (Paused)"),
        Some((0.72, true))
    );
    assert_eq!(extract_title_progress("Notepad"), None);
}

#[test]
fn smart_command_parses_competitor_window_and_tool_commands() {
    assert_eq!(
        parse_smart_command("pin"),
        Some(SmartCommand::ToggleAlwaysOnTop)
    );
    assert_eq!(
        parse_smart_command("snap left"),
        Some(SmartCommand::SnapWindow { left: true })
    );
    assert_eq!(
        parse_smart_command("sağa yasla"),
        Some(SmartCommand::SnapWindow { left: false })
    );
    assert_eq!(
        parse_smart_command("screenshot"),
        Some(SmartCommand::TakeScreenshot)
    );
    assert_eq!(
        parse_smart_command("renk"),
        Some(SmartCommand::PickScreenColor)
    );
}

#[test]
fn widget_catalog_includes_screenshot_and_color_picker() {
    use bettertaskbar::widgets::find_descriptor;
    assert!(WIDGET_CATALOG.len() >= 53);
    assert!(find_descriptor("Screenshot").is_some());
    assert!(find_descriptor("ColorPicker").is_some());
}

#[test]
fn pure_white_theme_defines_visible_widget_cards() {
    let raw = include_str!("../assets/themes/pure-white/widgets/pack.json");
    assert!(raw.contains("\"WidgetCard\""));
    assert!(raw.contains("\"WidgetCardHover\""));
}

#[test]
fn smart_command_parses_powertoys_commands() {
    assert_eq!(
        parse_smart_command("powertoys"),
        Some(SmartCommand::OpenPowerToys)
    );
    assert_eq!(
        parse_smart_command("fancyzones"),
        Some(SmartCommand::PowerToysFancyZones)
    );
    assert_eq!(
        parse_smart_command("ocr"),
        Some(SmartCommand::PowerToysTextExtractor)
    );
    assert_eq!(
        parse_smart_command("cetvel"),
        Some(SmartCommand::PowerToysScreenRuler)
    );
}

#[test]
fn widget_catalog_includes_powertoys_hub() {
    use bettertaskbar::widgets::find_descriptor;
    assert!(WIDGET_CATALOG.len() >= 54);
    let pt = find_descriptor("PowerToys").expect("PowerToys Hub widget missing");
    assert_eq!(pt.label_key, "PowerToys Hub");
}

#[test]
fn turkish_settings_rows_and_branding_localized() {
    let loc = bettertaskbar::config::Localization::new("tr-TR");
    assert_eq!(loc.get("AppTitle"), "BetterBetterTaskBar");
    assert_eq!(loc.get("SettingsTitle"), "BBTaskbar Ayarları");
    assert_ne!(loc.get("PowerToysHub"), "PowerToysHub");
    assert_eq!(loc.get("RestoreWindow"), "Geri Yükle");
    assert_eq!(
        loc.get("SetTitle_replace_native"),
        "Windows Görev Çubuğunu Değiştir"
    );
    assert_eq!(
        loc.get("SetTitle_self_heal"),
        "Kendi Kendini İyileştirme (Çökme ve Donma Gözetçisi)"
    );
    assert_eq!(loc.get("GroupFlyout"), "Açılır pencere");
}

#[test]
fn embedded_app_icon_is_valid_multi_size_ico() {
    let ico = include_bytes!("../assets/bbtaskbar.ico");
    assert!(ico.len() > 1000);
    // ICONDIR: reserved=0, type=1, count >= 4 (16, 32, 48, 256)
    let ico_type = u16::from_le_bytes([ico[2], ico[3]]);
    let ico_count = u16::from_le_bytes([ico[4], ico[5]]);
    assert_eq!(ico_type, 1);
    assert!(ico_count >= 4);
    let hicon = bettertaskbar::platform::app_icon::load_app_hicon(32);
    assert!(!hicon.is_invalid());
}

#[test]
fn grok_and_glm_providers_return_structured_quota() {
    let flags = AppSettings::default().antigravity_groups;
    let grok = AiUsageService::query_provider(AiProviderId::Grok, flags);
    assert_eq!(grok.provider, AiProviderId::Grok);
    assert!(!grok.reset_countdown.is_empty());

    let glm = AiUsageService::query_provider(AiProviderId::Glm, flags);
    assert_eq!(glm.provider, AiProviderId::Glm);
    assert!(!glm.reset_countdown.is_empty());
}

#[test]
fn tray_dedup_and_helper_filter_collapse_duplicates_and_crashpad() {
    use bettertaskbar::platform::tray::{
        clean_tray_title, dedupe_tray_items, is_helper_or_system_exe, TrayAppItem,
    };
    assert!(is_helper_or_system_exe(
        "c:\\program files (x86)\\steam\\bin\\cef\\cef.win64\\steamwebhelper.exe",
        "steamwebhelper.exe"
    ));
    assert!(is_helper_or_system_exe(
        "c:\\users\\furka\\appdata\\local\\ardia\\crashpad_handler.exe",
        "crashpad_handler.exe"
    ));
    assert!(!is_helper_or_system_exe(
        "c:\\program files (x86)\\steam\\steam.exe",
        "steam.exe"
    ));
    assert_eq!(
        clean_tray_title("Steam - synchronizing", "steam.exe"),
        "Steam"
    );

    let dupes = vec![
        TrayAppItem {
            id: "path:c:\\apps\\claude.exe".into(),
            title: "Claude".into(),
            exe_path: "C:\\Apps\\claude.exe".into(),
            exe_name: "claude.exe".into(),
            pid: 100,
            hwnd_raw: 1,
            u_id: 0,
            callback_msg: 0,
            notify_version: 0,
        },
        TrayAppItem {
            id: "path:c:\\apps\\claude.exe".into(),
            title: "Claude".into(),
            exe_path: "c:\\apps\\Claude.exe".into(),
            exe_name: "claude.exe".into(),
            pid: 101,
            hwnd_raw: 2,
            u_id: 0,
            callback_msg: 0,
            notify_version: 0,
        },
        TrayAppItem {
            id: "path:c:\\program files (x86)\\steam\\steam.exe".into(),
            title: "Steam".into(),
            exe_path: "C:\\Program Files (x86)\\Steam\\steam.exe".into(),
            exe_name: "steam.exe".into(),
            pid: 200,
            hwnd_raw: 3,
            u_id: 0,
            callback_msg: 0,
            notify_version: 0,
        },
    ];
    let out = dedupe_tray_items(dupes);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].title, "Claude");
    assert_eq!(out[1].title, "Steam");
}

#[test]
fn expand_known_folder_resolves_steam_program_files_guid() {
    use bettertaskbar::platform::tray::expand_known_folder_path;
    let expanded =
        expand_known_folder_path("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\\Steam\\steam.exe");
    assert!(
        !expanded.starts_with('{'),
        "GUID prefix was not expanded: {expanded}"
    );
    assert!(expanded.ends_with("Steam\\steam.exe"));
}

#[test]
fn appbar_work_area_adds_clearance_for_toasts_above_floating_dock() {
    use bettertaskbar::layout::RectF;
    use bettertaskbar::platform::taskbar::compute_appbar_rect;
    let mon = RectF::new(0.0, 0.0, 1920.0, 1080.0);
    // Floating dock with 6px bottom gap: y=1022, h=52 -> bottom=1074
    let floating_bar = RectF::new(400.0, 1022.0, 1120.0, 52.0);
    let (_, rc_float) = compute_appbar_rect(DockEdge::Bottom, floating_bar, mon, true);
    assert_eq!(rc_float[1], 1018); // 4px above bar.y so toasts never touch dock

    // Flush dock: y=1032, h=48 -> bottom=1080
    let flush_bar = RectF::new(0.0, 1032.0, 1920.0, 48.0);
    let (_, rc_flush) = compute_appbar_rect(DockEdge::Bottom, flush_bar, mon, true);
    assert_eq!(rc_flush[1], 1030); // 2px clearance above flush bar
}

#[test]
fn autohide_trigger_zone_and_overlap_detection_work() {
    use bettertaskbar::config::AutoHideMode;
    use bettertaskbar::layout::{
        pointer_hits_trigger_zone, rects_overlap, AutoHideController, AutoHideState, RectF,
    };

    let mon = RectF::new(0.0, 0.0, 1920.0, 1080.0);
    assert!(pointer_hits_trigger_zone(
        DockEdge::Bottom,
        mon,
        960.0,
        1078.0,
        6.0
    ));
    assert!(!pointer_hits_trigger_zone(
        DockEdge::Bottom,
        mon,
        960.0,
        1040.0,
        6.0
    ));
    assert!(rects_overlap(
        RectF::new(0.0, 0.0, 1920.0, 1040.0),
        RectF::new(400.0, 1020.0, 1120.0, 54.0)
    ));
    assert!(!rects_overlap(
        RectF::new(0.0, 0.0, 1920.0, 1000.0),
        RectF::new(400.0, 1020.0, 1120.0, 54.0)
    ));

    let mut ctrl = AutoHideController {
        active_window_overlaps: true,
        ..Default::default()
    };
    assert_eq!(ctrl.evaluate(AutoHideMode::Smart), AutoHideState::Hidden);
    ctrl.pointer_in_trigger_zone = true;
    assert_eq!(ctrl.evaluate(AutoHideMode::Smart), AutoHideState::Visible);
    ctrl.pointer_in_trigger_zone = false;
    ctrl.active_window_overlaps = false;
    assert_eq!(ctrl.evaluate(AutoHideMode::Smart), AutoHideState::Visible);
    assert_eq!(ctrl.evaluate(AutoHideMode::Always), AutoHideState::Hidden);
}

#[test]
fn clear_surface_mode_resolves_fully_transparent_and_localized() {
    use bettertaskbar::config::{Localization, SurfaceBackground, SurfaceKind};
    let mut s = AppSettings::default();
    s.dock_surface.background = SurfaceBackground::None;
    let tokens = ThemeManager::tokens_for(&s);
    let (top, bot, border, bt, vis) = tokens.resolve_surface_colors(&s, SurfaceKind::Dock);
    assert!(!vis);
    assert_eq!(top.a, 0.0);
    assert_eq!(bot.a, 0.0);
    assert_eq!(border.a, 0.0);
    assert_eq!(bt, 0.0);

    let parsed: SurfaceBackground = serde_json::from_str("\"Transparent\"").unwrap();
    assert_eq!(parsed, SurfaceBackground::None);
    let parsed_clear: SurfaceBackground = serde_json::from_str("\"Clear\"").unwrap();
    assert_eq!(parsed_clear, SurfaceBackground::None);

    let loc = Localization::new("tr-TR");
    assert_eq!(loc.get("SurfaceClear"), "Tamamen Şeffaf");
}

#[test]
fn transparent_mode_makes_widget_popups_sheer_glass() {
    use bettertaskbar::config::{SurfaceBackground, SurfaceKind};
    let mut s = AppSettings::default();
    s.dock_surface.background = SurfaceBackground::None;
    let tokens = ThemeManager::tokens_for(&s);
    assert!(tokens.widget_card.a <= 0.22);

    let (top, bot, _, bt, vis) = tokens.resolve_surface_colors(&s, SurfaceKind::Menu);
    assert!(vis);
    assert!(top.a > 0.0 && top.a <= 0.20);
    assert!(bot.a > 0.0 && bot.a <= 0.15);
    assert!(bt > 0.0);
}

#[test]
fn autohide_slide_rect_moves_smoothly_off_edge() {
    use bettertaskbar::layout::{DockMetrics, RectF};
    use bettertaskbar::ui::dock_window::autohide_slid_rect;
    let s = AppSettings::default();
    let g = DockMetrics::compute_geometry(&s, RectF::new(0.0, 0.0, 1920.0, 1080.0), 900.0);
    let r0 = autohide_slid_rect(&g, DockEdge::Bottom, 0.0);
    let r_mid = autohide_slid_rect(&g, DockEdge::Bottom, 0.5);
    let r1 = autohide_slid_rect(&g, DockEdge::Bottom, 1.0);
    assert_eq!(r0, g.window_rect);
    assert!(r_mid.y > r0.y);
    assert!(r1.y > r_mid.y);
    assert!(g.bar_rect.y + (r1.y - r0.y) > 1080.0);
    let r_top = autohide_slid_rect(&g, DockEdge::Top, 1.0);
    assert!(r_top.y < g.window_rect.y);
}

#[test]
fn custom_script_parses_json_plain_and_generates_ai_prompt() {
    use bettertaskbar::widgets::{ai_widget_prompt, parse_custom_script_output};

    let json_out = parse_custom_script_output(
        r#"{"primary":"BTC $98k","secondary":"+2.4%","progress":0.75,"tooltip":"Binance"}"#,
    );
    assert_eq!(json_out.primary, "BTC $98k");
    assert_eq!(json_out.secondary, "+2.4%");
    assert_eq!(json_out.progress, Some(0.75));
    assert_eq!(json_out.tooltip, "Binance");

    let plain_out = parse_custom_script_output("42ms\nping 1.1.1.1");
    assert_eq!(plain_out.primary, "42ms");
    assert_eq!(plain_out.secondary, "ping 1.1.1.1");
    assert_eq!(plain_out.progress, None);

    let prompt_tr = ai_widget_prompt(true);
    let prompt_en = ai_widget_prompt(false);
    assert!(prompt_tr.contains("ConvertTo-Json"));
    assert!(prompt_en.contains("ConvertTo-Json"));
}

#[test]
fn per_app_surface_rules_parse_format_and_override_dock() {
    use bettertaskbar::config::{
        format_app_surface_rules, parse_app_surface_rules, DynamicSurfaceState, SurfaceBackground,
    };

    let rules = parse_app_surface_rules(
        "code.exe=Solid:95:#1E1E2E, steam.exe=None:0, chrome.exe=Glass:65:#101828",
    );
    assert_eq!(rules.len(), 3);
    assert_eq!(rules[0].process_name, "code.exe");
    assert_eq!(rules[0].background, SurfaceBackground::Solid);
    assert!((rules[0].opacity - 0.95).abs() < 0.01);
    assert!(rules[0]
        .tint_hex
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("#1E1E2E")));
    assert_eq!(rules[1].background, SurfaceBackground::None);
    assert_eq!(rules[2].background, SurfaceBackground::Glass);

    let rt = format_app_surface_rules(&rules);
    assert!(rt
        .to_ascii_lowercase()
        .contains("code.exe=solid:95:#1e1e2e"));

    let mut s = AppSettings::default();
    s.dock_surface.background = SurfaceBackground::None;
    s.clear_window_hint_opacity = 0.30;
    s.app_surface_rules = rules;
    let tokens = ThemeManager::tokens_for(&s);

    // Clear desktop => invisible
    let (_, _, _, _, vis_desk, hint_desk) =
        tokens.resolve_dock_surface_with_rules(&s, DynamicSurfaceState::Desktop, "explorer.exe");
    assert!(!vis_desk && !hint_desk);

    // Clear + normal overlapping window => uses clear_window_hint_opacity
    let (top_ov, _, _, _, vis_ov, hint_ov) = tokens.resolve_dock_surface_with_rules(
        &s,
        DynamicSurfaceState::NormalWindow,
        "notepad.exe",
    );
    assert!(!vis_ov && hint_ov);
    assert!((top_ov.a - 0.30).abs() < 0.02);

    // Per-app rule for code.exe => forces Solid (opaque)
    let (top_code, _, _, _, vis_code, _) =
        tokens.resolve_dock_surface_with_rules(&s, DynamicSurfaceState::NormalWindow, "Code.exe");
    assert!(vis_code);
    assert!((top_code.a - 1.0).abs() < 0.01);

    // Per-app rule for chrome.exe => forces Glass:65
    let (top_chrome, _, _, _, vis_chrome, _) =
        tokens.resolve_dock_surface_with_rules(&s, DynamicSurfaceState::NormalWindow, "chrome.exe");
    assert!(vis_chrome);
    assert!((top_chrome.a - 0.65).abs() < 0.02);
}

#[test]
fn github_updater_semver_and_json_parsing() {
    use bettertaskbar::platform::updater::{is_newer_version, parse_github_release_json};

    assert!(is_newer_version("0.1.0", "v0.2.0"));
    assert!(is_newer_version("0.1.0", "0.1.1"));
    assert!(!is_newer_version("0.2.0", "v0.1.9"));
    assert!(!is_newer_version("0.1.0", "0.1.0"));

    let sample = r#"{
        "tag_name": "v0.2.0",
        "html_url": "https://github.com/f0rknturkoglu/BetterBetterTaskbar/releases/tag/v0.2.0",
        "body": "Release notes",
        "assets": [
            {
                "name": "bettertaskbar-windows-x64.exe",
                "browser_download_url": "https://github.com/f0rknturkoglu/BetterBetterTaskbar/releases/download/v0.2.0/bettertaskbar.exe"
            }
        ]
    }"#;
    let rel = parse_github_release_json(sample).expect("parse release json");
    assert_eq!(rel.version, "0.2.0");
    assert!(rel.exe_download_url.is_some());
}

#[test]
fn updater_status_messages_staging_and_swap() {
    use bettertaskbar::platform::updater::{
        ensure_replaceable, release_status_error, staged_update_path, swap_binary,
    };

    assert_eq!(release_status_error(200), None);
    assert!(release_status_error(404)
        .unwrap()
        .contains("No published release"));
    assert!(release_status_error(403).unwrap().contains("rate limit"));
    assert!(release_status_error(500).unwrap().contains("500"));

    // A hostile tag can't walk out of %TEMP%.
    let p = staged_update_path("../../evil\0.2.0");
    assert_eq!(p.parent(), Some(std::env::temp_dir().as_path()));
    assert!(p
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("bbtaskbar-update-"));

    let dir = std::env::temp_dir().join(format!("bbt-swap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("bettertaskbar.exe");
    let staged = dir.join("staged.exe");
    std::fs::write(&target, b"old").unwrap();
    std::fs::write(&staged, b"new").unwrap();
    ensure_replaceable(&target).expect("temp dir is writable");
    swap_binary(&staged, &target).expect("swap");
    assert_eq!(std::fs::read(&target).unwrap(), b"new");
    assert!(!target.with_extension("exe.bak").exists());

    // A missing staged file leaves the old binary in place.
    std::fs::remove_file(&staged).unwrap();
    assert!(swap_binary(&staged, &target).is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"new");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Hits GitHub: `cargo test -- --ignored live_github_release` downloads the latest release's
/// exe through the real updater path and checks it against SHA256SUMS.txt.
#[test]
#[ignore]
fn live_github_release_downloads_and_verifies() {
    use bettertaskbar::platform::updater::{check_latest_release, download_and_stage_update};
    let rel = check_latest_release().expect("latest release");
    let staged = download_and_stage_update(&rel).expect("download + SHA-256");
    let bytes = std::fs::read(&staged).unwrap();
    assert!(bytes.starts_with(b"MZ"));
    println!(
        "LIVE_RELEASE {} -> {} ({} bytes)",
        rel.version,
        staged.display(),
        bytes.len()
    );
    let _ = std::fs::remove_file(staged);
}

#[test]
fn tray_hidden_hwnd_finder_handles_zero_and_current_pid() {
    use bettertaskbar::platform::tray::find_app_hidden_hwnd;
    assert_eq!(find_app_hidden_hwnd(0), 0);
}

#[test]
fn sha256_and_sums_parser_match_rfc6234() {
    use bettertaskbar::platform::updater::{parse_sha256sums, sha256_hex};

    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let sums =
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  bettertaskbar.exe\n";
    assert_eq!(
        parse_sha256sums(sums, "bettertaskbar.exe").as_deref(),
        Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
    assert_eq!(parse_sha256sums(sums, "missing.exe"), None);
}

#[test]
fn custom_script_json_v2_parses_state_and_color() {
    use bettertaskbar::widgets::custom_script::parse_custom_script_output;

    let out = parse_custom_script_output(
        r##"{"text":"3 PRs","tooltip":"GitHub","state":"warning","color":"#F59E0BFF"}"##,
    );
    assert_eq!(out.primary, "3 PRs");
    assert_eq!(out.tooltip, "GitHub");
    assert_eq!(out.state.as_deref(), Some("warning"));
    assert_eq!(out.color_hex.as_deref(), Some("#F59E0BFF"));
}

#[test]
fn destlist_parser_handles_empty_and_short_buffers() {
    use bettertaskbar::platform::jumplist::parse_destlist_bytes;

    assert!(parse_destlist_bytes(&[]).is_empty());
    assert!(parse_destlist_bytes(&[1, 0, 0, 0, 0, 0, 0, 0]).is_empty());
}

#[test]
fn media_session_selector_prefers_playing_over_paused_tab() {
    use bettertaskbar::media::smtc::{
        select_preferred_session_index, MediaPlaybackState, MediaRepeatMode, MediaSessionInfo,
    };

    let make = |id: &str, status: MediaPlaybackState| MediaSessionInfo {
        id: id.into(),
        player_name: id.into(),
        title: id.into(),
        artist: String::new(),
        album: String::new(),
        status,
        is_shuffle: false,
        repeat_mode: MediaRepeatMode::None,
        can_play_pause: true,
        can_next: true,
        can_prev: true,
        can_seek: false,
        position_sec: 0.0,
        duration_sec: 0.0,
        thumbnail_rgba: None,
        dominant_accent: None,
    };

    let sessions = vec![
        make("msedge.exe", MediaPlaybackState::Paused),
        make("Spotify.exe", MediaPlaybackState::Playing),
    ];
    assert_eq!(
        select_preferred_session_index(&sessions, "", "msedge.exe", true),
        1
    );
    assert_eq!(
        select_preferred_session_index(&sessions, "msedge", "Spotify.exe", true),
        0
    );
}

#[test]
fn app_surface_rules_parse_glob_rrggbbaa_and_hide() {
    use bettertaskbar::config::settings::{
        format_app_surface_rules, parse_app_surface_rules, SurfaceBackground,
    };

    let rules = parse_app_surface_rules(
        "code.exe|*BetterTaskbar*=glass:85:#112233CC, cyberpunk2077.exe=none:hide",
    );
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[0].background, SurfaceBackground::Glass);
    assert_eq!(rules[0].tint_hex.as_deref(), Some("#112233CC"));
    assert!(rules[0].matches_window("Code.exe", "main.rs - BetterTaskbar - Visual Studio Code"));
    assert!(!rules[0].matches_window("Code.exe", "Other Project"));
    assert!(rules[1].force_hide);
    assert!(format_app_surface_rules(&rules).contains("hide"));
}

#[test]
fn liquid_glass_sdf_refraction_and_dual_bar_metrics() {
    use bettertaskbar::layout::metrics::{DockMetrics, RectF};
    use bettertaskbar::render::liquid_glass::compute_sdf_refraction_uv;
    use bettertaskbar::theme::wallpaper::extract_vibrant_accent_from_rgba;

    let center = compute_sdf_refraction_uv((0.5, 0.5), (800.0, 56.0), 18.0, 0.12);
    let edge = compute_sdf_refraction_uv((0.02, 0.05), (800.0, 56.0), 18.0, 0.12);
    assert!((center.0 - 0.5).abs() <= 0.05);
    assert!((edge.0 - 0.02).abs() > 0.0001 || (edge.1 - 0.05).abs() > 0.0001);

    let mon = RectF {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };
    let (top, bottom, work) = DockMetrics::compute_dual_bar_work_areas(mon, 34.0, 64.0);
    assert!((top.height - 34.0).abs() < 0.01);
    assert!((bottom.height - 64.0).abs() < 0.01);
    assert!((work.y - 34.0).abs() < 0.01);
    assert!((work.height - (1080.0 - 34.0 - 64.0)).abs() < 0.01);

    let mut rgba = Vec::with_capacity(4 * 4 * 4);
    for _ in 0..16 {
        rgba.extend_from_slice(&[24, 130, 246, 255]);
    }
    assert!(extract_vibrant_accent_from_rgba(&rgba, 4, 4).is_some());
}

#[test]
fn liquid_glass_wallpaper_layout_blur_and_bevel_profile() {
    use bettertaskbar::render::liquid_glass::{
        box_blur_rgba, compute_sdf_refraction_uv, sd_rounded_box, wallpaper_display_rect,
        WallpaperFit,
    };

    // Fill covers the monitor and crops the overflow symmetrically.
    let mon = (0.0, 0.0, 1920.0, 1080.0);
    let (x, y, w, h) = wallpaper_display_rect(WallpaperFit::Fill, (1000, 1000), mon, mon);
    assert!((w - 1920.0).abs() < 0.01 && (h - 1920.0).abs() < 0.01);
    assert!((x - 0.0).abs() < 0.01 && (y + 420.0).abs() < 0.01);
    // Fit letterboxes instead.
    let (_, fy, fw, fh) = wallpaper_display_rect(WallpaperFit::Fit, (3840, 1600), mon, mon);
    assert!((fw - 1920.0).abs() < 0.01 && (fh - 800.0).abs() < 0.01 && fy > 0.0);
    // Span uses the virtual screen, not the monitor.
    let virt = (0.0, 0.0, 3840.0, 1080.0);
    let (_, _, sw, _) = wallpaper_display_rect(WallpaperFit::Span, (3840, 1080), mon, virt);
    assert!((sw - 3840.0).abs() < 0.01);
    assert_eq!(WallpaperFit::from_registry(10, false), WallpaperFit::Fill);
    assert_eq!(WallpaperFit::from_registry(6, false), WallpaperFit::Fit);
    assert_eq!(WallpaperFit::from_registry(0, true), WallpaperFit::Tile);
    assert_eq!(WallpaperFit::from_dwpos(5), WallpaperFit::Span);

    // Box blur keeps flat colour flat and softens a hard edge.
    let (bw, bh) = (16usize, 4usize);
    let mut img = vec![0u8; bw * bh * 4];
    for y in 0..bh {
        for x in 0..bw {
            let v = if x < bw / 2 { 0 } else { 255 };
            img[(y * bw + x) * 4..(y * bw + x) * 4 + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    box_blur_rgba(&mut img, bw, bh, 2);
    let at = |x: usize| img[(bw + x) * 4];
    assert_eq!(at(0), 0);
    assert_eq!(at(bw - 1), 255);
    assert!(at(bw / 2 - 1) > 0 && at(bw / 2) < 255);
    assert_eq!(img[3], 255);

    // SDF sign and arc lens: flat face untouched, rim mirrors content from further in.
    assert!(sd_rounded_box((0.0, 0.0), (100.0, 30.0), 20.0) < 0.0);
    assert!(sd_rounded_box((120.0, 0.0), (100.0, 30.0), 20.0) > 0.0);
    let body = compute_sdf_refraction_uv((0.5, 0.5), (900.0, 70.0), 24.0, 0.6);
    assert!((body.0 - 0.5).abs() < 1e-4 && (body.1 - 0.5).abs() < 1e-4);
    let rim = compute_sdf_refraction_uv((0.5, 0.03), (900.0, 70.0), 24.0, 0.6);
    assert!(
        rim.1 > 0.2,
        "top rim should sample from well inside the glass: {rim:?}"
    );

    // macOS's measured lens (A = r, H = r/2): the source distance from the edge,
    // d + shift(d), folds from ~r at the rim to a minimum and is identity past r/2.
    use bettertaskbar::render::liquid_glass::{
        arc_lens_shift, glass_tone, lens_amount, lens_depth,
    };
    let r = 27.0;
    let (a, depth) = (lens_amount(r, 0.6), lens_depth(r));
    assert!((arc_lens_shift(0.0, a, depth) - 1.01 * r).abs() < 1e-3);
    assert!(arc_lens_shift(depth, a, depth).abs() < 1e-4);
    let src = |d: f32| d + arc_lens_shift(d, a, depth);
    assert!(src(0.0) > src(4.0) && src(4.0) > src(7.0) - 0.6 && src(12.0) > src(7.0));
    // Tone under white glyphs: black lifts to ~32, white is capped (155), no inversion.
    assert!((glass_tone(0.0, true) * 255.0 - 30.0).abs() < 0.5);
    assert!((glass_tone(1.0, true) * 255.0 - 155.0).abs() < 0.5);
    assert!(glass_tone(0.5, true) > glass_tone(0.25, true));
    assert!(glass_tone(0.0, false) > glass_tone(0.0, true));
}

#[test]
fn disconnected_bluetooth_headphones_drop_their_stale_battery_level() {
    use bettertaskbar::hardware::bluetooth_devices::BtDevice;
    use bettertaskbar::hardware::wireless_battery::battery_node_is_connected;
    let paired = vec![
        BtDevice::named("soundcore Q30", false),
        BtDevice::named("MX Master 3S", true),
    ];
    // Paired but disconnected: Windows still reports yesterday's level; hide it.
    assert!(!battery_node_is_connected("soundcore Q30", &paired));
    assert!(battery_node_is_connected("MX Master 3S", &paired));
    // BLE peripherals are not in the classic list; their node vanishes on its own.
    assert!(battery_node_is_connected("Pixel Buds Pro", &paired));
    let reconnected = vec![BtDevice::named("soundcore Q30", true)];
    assert!(battery_node_is_connected("soundcore Q30", &reconnected));
}

#[test]
fn liquid_glass_untouched_v01_defaults_migrate_to_retuned_shader() {
    let mut s = AppSettings {
        liquid_glass_refraction: 0.35,
        liquid_glass_dispersion: 0.25,
        ..Default::default()
    };
    s.validate();
    assert!((s.liquid_glass_refraction - 0.6).abs() < 1e-6);
    assert!(s.liquid_glass_dispersion.abs() < 1e-6);
    assert!((s.liquid_glass_frost - 0.06).abs() < 1e-6);

    // A value the user picked with the new sliders is left alone.
    let mut t = AppSettings {
        liquid_glass_refraction: 0.35,
        liquid_glass_dispersion: 0.8,
        liquid_glass_frost: 2.0,
        ..Default::default()
    };
    t.validate();
    assert!((t.liquid_glass_refraction - 0.35).abs() < 1e-6);
    assert!((t.liquid_glass_frost - 1.0).abs() < 1e-6);
}

#[test]
fn liquid_glass_untouched_frost_migrates_once_and_chosen_values_stay() {
    use bettertaskbar::config::{LIQUID_GLASS_DEFAULT_FROST, LIQUID_GLASS_TUNING};
    let load = |json: &str| {
        let mut s: AppSettings = serde_json::from_str(json).unwrap();
        s.validate();
        s
    };
    // A file from before the marker with the old untouched defaults: clearer glass.
    let old = load(
        r#"{"liquid_glass_refraction":0.6,"liquid_glass_dispersion":0.0,"liquid_glass_frost":0.15}"#,
    );
    assert!((old.liquid_glass_frost - LIQUID_GLASS_DEFAULT_FROST).abs() < 1e-6);
    assert_eq!(old.liquid_glass_tuning, LIQUID_GLASS_TUNING);

    // Values the user picked are kept (only the marker is added).
    let chosen = load(
        r#"{"liquid_glass_refraction":0.8,"liquid_glass_dispersion":0.0,"liquid_glass_frost":0.15}"#,
    );
    assert!((chosen.liquid_glass_frost - 0.15).abs() < 1e-6);
    assert!((chosen.liquid_glass_refraction - 0.8).abs() < 1e-6);
    let chosen_frost = load(r#"{"liquid_glass_frost":0.4}"#);
    assert!((chosen_frost.liquid_glass_frost - 0.4).abs() < 1e-6);

    // Once migrated, choosing 15 % frost again is respected.
    let again = load(&format!(
        r#"{{"liquid_glass_frost":0.15,"liquid_glass_tuning":{LIQUID_GLASS_TUNING}}}"#
    ));
    assert!((again.liquid_glass_frost - 0.15).abs() < 1e-6);

    // Fresh installs start on the current tuning.
    let fresh = AppSettings::default();
    assert!((fresh.liquid_glass_frost - LIQUID_GLASS_DEFAULT_FROST).abs() < 1e-6);
    assert_eq!(fresh.liquid_glass_tuning, LIQUID_GLASS_TUNING);
}

#[test]
fn liquid_glass_tone_is_full_only_where_glyphs_need_it() {
    use bettertaskbar::render::liquid_glass::{
        dock_glass_tint, glass_tone_strength, GlassAdapt, DOCK_GLASS_TONE_DARK,
        DOCK_GLASS_TONE_LIGHT,
    };
    // White glyphs: a bright page gets the whole cap, a dark page keeps its depth.
    assert!((glass_tone_strength(1.0, true, DOCK_GLASS_TONE_DARK) - 1.0).abs() < 1e-6);
    let dark_floor = glass_tone_strength(0.0, true, DOCK_GLASS_TONE_DARK);
    assert!((dark_floor - DOCK_GLASS_TONE_DARK).abs() < 1e-6);
    // Dark glyphs: the mirror image.
    assert!((glass_tone_strength(0.0, false, DOCK_GLASS_TONE_LIGHT) - 1.0).abs() < 1e-6);
    let light_floor = glass_tone_strength(1.0, false, DOCK_GLASS_TONE_LIGHT);
    assert!((light_floor - DOCK_GLASS_TONE_LIGHT).abs() < 1e-6);
    assert!(glass_tone_strength(0.7, true, 0.5) > glass_tone_strength(0.3, true, 0.5));
    // The dock's tint stays a whisper so the wallpaper shows through.
    assert!(dock_glass_tint(true, 1.0)[3] <= 0.02);
    assert!(dock_glass_tint(false, 1.0)[3] <= 0.05);
    assert_eq!(
        GlassAdapt::dock(true),
        GlassAdapt::Dark(DOCK_GLASS_TONE_DARK)
    );
    assert_eq!(
        GlassAdapt::dock(false),
        GlassAdapt::Light(DOCK_GLASS_TONE_LIGHT)
    );
}

#[test]
fn top_bar_phase1_defaults_and_roundtrip() {
    use bettertaskbar::config::{
        AppSettings, TopBarClockPosition, TopBarConfig, TopBarStartAction,
    };

    let def = TopBarConfig::default();
    assert_eq!(def.start_action, TopBarStartAction::SystemMenu);
    assert_eq!(def.clock_position, TopBarClockPosition::Right);
    assert!(def.show_app_menus);
    assert!(def.show_app_icon);
    assert!(def.show_search);

    let legacy: AppSettings =
        serde_json::from_str(r#"{"top_bar":{"enabled":true,"height_px":36}}"#).unwrap();
    assert!(legacy.top_bar.enabled);
    assert_eq!(legacy.top_bar.height_px, 36.0);
    assert_eq!(legacy.top_bar.start_action, TopBarStartAction::SystemMenu);
    assert_eq!(legacy.top_bar.clock_position, TopBarClockPosition::Right);
    assert!(legacy.top_bar.show_app_menus);
    assert!(legacy.top_bar.show_app_icon);
    assert!(legacy.top_bar.show_search);

    let mut modified = AppSettings::default();
    modified.top_bar.start_action = TopBarStartAction::WindowsStart;
    modified.top_bar.clock_position = TopBarClockPosition::Center;
    modified.top_bar.show_app_menus = false;
    modified.top_bar.show_app_icon = false;
    modified.top_bar.show_search = false;
    let json = serde_json::to_string(&modified).unwrap();
    let rt: AppSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(rt.top_bar, modified.top_bar);
}

#[test]
fn top_bar_friendly_app_title_and_tr_localization() {
    use bettertaskbar::config::Localization;
    use bettertaskbar::ui::dock_window::top_bar_app_title;

    assert_eq!(top_bar_app_title("Code.exe"), "VS Code");
    assert_eq!(top_bar_app_title("msedge.exe"), "Edge");
    assert_eq!(top_bar_app_title("WindowsTerminal.exe"), "Terminal");
    assert_eq!(top_bar_app_title(""), "Desktop");
    assert_eq!(top_bar_app_title("explorer.exe"), "Desktop");

    let tr = Localization::new("tr-TR");
    assert_eq!(tr.get("TopMenu_Window"), "Pencere");
    assert_eq!(tr.get("TopMenu_View"), "Görünüm");
    assert_eq!(tr.get("TopMenu_AboutPc"), "Bu PC Hakkında");
    assert_eq!(tr.get("SetTitle_top_bar_clock_pos"), "Üst bar saat konumu");
}

#[test]
fn top_bar_phase2_zone_cycling_and_roundtrip() {
    use bettertaskbar::config::{
        AppSettings, Localization, TopBarClockPosition, TopBarConfig, TopBarZone,
    };

    let mut cfg = TopBarConfig::default();
    assert_eq!(cfg.effective_zone("Clock"), TopBarZone::Right);
    assert_eq!(cfg.effective_zone("NetSpeed"), TopBarZone::Right);
    assert_eq!(cfg.widget_zone_if_enabled("Clock"), Some(TopBarZone::Right));
    assert_eq!(cfg.widget_zone_if_enabled("Media"), None);

    // Cycle Clock: Right -> Center -> Left -> None -> Right
    assert_eq!(cfg.cycle_widget_zone("Clock"), Some(TopBarZone::Center));
    assert_eq!(cfg.clock_position, TopBarClockPosition::Center);
    assert_eq!(cfg.effective_zone("Clock"), TopBarZone::Center);

    assert_eq!(cfg.cycle_widget_zone("Clock"), Some(TopBarZone::Left));
    assert_eq!(cfg.cycle_widget_zone("Clock"), None);
    assert_eq!(cfg.widget_zone_if_enabled("Clock"), None);

    assert_eq!(cfg.cycle_widget_zone("Clock"), Some(TopBarZone::Right));
    assert_eq!(cfg.clock_position, TopBarClockPosition::Right);

    // Assign Media -> Right -> Center -> Left
    assert_eq!(cfg.cycle_widget_zone("Media"), Some(TopBarZone::Right));
    assert_eq!(cfg.cycle_widget_zone("Media"), Some(TopBarZone::Center));
    assert_eq!(
        cfg.cycle_widget_zone("VirtualDesktops"),
        Some(TopBarZone::Right)
    );
    assert_eq!(
        cfg.cycle_widget_zone("VirtualDesktops"),
        Some(TopBarZone::Center)
    );
    assert_eq!(
        cfg.cycle_widget_zone("VirtualDesktops"),
        Some(TopBarZone::Left)
    );

    let s = AppSettings {
        top_bar: cfg.clone(),
        ..Default::default()
    };
    let json = serde_json::to_string(&s).unwrap();
    let rt: AppSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(rt.top_bar, cfg);
    assert_eq!(
        rt.top_bar.widget_zone_if_enabled("VirtualDesktops"),
        Some(TopBarZone::Left)
    );
    assert_eq!(
        rt.top_bar.widget_zone_if_enabled("Media"),
        Some(TopBarZone::Center)
    );

    let tr = Localization::new("tr-TR");
    assert_eq!(tr.get("NavTopBar"), "Üst Bar");
    assert_eq!(tr.get("TopBarZoneLeft"), "Sol");
    assert_eq!(tr.get("TopBarZoneCenter"), "Orta");
    assert_eq!(tr.get("TopBarZoneRight"), "Sağ");
    assert_eq!(tr.get("SetTitle_top_bar_bg"), "Üst bar yüzey materyali");

    let en = Localization::new("en-US");
    assert_eq!(en.get("NavTopBar"), "Top Bar");
    assert_eq!(en.get("TopBarZoneLeft"), "Left");
    assert_eq!(en.get("TopBarZoneCenter"), "Center");
    assert_eq!(en.get("TopBarZoneRight"), "Right");
}

#[test]
fn top_bar_phase3_adaptive_surface_fullscreen_and_notch() {
    use bettertaskbar::config::{AppSettings, DynamicSurfaceState, Localization, TopBarConfig};
    use bettertaskbar::ui::dock_window::{
        adaptive_top_bar_alphas, evaluate_top_bar_fullscreen_hidden,
    };

    let def = TopBarConfig::default();
    assert!(def.adaptive_surface);
    assert!(def.fullscreen_reveal);
    assert!(def.notch_merge_island);

    let legacy: AppSettings = serde_json::from_str(r#"{"top_bar":{"enabled":true}}"#).unwrap();
    assert!(legacy.top_bar.adaptive_surface);
    assert!(legacy.top_bar.fullscreen_reveal);
    assert!(legacy.top_bar.notch_merge_island);

    let mut s = AppSettings::default();
    s.top_bar.adaptive_surface = false;
    s.top_bar.fullscreen_reveal = false;
    s.top_bar.notch_merge_island = false;
    let json = serde_json::to_string(&s).unwrap();
    let rt: AppSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(rt.top_bar, s.top_bar);

    // Adaptive surface alphas: desktop is airier, maximized is crisper, disabled preserves base.
    let (desk_t, _, desk_r) =
        adaptive_top_bar_alphas(0.75, 0.72, DynamicSurfaceState::Desktop, true);
    let (norm_t, _, norm_r) =
        adaptive_top_bar_alphas(0.75, 0.72, DynamicSurfaceState::NormalWindow, true);
    let (max_t, _, max_r) =
        adaptive_top_bar_alphas(0.75, 0.72, DynamicSurfaceState::MaximizedWindow, true);
    let (off_t, _, off_r) =
        adaptive_top_bar_alphas(0.75, 0.72, DynamicSurfaceState::Desktop, false);
    assert!(desk_t < norm_t);
    assert!(max_t > norm_t);
    assert!(desk_r < norm_r && max_r > norm_r);
    assert!((off_t - 0.75).abs() < 1e-6 && (off_r - 0.55).abs() < 1e-6);

    // Fullscreen reveal rules:
    assert!(!evaluate_top_bar_fullscreen_hidden(
        false, true, false, false, 0, 0, false
    ));
    assert!(evaluate_top_bar_fullscreen_hidden(
        true, false, true, true, 500, 0, false
    ));
    assert!(evaluate_top_bar_fullscreen_hidden(
        true, true, true, false, 100, 0, false
    ));
    assert!(!evaluate_top_bar_fullscreen_hidden(
        true, true, true, false, 180, 0, false
    ));
    assert!(!evaluate_top_bar_fullscreen_hidden(
        true, true, false, true, 0, 0, true
    ));
    assert!(!evaluate_top_bar_fullscreen_hidden(
        true, true, false, false, 0, 200, true
    ));
    assert!(evaluate_top_bar_fullscreen_hidden(
        true, true, false, false, 0, 300, true
    ));

    let tr = Localization::new("tr-TR");
    assert_eq!(
        tr.get("SetTitle_top_bar_adaptive"),
        "Uyarlanabilir üst bar yüzeyi"
    );
    assert_eq!(
        tr.get("SetTitle_top_bar_fs_reveal"),
        "Tam ekranda üst kenardan aç"
    );
    assert_eq!(
        tr.get("SetTitle_top_bar_notch_merge"),
        "Dynamic Island'ı çentik olarak birleştir"
    );
}

#[test]
fn top_bar_phase4_tray_status_and_micro_interactions() {
    use bettertaskbar::config::{AppSettings, Localization, TopBarConfig, TopBarWheelAction};

    let def = TopBarConfig::default();
    assert!(def.collapsible_tray);
    assert!(def.show_status_indicators);
    assert!(def.double_click_maximize);
    assert_eq!(def.wheel_action, TopBarWheelAction::Volume);

    let legacy: AppSettings = serde_json::from_str(r#"{"top_bar":{"enabled":true}}"#).unwrap();
    assert!(legacy.top_bar.collapsible_tray);
    assert!(legacy.top_bar.show_status_indicators);
    assert!(legacy.top_bar.double_click_maximize);
    assert_eq!(legacy.top_bar.wheel_action, TopBarWheelAction::Volume);

    for action in [
        TopBarWheelAction::Volume,
        TopBarWheelAction::VirtualDesktop,
        TopBarWheelAction::Brightness,
        TopBarWheelAction::Off,
    ] {
        let mut s = AppSettings::default();
        s.top_bar.collapsible_tray = false;
        s.top_bar.show_status_indicators = false;
        s.top_bar.double_click_maximize = false;
        s.top_bar.wheel_action = action;
        let json = serde_json::to_string(&s).unwrap();
        let rt: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(rt.top_bar, s.top_bar);
    }

    let tr = Localization::new("tr-TR");
    assert_eq!(
        tr.get("SetTitle_top_bar_collapsible_tray"),
        "Katlanabilir sabit tepsi"
    );
    assert_eq!(
        tr.get("SetTitle_top_bar_status_indicators"),
        "Canlı durum göstergeleri"
    );
    assert_eq!(
        tr.get("SetTitle_top_bar_dbl_max"),
        "Boş alana çift tıklayınca büyüt"
    );
    assert_eq!(
        tr.get("SetTitle_top_bar_wheel_action"),
        "Üst bar fare tekerleği"
    );
    assert_eq!(
        tr.get("TopBar_TrayExpand"),
        "Sabitlenmiş tepsi simgelerini göster"
    );
    assert_eq!(
        tr.get("TopBar_TrayCollapse"),
        "Sabitlenmiş tepsi simgelerini gizle"
    );
    assert_eq!(tr.get("TopBar_MicMuted"), "Mikrofon Sessizde");
    assert_eq!(tr.get("TopBarWheelDesktop"), "Masaüstü Değiştir");
}

#[test]
fn top_bar_flyouts_open_below_and_preserve_bottom_widgets() {
    use bettertaskbar::config::{AppSettings, DockEdge, Localization, TopBarConfig};
    use bettertaskbar::layout::RectF;
    use bettertaskbar::platform::monitors::MonitorInfoData;
    use bettertaskbar::ui::window_base::{anchor_flyout_rect, effective_anchor_edge};

    let mons = vec![MonitorInfoData {
        index: 0,
        device_name: "DISPLAY1".into(),
        is_primary: true,
        bounds: RectF::new(0.0, 0.0, 1920.0, 1080.0),
        work_area: RectF::new(0.0, 32.0, 1920.0, 1048.0),
        dpi: 96,
    }];
    let top_anchor = RectF::new(1650.0, 0.0, 96.0, 32.0);
    assert_eq!(
        effective_anchor_edge(top_anchor, &mons, DockEdge::Bottom),
        DockEdge::Top
    );
    let r_top = anchor_flyout_rect(top_anchor, &mons, DockEdge::Bottom, 360.0, 280.0);
    assert!(
        r_top.y >= top_anchor.bottom(),
        "top bar flyout overlapped top bar: {r_top:?}"
    );
    assert!(r_top.x >= 0.0 && r_top.right() <= 1920.0);

    let bot_anchor = RectF::new(1200.0, 1016.0, 96.0, 52.0);
    assert_eq!(
        effective_anchor_edge(bot_anchor, &mons, DockEdge::Bottom),
        DockEdge::Bottom
    );
    let r_bot = anchor_flyout_rect(bot_anchor, &mons, DockEdge::Bottom, 360.0, 280.0);
    assert!(
        r_bot.bottom() <= bot_anchor.y,
        "bottom dock flyout overlapped bottom dock: {r_bot:?}"
    );

    let def = TopBarConfig::default();
    assert!(!def.hide_widgets_on_bottom_dock);
    let mut s = AppSettings::default();
    s.top_bar.hide_widgets_on_bottom_dock = true;
    let json = serde_json::to_string(&s).unwrap();
    let rt: AppSettings = serde_json::from_str(&json).unwrap();
    assert!(rt.top_bar.hide_widgets_on_bottom_dock);

    let tr = Localization::new("tr-TR");
    assert_eq!(
        tr.get("SetTitle_top_bar_hide_bottom"),
        "Üst bar açılınca alt bar widgetlarını taşı"
    );
}
