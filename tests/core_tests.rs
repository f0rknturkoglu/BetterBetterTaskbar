use bettertaskbar::config::{
    profiles, AppSettings, AppTheme, AutoHideMode, DockEdge, DockLayout, DockWidthMode,
    HotkeyChoice, Localization, SettingsStore, SurfaceKind,
};
use bettertaskbar::layout::autohide::AutoHideState;
use bettertaskbar::layout::{AutoHideController, DockMetrics, FisheyeLayout, RectF};
use bettertaskbar::platform::recovery::{
    parse_flyout_journal, read_taskbar_journal_from, write_flyout_journal_to,
    write_taskbar_journal_to, FlyoutPosEntry, ABS_ALWAYSONTOP, ABS_AUTOHIDE,
};
use bettertaskbar::theme::icon_pack::extract_dominant_color;
use bettertaskbar::theme::{ColorRgba, IconMatcher, ThemeManager};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_test_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("bt_test_{tag}_{nanos}"));
    let _ = fs::create_dir_all(&dir);
    dir
}

#[test]
fn settings_roundtrip_and_validation_clamp() {
    let dir = temp_test_dir("settings");
    let path = dir.join("settings.json");

    let s = AppSettings {
        dock_scale: 4.0,
        dock_corner_radius: Some(99),
        media_flyout_duration_ms: 999_999,
        taskbar_visualizer_bar_count: 100,
        pin_order: vec!["C:\\Windows\\notepad.exe".to_string()],
        launcher_hotkey: HotkeyChoice::Disabled,
        powertoys_always_awake: true,
        ..Default::default()
    };
    let mut s = s;
    s.dock_surface.opacity = 2.5;

    SettingsStore::save_to(&path, &s).expect("save settings");
    let loaded = SettingsStore::load_from(&path);

    assert!((loaded.dock_scale - 1.5).abs() < 0.001);
    assert_eq!(loaded.dock_corner_radius, Some(32));
    assert_eq!(loaded.media_flyout_duration_ms, 10_000);
    assert_eq!(loaded.taskbar_visualizer_bar_count, 32);
    assert!((loaded.dock_surface.opacity - 1.0).abs() < 0.001);
    assert_eq!(loaded.pin_order, vec!["C:\\Windows\\notepad.exe"]);
    assert_eq!(loaded.launcher_hotkey, HotkeyChoice::Disabled);
    assert_eq!(HotkeyChoice::Disabled.label(), "Disabled");
    assert_eq!(HotkeyChoice::AltSpace.label(), "Alt+Space");
    assert!(loaded.powertoys_always_awake);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn backup_archive_export_and_import() {
    let src_dir = temp_test_dir("backup_src");
    let dst_dir = temp_test_dir("backup_dst");
    let zip_path = src_dir.join("backup.zip");

    let s = AppSettings {
        weather_city: "Istanbul".to_string(),
        theme_pack: Some("catppuccin".to_string()),
        ..Default::default()
    };
    SettingsStore::save_to(&src_dir.join("settings.json"), &s).unwrap();
    ThemeManager::install_bundled_themes_into(&src_dir.join("Themes"));

    SettingsStore::export_backup_from(&src_dir, &zip_path).expect("export zip");
    let imported = SettingsStore::import_backup_into(&zip_path, &dst_dir).expect("import zip");

    assert_eq!(imported.weather_city, "Istanbul");
    assert_eq!(imported.theme_pack.as_deref(), Some("catppuccin"));
    assert!(dst_dir.join("Themes/prism/icons/pack.json").is_file());

    let _ = fs::remove_dir_all(&src_dir);
    let _ = fs::remove_dir_all(&dst_dir);
}

#[test]
fn profiles_snapshot_apply_delete() {
    let mut s = AppSettings {
        theme: AppTheme::Dark,
        dock_width_mode: DockWidthMode::Pixels,
        dock_width_pixels: 820,
        ..Default::default()
    };

    profiles::save_current_as_profile(&mut s, "Work", vec!["steam.exe".into()]);
    assert_eq!(s.active_profile.as_deref(), Some("Work"));
    assert_eq!(s.profiles.len(), 1);

    s.theme = AppTheme::Light;
    s.dock_width_pixels = 1100;
    assert!(profiles::apply_profile(&mut s, "work"));
    assert_eq!(s.theme, AppTheme::Dark);
    assert_eq!(s.dock_width_pixels, 820);

    assert!(profiles::delete_profile(&mut s, "Work"));
    assert!(s.profiles.is_empty());
    assert!(s.active_profile.is_none());
}

#[test]
fn localization_resolves_turkish_and_fallbacks() {
    let mut loc = Localization::new("tr-TR");
    assert_eq!(loc.active_code(), "tr-TR");
    assert_eq!(loc.get("NavGeneral"), "Genel");
    assert_eq!(loc.get("UpNext"), "SIRADAKİ");

    loc.set_language("de-DE");
    assert_eq!(loc.get("NavGeneral"), "Allgemein");
    // Missing key in de-DE falls back to en-US
    assert_eq!(loc.get("EmptyBin"), "Empty Recycle Bin");
}

#[test]
fn theme_packs_and_icon_matcher_and_dominant_color() {
    let dir = temp_test_dir("themes");
    ThemeManager::install_bundled_themes_into(&dir);
    let list = ThemeManager::list_themes_in(&dir);
    assert_eq!(list.len(), 12);

    let tokens = ThemeManager::load_tokens_from(&dir, AppTheme::Dark, Some("tokyo-night"));
    assert_eq!(tokens.accent.to_hex(), "#FF7AA2F7");

    let s = AppSettings::default();
    let (top, _, _, _, visible) = tokens.resolve_surface_colors(&s, SurfaceKind::Dock);
    assert!(visible);
    assert!((top.a - 0.9).abs() < 0.01);

    // Test icon matcher priority
    let custom_dir = dir.join("custom/icons");
    fs::create_dir_all(&custom_dir).unwrap();
    fs::write(
        dir.join("custom/theme.json"),
        r#"{"name":"Custom","preserveOriginalIcons":false}"#,
    )
    .unwrap();
    fs::write(custom_dir.join("term.png"), b"png").unwrap();
    fs::write(custom_dir.join("firefox.png"), b"png").unwrap();
    fs::write(
        custom_dir.join("pack.json"),
        r#"{
          // comment allowed
          "icons": {
            "Microsoft.WindowsTerminal": "term.png",
            "@start": "term.png",
          },
          "fallback": { "shape": "Petal", "iconScale": 0.62 }
        }"#,
    )
    .unwrap();

    let matcher = IconMatcher::load_from(&dir, Some("custom"), true);
    assert!(!matcher.preserve_original_icons);
    assert!(matcher.resolve_special("@start").is_some());
    assert!(matcher
        .resolve_app(Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"), None)
        .is_some());
    assert!(matcher
        .resolve_app(
            None,
            Some("C:\\Program Files\\Mozilla Firefox\\firefox.exe")
        )
        .is_some());

    // Dominant color test (bright blue RGBA pixels)
    let px = [40u8, 120u8, 250u8, 255u8].repeat(16);
    let dom = extract_dominant_color(&px, 4, 4).expect("dominant color");
    assert!(dom.b > dom.r);

    let hex = ColorRgba::from_hex("#80FF00AA").unwrap();
    assert!((hex.a - 128.0 / 255.0).abs() < 0.01);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fisheye_spring_and_slot_extras_stay_within_budget() {
    let mut val = 1.0;
    let mut vel = 0.0;
    let mut settled = false;
    for _ in 0..120 {
        let (nv, nvel, s) = FisheyeLayout::step_spring(val, 1.45, vel, 0.016, 1.45);
        val = nv;
        vel = nvel;
        settled = s;
        if settled {
            break;
        }
    }
    assert!(settled);
    assert!((val - 1.45).abs() < 0.01);

    let scales = [1.4, 1.3, 1.1];
    let bases = [40.0, 40.0, 40.0];
    let mut extras = [0.0; 3];
    let actual = FisheyeLayout::compute_slot_extras(&scales, &bases, 15.0, &mut extras);
    assert!((actual - 15.0).abs() < 0.001);
    assert!((extras.iter().sum::<f64>() - 15.0).abs() < 0.001);

    assert!(FisheyeLayout::compute_preview_clearance(32.0, 1.45) > 0.0);
}

#[test]
fn dock_metrics_and_autohide_logic() {
    let s = AppSettings {
        edge: DockEdge::Bottom,
        layout: DockLayout::Floating,
        ..Default::default()
    };
    let mon = RectF::new(0.0, 0.0, 1920.0, 1080.0);
    let geom = DockMetrics::compute_geometry(&s, mon, 600.0);
    assert!(!geom.is_vertical);
    assert!(geom.bar_rect.width >= 600.0);
    assert!(geom.bar_rect.bottom() < 1080.0);

    let resized = DockMetrics::compute_resized_width(700.0, 20.0, false, 300.0, 1600.0);
    assert_eq!(resized, 740);

    let mut ah = AutoHideController::default();
    assert_eq!(ah.evaluate(AutoHideMode::Always), AutoHideState::Hidden);
    ah.win_key_revealed = true;
    assert_eq!(ah.evaluate(AutoHideMode::Always), AutoHideState::Visible);
    ah.win_key_revealed = false;
    ah.active_window_overlaps = true;
    assert_eq!(ah.evaluate(AutoHideMode::Smart), AutoHideState::Hidden);
    ah.active_window_overlaps = false;
    assert_eq!(ah.evaluate(AutoHideMode::Smart), AutoHideState::Visible);
}

#[test]
fn recovery_journals_write_and_parse_safely() {
    let dir = temp_test_dir("recovery");
    let tpath = dir.join("taskbar-state.txt");
    write_taskbar_journal_to(&tpath, ABS_AUTOHIDE | ABS_ALWAYSONTOP).unwrap();
    assert_eq!(
        read_taskbar_journal_from(&tpath),
        Some(ABS_AUTOHIDE | ABS_ALWAYSONTOP)
    );

    let fpath = dir.join("flyout-positions.txt");
    let entries = vec![
        FlyoutPosEntry {
            hwnd_raw: 123456,
            pid: 999,
            left: -200,
            top: 800,
        },
        FlyoutPosEntry {
            hwnd_raw: 654321,
            pid: 1001,
            left: 1400,
            top: 900,
        },
    ];
    write_flyout_journal_to(&fpath, &entries).unwrap();
    let raw = fs::read_to_string(&fpath).unwrap();
    assert_eq!(parse_flyout_journal(&raw), entries);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dock_overflow_clamping_and_dynamic_island_constant() {
    assert_eq!(AppSettings::DYNAMIC_ISLAND_ALL_DISPLAYS, "*");
    assert_eq!(DockMetrics::clamp_scroll(-50.0, 1200.0, 600.0), 0.0);
    assert_eq!(DockMetrics::clamp_scroll(999.0, 1200.0, 600.0), 600.0);
    assert_eq!(DockMetrics::clamp_scroll(100.0, 400.0, 600.0), 0.0);
}

/// Fixes to built-in theme packs reach existing installs, but a pack the user
/// edited is left alone.
#[test]
fn bundled_theme_packs_refresh_unless_edited() {
    use bettertaskbar::theme::ThemeManager;
    let root = std::env::temp_dir().join(format!("bbt-themes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    ThemeManager::install_bundled_themes_into(&root);
    let pack = root.join("pure-white").join("widgets").join("pack.json");
    let current = std::fs::read_to_string(&pack).unwrap();
    assert!(current.contains("#1C0F172A"));

    // An install from before the marker existed, holding the old bundled pack.
    std::fs::remove_file(root.join("pure-white").join(".bundled")).unwrap();
    std::fs::write(
        &pack,
        current
            .replace("#1C0F172A", "#120F172A")
            .replace("#2E0F172A", "#220F172A"),
    )
    .unwrap();
    ThemeManager::install_bundled_themes_into(&root);
    assert_eq!(std::fs::read_to_string(&pack).unwrap(), current);

    // A user edit survives the next start.
    let edited = current.replace("#1C0F172A", "#40FF0000");
    std::fs::write(&pack, &edited).unwrap();
    ThemeManager::install_bundled_themes_into(&root);
    assert_eq!(std::fs::read_to_string(&pack).unwrap(), edited);
    let _ = std::fs::remove_dir_all(&root);
}
