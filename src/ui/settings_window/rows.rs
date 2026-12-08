use super::{
    control_id, font_label, format_world_clocks, SettingRow, SettingsSection, SettingsState,
};
use crate::config::{
    Localization, TopBarClockPosition, TopBarStartAction, TopBarWheelAction, TopBarZone,
};
use crate::theme::ThemeManager;
use crate::widgets::WIDGET_CATALOG;

fn hot_corners_mode_label(m: crate::config::HotCornersMode) -> &'static str {
    match m {
        crate::config::HotCornersMode::Off => "Off",
        crate::config::HotCornersMode::FullTaskbarOnly => "Full taskbar only",
        crate::config::HotCornersMode::Always => "Always",
    }
}

/// Card heading (and its order inside the page) for a row id. UI grouping only.
pub(super) fn row_group(loc: &Localization, id: &str) -> (u8, String) {
    if id.starts_with("themepack:") {
        return (1, loc.get_or("GroupThemePacks", "Theme packs").into());
    }
    if let Some(wid) = id.strip_prefix("widget_toggle:") {
        if let Some(d) = WIDGET_CATALOG.iter().find(|d| d.id == wid) {
            return (
                10 + d.category as u8,
                loc.get_or(d.category.label(), d.category.label()).into(),
            );
        }
        return (30, loc.get_or("GroupMoreWidgets", "More widgets").into());
    }
    if id.starts_with("tb_widget:") {
        return (
            10,
            loc.get_or("GroupTopBarWidgets", "Top bar widgets").into(),
        );
    }
    if id.starts_with("di_assign:") {
        return (1, loc.get_or("GroupIslandContent", "Island content").into());
    }
    if id.starts_with("prof_apply:") {
        return (1, loc.get_or("GroupSavedProfiles", "Saved profiles").into());
    }
    match id {
        "replace_native" | "startup" | "self_heal" | "sched_task" | "repair_tb" => (
            0,
            loc.get_or("GroupStartupRecovery", "Startup & recovery")
                .into(),
        ),
        "language" | "focus_mode" => (
            1,
            loc.get_or("GroupLanguageFocus", "Language & focus").into(),
        ),
        "win_reveal" | "previews" | "keep_rec" | "group_wins" | "dbl_empty" | "mid_new"
        | "wheel_win" => (2, loc.get_or("GroupDockBehavior", "Dock behavior").into()),
        "auto_meeting" | "auto_pomo" | "auto_battery" => {
            (3, loc.get_or("GroupAutomations", "Automations").into())
        }
        "app_theme" | "ui_font" | "icon_highlight" => {
            (0, loc.get_or("GroupThemeText", "Theme & text").into())
        }
        "dock_bg"
        | "dock_opacity"
        | "clear_hint_op"
        | "txt_app_surface_rules"
        | "menu_bg"
        | "dyn_surface"
        | "spotlight" => (1, loc.get_or("GroupSurfaces", "Surfaces").into()),
        "magnify" | "mag_speed" | "ind_style" | "clock_style" => {
            (2, loc.get_or("GroupDockEffects", "Dock effects").into())
        }
        "theme_icons" => (0, loc.get_or("GroupIcons", "Icons").into()),
        "edge" | "layout" | "position" => (0, loc.get_or("GroupPlacement", "Placement").into()),
        "size" | "dock_scale" => (1, loc.get_or("GroupSize", "Size").into()),
        "autohide" | "all_monitors" | "cur_desktop" => {
            (2, loc.get_or("GroupVisibility", "Visibility").into())
        }
        "top_bar_enabled"
        | "top_bar_layout"
        | "top_bar_height"
        | "top_bar_hide_bottom_widgets"
        | "top_bar_fs_reveal"
        | "top_bar_notch_merge"
        | "top_bar_dbl_max"
        | "top_bar_wheel_action" => (0, loc.get_or("GroupTopBarGeneral", "Top bar").into()),
        "top_bar_start_action"
        | "top_bar_clock_position"
        | "top_bar_show_app_menus"
        | "top_bar_show_app_icon"
        | "top_bar_show_search"
        | "top_bar_show_tray"
        | "top_bar_collapsible_tray"
        | "top_bar_status_indicators"
        | "top_bar_show_quick_settings" => (
            1,
            loc.get_or("GroupTopBarMenu", "Menu bar & controls").into(),
        ),
        "top_bar_bg" | "top_bar_opacity" | "top_bar_adaptive_surface" => (
            2,
            loc.get_or("GroupTopBarSurface", "Surface & material")
                .into(),
        ),
        "hc_mode" | "hc_tl" | "hc_tr" | "hc_bl" | "hc_br" => {
            (3, loc.get_or("GroupHotCorners", "Hot corners").into())
        }
        "txt_weather_city" | "weather_unit" => (0, loc.get_or("WidgetWeather", "Weather").into()),
        "txt_world_clocks"
        | "txt_sun_coords"
        | "txt_crypto"
        | "txt_currency"
        | "txt_github"
        | "txt_ical"
        | "txt_custom_script_label"
        | "txt_custom_script_cmd"
        | "custom_script_interval"
        | "copy_ai_widget_prompt" => (1, loc.get_or("GroupDataSources", "Data sources").into()),
        "di_enabled" | "di_fs" => (0, loc.get_or("NavDynamicIsland", "Dynamic Island").into()),
        "mf_enabled" | "mf_compact" | "mf_pos" | "mf_always" => {
            (0, loc.get_or("GroupFlyout", "Flyout").into())
        }
        "mf_seekbar" | "mf_shuf_rep" | "mf_album_accent" => (
            1,
            loc.get_or("GroupControlsColor", "Controls & color").into(),
        ),
        "test_mf" | "test_vol" => (5, loc.get_or("GroupPreview", "Preview").into()),
        "vol_enabled" | "vol_above" => (0, loc.get_or("GroupVolumeOsd", "Volume OSD").into()),
        "vol_mixer" | "vol_highlight" => (1, loc.get_or("GroupMixer", "Mixer").into()),
        "lk_enabled" | "lk_anim" => (0, loc.get_or("NavLockKeys", "Lock keys OSD").into()),
        "lk_caps" | "lk_num" | "lk_scroll" => {
            (1, loc.get_or("GroupIndicators", "Indicators").into())
        }
        "nu_enabled" | "nu_acrylic" => (0, loc.get_or("NavNextUp", "Up Next flyout").into()),
        "tm_enabled" | "tm_ctrls" | "tm_fixed" | "tm_hide_idle" | "prefer_playing_media" => {
            (0, loc.get_or("WidgetMedia", "Media widget").into())
        }
        "tv_enabled" | "tv_bars" | "tv_centered" => (
            1,
            loc.get_or("GroupAudioVisualizer", "Audio visualizer")
                .into(),
        ),
        "af_enabled" | "af_mode" => (
            0,
            loc.get_or("NavAppFiltering", "Media app filtering").into(),
        ),
        "prof_save_work" | "backup_export" => {
            (0, loc.get_or("NavProfiles", "Save & backup").into())
        }
        "hk_launcher" | "hk_dock" | "win_nums" | "todo_hk" => {
            (0, loc.get_or("NavHotkeys", "Keyboard shortcuts").into())
        }
        "start_action" | "show_bin" => (1, loc.get_or("GroupDockButtons", "Dock buttons").into()),
        "open_data" | "check_update" | "install_update" | "auto_check_updates" => {
            (0, loc.get_or("NavAbout", "About").into())
        }
        "quit_app" => (1, loc.get_or("ExitApp", "Exit").into()),
        _ => (40, String::new()),
    }
}

pub(super) fn build_rows_for_state(st: &SettingsState) -> Vec<SettingRow> {
    let s = &st.settings;
    let loc = &st.loc;
    let mut rows = Vec::new();
    let q = st.search.trim().to_ascii_lowercase();

    let mut push_all = |sec: SettingsSection, list: Vec<SettingRow>| {
        if q.is_empty() && st.section != sec {
            return;
        }
        let page = super::SECTIONS
            .iter()
            .find(|(s, _)| *s == sec)
            .map(|(_, k)| loc.get(k).to_string())
            .unwrap_or_default();
        let mut found: Vec<SettingRow> = list
            .into_iter()
            .filter(|r| {
                q.is_empty()
                    || r.title.to_ascii_lowercase().contains(&q)
                    || r.subtitle.to_ascii_lowercase().contains(&q)
            })
            .map(|mut r| {
                let (rank, name) = row_group(loc, control_id(&r.control));
                r.section = sec;
                r.group_rank = rank;
                r.group = if q.is_empty() { name } else { page.clone() };
                r
            })
            .collect();
        if q.is_empty() {
            found.sort_by_key(|r| r.group_rank);
        }
        rows.extend(found);
    };

    push_all(
        SettingsSection::General,
        vec![
            SettingRow::toggle(
                loc.get_or("SetTitle_replace_native", "Replace Native Windows Taskbar"),
                loc.get_or(
                    "SetSub_replace_native",
                    "Safely hides Shell_TrayWnd with watchdog recovery",
                ),
                s.replace_native_taskbar,
                "replace_native",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_startup", "Start with Windows"),
                loc.get_or(
                    "SetSub_startup",
                    "Launch BBTaskbar automatically at sign-in",
                ),
                s.start_with_windows,
                "startup",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_language", "Language"),
                loc.get_or(
                    "SetSub_language",
                    "Interface localization (auto-syncs with Windows by default)",
                ),
                s.language.clone(),
                "language",
            ),
            SettingRow::toggle(
                loc.get_or(
                    "SetTitle_focus_mode",
                    "Focus Mode (Suppress Animations & Badges)",
                ),
                loc.get_or(
                    "SetSub_focus_mode",
                    "Zero-distraction mode across dock and flyouts",
                ),
                s.focus_mode_enabled,
                "focus_mode",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_win_reveal", "Reveal Dock on Windows Key"),
                loc.get_or(
                    "SetSub_win_reveal",
                    "Show auto-hidden dock when tapping the Win key",
                ),
                s.reveal_dock_on_win_key,
                "win_reveal",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_previews", "Live Window Thumbnail Previews"),
                loc.get_or("SetSub_previews", "DWM live window cards on app hover"),
                s.previews_enabled,
                "previews",
            ),
            SettingRow::toggle(
                loc.get_or(
                    "SetTitle_keep_rec",
                    "Keep Dock Visible in Screen Recordings",
                ),
                loc.get_or("SetSub_keep_rec", "Allow OBS/capture tools to see the dock"),
                s.keep_in_recordings,
                "keep_rec",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_group_wins", "Group App Windows by Application"),
                loc.get_or(
                    "SetSub_group_wins",
                    "Disable for classic never-combined taskbar buttons",
                ),
                s.group_app_windows,
                "group_wins",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_dbl_empty", "Empty-Space Double-Click Action"),
                loc.get_or(
                    "SetSub_dbl_empty",
                    "Show Desktop / Lock PC / Launcher / Sleep / Off",
                ),
                format!("{:?}", s.empty_space_double_click),
                "dbl_empty",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_mid_new", "Middle-Click App Launches New Instance"),
                loc.get_or(
                    "SetSub_mid_new",
                    "Open a fresh window with middle mouse button",
                ),
                s.middle_click_new_instance,
                "mid_new",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_wheel_win", "Scroll Over App Cycles Multi-Windows"),
                loc.get_or(
                    "SetSub_wheel_win",
                    "Mouse wheel switches active window of same app",
                ),
                s.wheel_switch_app_windows,
                "wheel_win",
            ),
            SettingRow::toggle(
                loc.get_or(
                    "SetTitle_auto_meeting",
                    "Automation: Pause Media on Meeting App",
                ),
                loc.get_or(
                    "SetSub_auto_meeting",
                    "Auto-pauses music when Teams/Zoom/Meet activates",
                ),
                s.automations.pause_media_on_meeting,
                "auto_meeting",
            ),
            SettingRow::toggle(
                loc.get_or(
                    "SetTitle_auto_pomo",
                    "Automation: Focus Mode During Pomodoro",
                ),
                loc.get_or(
                    "SetSub_auto_pomo",
                    "Suppresses distraction badges in active Focus sprint",
                ),
                s.automations.focus_mode_on_pomodoro,
                "auto_pomo",
            ),
            SettingRow::toggle(
                loc.get_or(
                    "SetTitle_auto_battery",
                    "Automation: Power-Save on Battery Saver",
                ),
                loc.get_or(
                    "SetSub_auto_battery",
                    "Throttles widget polling when Energy Saver turns on",
                ),
                s.automations.save_battery_on_energy_saver,
                "auto_battery",
            ),
            SettingRow::toggle(
                loc.get_or(
                    "SetTitle_self_heal",
                    "Self-Healing Auto-Restart (Crash & Freeze Watchdog)",
                ),
                loc.get_or(
                    "SetSub_self_heal",
                    "Restores native taskbar immediately and relaunches on crash or >12s freeze",
                ),
                s.self_healing_auto_restart,
                "self_heal",
            ),
            SettingRow::toggle(
                loc.get_or(
                    "SetTitle_sched_task",
                    "Windows Task Scheduler Logon Task (Reboot Auto-Start)",
                ),
                loc.get_or(
                    "SetSub_sched_task",
                    "Registers BetterTaskbar_AutoStart via schtasks ONLOGON alongside HKCU Run",
                ),
                s.scheduled_task_autostart,
                "sched_task",
            ),
            SettingRow::action(
                loc.get_or("SetTitle_repair_tb", "Repair / Re-Sync Native Taskbar Now"),
                loc.get_or(
                    "SetSub_repair_tb",
                    "Rebuilds monitors, repairs Explorer taskbar state and re-syncs dock",
                ),
                loc.get_or("SetBtn_repair_tb", "Repair"),
                "repair_tb",
            ),
        ],
    );

    push_all(
        SettingsSection::Appearance,
        vec![
            SettingRow::cycle(
                loc.get_or("SetTitle_app_theme", "Color Theme"),
                loc.get_or("SetSub_app_theme", "System / Dark / Light"),
                format!("{:?}", s.theme),
                "app_theme",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_ui_font", "Interface font"),
                loc.get_or(
                    "SetSub_ui_font",
                    "Font used by the dock, widgets and flyouts",
                ),
                font_label(&s.ui_font),
                "ui_font",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_icon_highlight", "Highlight behind icons"),
                loc.get_or(
                    "SetSub_icon_highlight",
                    "Rounded backdrop behind hovered and active dock icons",
                ),
                s.icon_highlight,
                "icon_highlight",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_dock_bg", "Dock Surface Material"),
                loc.get_or("SetSub_dock_bg", "Glass / Solid / Transparent (Clear)"),
                match s.dock_surface.background {
                    crate::config::SurfaceBackground::Glass => {
                        loc.get_or("SurfaceGlass", "Glass").to_string()
                    }
                    crate::config::SurfaceBackground::Solid => {
                        loc.get_or("SurfaceSolid", "Solid").to_string()
                    }
                    crate::config::SurfaceBackground::None => loc
                        .get_or("SurfaceClear", "Transparent (Clear)")
                        .to_string(),
                    crate::config::SurfaceBackground::LiquidGlass => loc
                        .get_or("SurfaceLiquidGlass", "Liquid Glass (GPU)")
                        .to_string(),
                },
                "dock_bg",
            ),
            SettingRow::slider(
                loc.get_or("SetTitle_dock_opacity", "Dock Surface Opacity"),
                loc.get_or("SetSub_dock_opacity", "0% – 100% alpha"),
                s.dock_surface.opacity as f32,
                format!("{:.0}%", s.dock_surface.opacity * 100.0),
                "dock_opacity",
            ),
            SettingRow::slider(
                loc.get_or("SetTitle_lg_refraction", "Liquid Glass Refraction"),
                loc.get_or(
                    "SetSub_lg_refraction",
                    "How strongly the rim bends the wallpaper behind the bar",
                ),
                s.liquid_glass_refraction,
                format!("{:.0}%", s.liquid_glass_refraction * 100.0),
                "lg_refraction",
            ),
            SettingRow::slider(
                loc.get_or("SetTitle_lg_dispersion", "Liquid Glass Dispersion"),
                loc.get_or(
                    "SetSub_lg_dispersion",
                    "Prismatic colour fringes on the refracting rim",
                ),
                s.liquid_glass_dispersion,
                format!("{:.0}%", s.liquid_glass_dispersion * 100.0),
                "lg_dispersion",
            ),
            SettingRow::slider(
                loc.get_or("SetTitle_lg_frost", "Liquid Glass Frost"),
                loc.get_or("SetSub_lg_frost", "Crystal clear (0%) to frosted (100%)"),
                s.liquid_glass_frost,
                format!("{:.0}%", s.liquid_glass_frost * 100.0),
                "lg_frost",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_menu_bg", "Menu & Flyout Surface Material"),
                loc.get_or("SetSub_menu_bg", "Glass / Solid / Transparent (Clear)"),
                match s.menu_surface.background {
                    crate::config::SurfaceBackground::Glass => {
                        loc.get_or("SurfaceGlass", "Glass").to_string()
                    }
                    crate::config::SurfaceBackground::Solid => {
                        loc.get_or("SurfaceSolid", "Solid").to_string()
                    }
                    crate::config::SurfaceBackground::None
                    | crate::config::SurfaceBackground::LiquidGlass => loc
                        .get_or("SurfaceClear", "Transparent (Clear)")
                        .to_string(),
                },
                "menu_bg",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_magnify", "Fisheye Magnification"),
                loc.get_or("SetSub_magnify", "Spring-physics macOS-style hover zoom"),
                s.magnification_enabled,
                "magnify",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_mag_speed", "Magnification Spring Speed"),
                loc.get_or("SetSub_mag_speed", "Slow / Normal / Fast"),
                format!("{:?}", s.magnification_speed),
                "mag_speed",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_ind_style", "Open App Indicator Style"),
                loc.get_or("SetSub_ind_style", "Dot / LargeDot / Line"),
                format!("{:?}", s.open_indicator_style),
                "ind_style",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_clock_style", "Clock Display Style"),
                loc.get_or("SetSub_clock_style", "Standard / Flip / AnalogMinimal"),
                format!("{:?}", s.clock_style),
                "clock_style",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_dyn_surface", "Dynamic Adaptive Surface Opacity"),
                loc.get_or(
                    "SetSub_dyn_surface",
                    "Adapts dock opacity for Desktop vs Maximized windows",
                ),
                s.dynamic_surface_enabled,
                "dyn_surface",
            ),
            SettingRow::slider(
                loc.get_or(
                    "SetTitle_clear_hint_op",
                    "Transparent Mode Overlap Rim Opacity",
                ),
                loc.get_or(
                    "SetSub_clear_hint_op",
                    "Subtle glass edge when windows overlap a Clear dock (0% - 60%)",
                ),
                (s.clear_window_hint_opacity / 0.60) as f32,
                format!("{:.0}%", s.clear_window_hint_opacity * 100.0),
                "clear_hint_op",
            ),
            SettingRow::text(
                loc.get_or("SetTitle_app_surface_rules", "Per-App Surface Overrides"),
                loc.get_or(
                    "SetSub_app_surface_rules",
                    "exe=Material:Opacity[:#RRGGBB] comma separated (e.g. code.exe=Solid:95)",
                ),
                crate::config::format_app_surface_rules(&s.app_surface_rules),
                "code.exe=Solid:95, steam.exe=None",
                "txt_app_surface_rules",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_spotlight", "Liquid Cursor Hover Spotlight"),
                loc.get_or(
                    "SetSub_spotlight",
                    "Subtle GPU radial glow under pointer on dock glass",
                ),
                s.hover_spotlight_enabled,
                "spotlight",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_accent_source", "Dynamic Accent Color Source"),
                loc.get_or(
                    "SetSub_accent_source",
                    "ThemeDefault / WindowsDwm / WallpaperDominant",
                ),
                format!("{:?}", s.accent_source),
                "accent_source",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_genie_minimize", "Genie Window Minimize Animation"),
                loc.get_or(
                    "SetSub_genie_minimize",
                    "Shrinks minimized window live thumbnail cleanly into its dock icon",
                ),
                s.genie_minimize_enabled,
                "genie_minimize",
            ),
            SettingRow::toggle(
                loc.get_or(
                    "SetTitle_state_fs_hide",
                    "Auto-Hide Dock in Fullscreen Games",
                ),
                loc.get_or(
                    "SetSub_state_fs_hide",
                    "Forces dock hidden whenever a fullscreen game/video takes focus",
                ),
                s.surface_state_matrix.fullscreen_game.enabled
                    && s.surface_state_matrix.fullscreen_game.auto_hide_override == Some(true),
                "state_fs_hide",
            ),
        ],
    );

    let mut theme_rows = vec![SettingRow::toggle(
        loc.get_or(
            "SetTitle_theme_icons",
            "Theme Application Icons (Icon Packs)",
        ),
        loc.get_or(
            "SetSub_theme_icons",
            "Apply icon packs & fallback plates when provided by theme",
        ),
        s.theme_application_icons,
        "theme_icons",
    )];
    for t in ThemeManager::list_themes() {
        let active = s.theme_pack.as_deref() == Some(t.id.as_str());
        theme_rows.push(SettingRow::toggle(
            t.manifest.name,
            t.manifest.description,
            active,
            format!("themepack:{}", t.id),
        ));
    }
    push_all(SettingsSection::Themes, theme_rows);

    push_all(
        SettingsSection::Layout,
        vec![
            SettingRow::cycle(
                loc.get_or("SetTitle_edge", "Dock Edge"),
                loc.get_or("SetSub_edge", "Bottom / Top / Left / Right"),
                format!("{:?}", s.edge),
                "edge",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_layout", "Dock Layout"),
                loc.get_or("SetSub_layout", "Floating / Split / FullWidth"),
                format!("{:?}", s.layout),
                "layout",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_position", "Dock Position"),
                loc.get_or("SetSub_position", "Left / Center / Right"),
                format!("{:?}", s.position),
                "position",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_size", "Dock Size Profile"),
                loc.get_or("SetSub_size", "Compact (48) / Medium (58) / Large (66)"),
                format!("{:?}", s.size),
                "size",
            ),
            SettingRow::slider(
                loc.get_or("SetTitle_dock_scale", "Dock Scale (75% - 150%)"),
                loc.get_or("SetSub_dock_scale", "Fine-grained icon & bar scale"),
                ((s.dock_scale - 0.75) / 0.75) as f32,
                format!("{:.0}%", s.dock_scale * 100.0),
                "dock_scale",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_autohide", "Auto-Hide Mode"),
                loc.get_or(
                    "SetSub_autohide",
                    "Disabled / Smart (window overlap) / Always",
                ),
                format!("{:?}", s.auto_hide),
                "autohide",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_all_monitors", "Show on All Monitors"),
                loc.get_or(
                    "SetSub_all_monitors",
                    "Secondary docks on connected displays",
                ),
                s.show_on_all_monitors,
                "all_monitors",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_cur_desktop", "Current Virtual Desktop Only"),
                loc.get_or(
                    "SetSub_cur_desktop",
                    "Filter running apps to active virtual desktop",
                ),
                s.current_desktop_only,
                "cur_desktop",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_hc_mode", "Hot Corners"),
                loc.get_or(
                    "SetSub_hc_mode",
                    "Rest the pointer in a screen corner to run an action",
                ),
                hot_corners_mode_label(s.hot_corners_mode),
                "hc_mode",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_hc_tl", "Top-left corner"),
                "",
                s.hot_corner_top_left.label(),
                "hc_tl",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_hc_tr", "Top-right corner"),
                "",
                s.hot_corner_top_right.label(),
                "hc_tr",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_hc_bl", "Bottom-left corner"),
                "",
                s.hot_corner_bottom_left.label(),
                "hc_bl",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_hc_br", "Bottom-right corner"),
                "",
                s.hot_corner_bottom_right.label(),
                "hc_br",
            ),
        ],
    );

    let mut widget_rows = vec![
        SettingRow::text(
            loc.get_or("SetTitle_txt_weather_city", "Weather location"),
            if st.weather_status.is_empty() {
                loc.get_or(
                    "SetSub_txt_weather_city",
                    "City for the Weather widget (free Open-Meteo, no key needed)",
                )
                .to_string()
            } else {
                st.weather_status.clone()
            },
            s.weather_city.clone(),
            "Istanbul",
            "txt_weather_city",
        ),
        SettingRow::cycle(
            loc.get_or("SetTitle_weather_unit", "Temperature Unit (Weather)"),
            loc.get_or("SetSub_weather_unit", "Celsius / Fahrenheit"),
            format!("{:?}", s.weather_unit),
            "weather_unit",
        ),
        SettingRow::text(
            loc.get_or("SetTitle_txt_world_clocks", "World clocks"),
            loc.get_or(
                "SetSub_txt_world_clocks",
                "City and UTC offset, comma separated",
            ),
            format_world_clocks(&s.world_clock_cities),
            "Istanbul +3, London +0, New York -5",
            "txt_world_clocks",
        ),
        SettingRow::text(
            loc.get_or("SetTitle_txt_sun_coords", "Sunrise / sunset location"),
            loc.get_or("SetSub_txt_sun_coords", "Latitude, longitude"),
            format!("{:.4}, {:.4}", s.sunrise_lat, s.sunrise_lon),
            "41.0082, 28.9784",
            "txt_sun_coords",
        ),
        SettingRow::text(
            loc.get_or("SetTitle_txt_crypto", "Crypto pairs"),
            loc.get_or("SetSub_txt_crypto", "Binance symbols, comma separated"),
            s.crypto_pairs.join(", "),
            "BTCUSDT, ETHUSDT",
            "txt_crypto",
        ),
        SettingRow::text(
            loc.get_or("SetTitle_txt_currency", "Currency conversion"),
            loc.get_or("SetSub_txt_currency", "Amount, from, to"),
            format!(
                "{} {} {}",
                s.currency_amount, s.currency_from, s.currency_to
            ),
            "1 USD TRY",
            "txt_currency",
        ),
        SettingRow::text(
            loc.get_or("SetTitle_txt_github", "GitHub user"),
            loc.get_or("SetSub_txt_github", "Public activity for the GitHub widget"),
            s.github_username.clone(),
            "username",
            "txt_github",
        ),
        SettingRow::text(
            loc.get_or("SetTitle_txt_ical", "Calendar feeds (.ics)"),
            loc.get_or(
                "SetSub_txt_ical",
                "iCal links (Google / Outlook / iCloud), comma separated",
            ),
            s.ical_urls.join(", "),
            "https://calendar.google.com/…/basic.ics",
            "txt_ical",
        ),
        SettingRow::text(
            loc.get_or("SetTitle_custom_script_label", "Custom Script Widget Title"),
            loc.get_or("SetSub_custom_script_label", "Fallback label shown on dock tile"),
            s.custom_script_label.clone(),
            "Script",
            "txt_custom_script_label",
        ),
        SettingRow::text(
            loc.get_or("SetTitle_custom_script_cmd", "Custom Script Command (PowerShell)"),
            if st.script_status.is_empty() {
                loc.get_or(
                    "SetSub_custom_script_cmd",
                    "Single-line PowerShell outputting JSON {primary,secondary,progress} or plain text",
                )
                .to_string()
            } else {
                st.script_status.clone()
            },
            s.custom_script_command.clone(),
            "@{primary=\"OK\";secondary=\"100%\"} | ConvertTo-Json -Compress",
            "txt_custom_script_cmd",
        ),
        SettingRow::cycle(
            loc.get_or("SetTitle_custom_script_interval", "Custom Script Refresh"),
            loc.get_or("SetSub_custom_script_interval", "Polling interval in seconds"),
            format!("{}s", s.custom_script_interval_secs.max(5)),
            "custom_script_interval",
        ),
        SettingRow::action(
            loc.get_or("SetTitle_copy_ai_widget_prompt", "AI Widget Generator Prompt"),
            loc.get_or(
                "SetSub_copy_ai_widget_prompt",
                "Copies a ready-to-paste prompt for ChatGPT/Claude/Gemini to generate BBTaskbar one-liners",
            ),
            loc.get_or("SetBtn_copy_ai_widget_prompt", "Copy Prompt"),
            "copy_ai_widget_prompt",
        ),
        SettingRow::action(
            loc.get_or("SetTitle_add_sample_widget", "Add Multi-Script Ping Widget"),
            loc.get_or(
                "SetSub_add_sample_widget",
                "Adds an extra CLI/JSON script widget (custom:ping) alongside existing widgets",
            ),
            loc.get_or("SetBtn_add_sample_widget", "Add Ping"),
            "add_sample_custom_widget",
        ),
    ];
    for desc in WIDGET_CATALOG {
        let on = s.widgets.iter().any(|w| w == desc.id);
        let cat_label = loc.get_or(desc.category.label(), desc.category.label());
        widget_rows.push(SettingRow::toggle(
            loc.get_or(desc.label_key, desc.label_key),
            cat_label,
            on,
            format!("widget_toggle:{}", desc.id),
        ));
    }
    push_all(SettingsSection::Widgets, widget_rows);

    let mut top_bar_rows = vec![
        SettingRow::toggle(
            loc.get_or(
                "SetTitle_top_bar_enabled",
                "Dual Bar Mode (Top Status Bar + Bottom Dock)",
            ),
            loc.get_or(
                "SetSub_top_bar_enabled",
                "Shows an independent slim top system bar alongside your floating dock",
            ),
            s.top_bar.enabled,
            "top_bar_enabled",
        ),
        SettingRow::cycle(
            loc.get_or("SetTitle_top_bar_layout", "Top Status Bar Layout"),
            loc.get_or("SetSub_top_bar_layout", "FullWidth / Floating"),
            format!("{:?}", s.top_bar.layout),
            "top_bar_layout",
        ),
        SettingRow::slider(
            loc.get_or("SetTitle_top_bar_height", "Top Status Bar Height"),
            loc.get_or("SetSub_top_bar_height", "Slim bar thickness (26px - 44px)"),
            ((s.top_bar.height_px - 26.0) / 18.0).clamp(0.0, 1.0),
            format!("{:.0}px", s.top_bar.height_px),
            "top_bar_height",
        ),
        SettingRow::toggle(
            loc.get_or(
                "SetTitle_top_bar_hide_bottom",
                "Move Bottom Dock Widgets to Top Bar",
            ),
            loc.get_or(
                "SetSub_top_bar_hide_bottom",
                "When enabled, removes widgets & tray from bottom dock while top bar is active; off keeps both",
            ),
            s.top_bar.hide_widgets_on_bottom_dock,
            "top_bar_hide_bottom_widgets",
        ),
        SettingRow::toggle(
            loc.get_or(
                "SetTitle_top_bar_fs_reveal",
                "Fullscreen Auto-Hide & Top-Edge Reveal",
            ),
            loc.get_or(
                "SetSub_top_bar_fs_reveal",
                "Hide in fullscreen apps and reveal by resting pointer at the top edge",
            ),
            s.top_bar.fullscreen_reveal,
            "top_bar_fs_reveal",
        ),
        SettingRow::toggle(
            loc.get_or(
                "SetTitle_top_bar_notch_merge",
                "Merge Dynamic Island as Top Notch",
            ),
            loc.get_or(
                "SetSub_top_bar_notch_merge",
                "Fuse Dynamic Island flush into the top bar center like a MacBook notch",
            ),
            s.top_bar.notch_merge_island,
            "top_bar_notch_merge",
        ),
        SettingRow::toggle(
            loc.get_or(
                "SetTitle_top_bar_dbl_max",
                "Double-Click Empty Space to Maximize",
            ),
            loc.get_or(
                "SetSub_top_bar_dbl_max",
                "Double-clicking empty top bar area maximizes or restores active window",
            ),
            s.top_bar.double_click_maximize,
            "top_bar_dbl_max",
        ),
        SettingRow::cycle(
            loc.get_or("SetTitle_top_bar_wheel_action", "Top Bar Scroll Wheel"),
            loc.get_or(
                "SetSub_top_bar_wheel_action",
                "Scrolling anywhere over top bar adjusts volume, desktops, or brightness",
            ),
            match s.top_bar.wheel_action {
                TopBarWheelAction::Volume => {
                    loc.get_or("TopBarWheelVolume", "Master Volume").to_string()
                }
                TopBarWheelAction::VirtualDesktop => {
                    loc.get_or("TopBarWheelDesktop", "Switch Desktop").to_string()
                }
                TopBarWheelAction::Brightness => {
                    loc.get_or("TopBarWheelBrightness", "Brightness").to_string()
                }
                TopBarWheelAction::Off => loc.get_or("TopBarWheelOff", "Off").to_string(),
            },
            "top_bar_wheel_action",
        ),
        SettingRow::cycle(
            loc.get_or("SetTitle_top_bar_start_action", "Top Bar Left Button"),
            loc.get_or(
                "SetSub_top_bar_start_action",
                "System Menu (macOS style) or Windows Start menu",
            ),
            match s.top_bar.start_action {
                TopBarStartAction::SystemMenu => {
                    loc.get_or("TopMenu_SystemMenuOpt", "System Menu").to_string()
                }
                TopBarStartAction::WindowsStart => {
                    loc.get_or("TopMenu_WinStartOpt", "Windows Start").to_string()
                }
            },
            "top_bar_start_action",
        ),
        SettingRow::cycle(
            loc.get_or("SetTitle_top_bar_clock_pos", "Top Bar Clock Position"),
            loc.get_or(
                "SetSub_top_bar_clock_pos",
                "Right edge (macOS style) or centered in top bar",
            ),
            match s.top_bar.clock_position {
                TopBarClockPosition::Right => loc.get_or("EdgeRight", "Right").to_string(),
                TopBarClockPosition::Center => loc.get_or("AlignCenter", "Center").to_string(),
            },
            "top_bar_clock_position",
        ),
        SettingRow::toggle(
            loc.get_or("SetTitle_top_bar_app_menus", "Top Bar Window & View Menus"),
            loc.get_or(
                "SetSub_top_bar_app_menus",
                "Show macOS-style Window and View dropdown menus beside active app",
            ),
            s.top_bar.show_app_menus,
            "top_bar_show_app_menus",
        ),
        SettingRow::toggle(
            loc.get_or("SetTitle_top_bar_app_icon", "Top Bar Active App Icon"),
            loc.get_or(
                "SetSub_top_bar_app_icon",
                "Show the foreground app's icon next to its name in the top bar",
            ),
            s.top_bar.show_app_icon,
            "top_bar_show_app_icon",
        ),
        SettingRow::toggle(
            loc.get_or("SetTitle_top_bar_search", "Top Bar Search Button"),
            loc.get_or(
                "SetSub_top_bar_search",
                "Show Spotlight-style launcher trigger beside Quick Settings",
            ),
            s.top_bar.show_search,
            "top_bar_show_search",
        ),
        SettingRow::toggle(
            loc.get_or("SetTitle_top_bar_tray", "Top Bar System Tray"),
            loc.get_or(
                "SetSub_top_bar_tray",
                "Show tray overflow chevron and pinned tray icons in the top bar",
            ),
            s.top_bar.show_tray,
            "top_bar_show_tray",
        ),
        SettingRow::toggle(
            loc.get_or("SetTitle_top_bar_qs", "Top Bar Quick Settings"),
            loc.get_or(
                "SetSub_top_bar_qs",
                "Show Wi-Fi, volume and battery cluster in the top bar",
            ),
            s.top_bar.show_quick_settings,
            "top_bar_show_quick_settings",
        ),
        SettingRow::toggle(
            loc.get_or("SetTitle_top_bar_collapsible_tray", "Collapsible Pinned Tray"),
            loc.get_or(
                "SetSub_top_bar_collapsible_tray",
                "Bartender-style chevron to hide and reveal pinned tray icons",
            ),
            s.top_bar.collapsible_tray,
            "top_bar_collapsible_tray",
        ),
        SettingRow::toggle(
            loc.get_or("SetTitle_top_bar_status_indicators", "Live Status Indicators"),
            loc.get_or(
                "SetSub_top_bar_status_indicators",
                "Show compact Focus, Night Light and muted microphone pills when active",
            ),
            s.top_bar.show_status_indicators,
            "top_bar_status_indicators",
        ),
        SettingRow::cycle(
            loc.get_or("SetTitle_top_bar_bg", "Top Bar Surface Material"),
            loc.get_or(
                "SetSub_top_bar_bg",
                "Glass / Solid / Transparent (Clear) / Liquid Glass",
            ),
            match s.top_bar.surface.background {
                crate::config::SurfaceBackground::Glass => {
                    loc.get_or("SurfaceGlass", "Glass").to_string()
                }
                crate::config::SurfaceBackground::Solid => {
                    loc.get_or("SurfaceSolid", "Solid").to_string()
                }
                crate::config::SurfaceBackground::None => {
                    loc.get_or("SurfaceClear", "Transparent (Clear)").to_string()
                }
                crate::config::SurfaceBackground::LiquidGlass => {
                    loc.get_or("SurfaceLiquidGlass", "Liquid Glass (GPU)").to_string()
                }
            },
            "top_bar_bg",
        ),
        SettingRow::slider(
            loc.get_or("SetTitle_top_bar_opacity", "Top Bar Opacity"),
            loc.get_or("SetSub_top_bar_opacity", "0% – 100% alpha"),
            s.top_bar.surface.opacity as f32,
            format!("{:.0}%", s.top_bar.surface.opacity * 100.0),
            "top_bar_opacity",
        ),
        SettingRow::toggle(
            loc.get_or("SetTitle_top_bar_adaptive", "Adaptive Top Bar Surface"),
            loc.get_or(
                "SetSub_top_bar_adaptive",
                "Light translucent glass on desktop, crisp high-contrast bar under maximized windows",
            ),
            s.top_bar.adaptive_surface,
            "top_bar_adaptive_surface",
        ),
    ];
    for desc in WIDGET_CATALOG {
        let cat_label = loc.get_or(desc.category.label(), desc.category.label());
        let zone_label = match s.top_bar.widget_zone_if_enabled(desc.id) {
            None => loc.get_or("TopBarZoneOff", "Off"),
            Some(TopBarZone::Right) => loc.get_or("TopBarZoneRight", "Right"),
            Some(TopBarZone::Center) => loc.get_or("TopBarZoneCenter", "Center"),
            Some(TopBarZone::Left) => loc.get_or("TopBarZoneLeft", "Left"),
        };
        top_bar_rows.push(SettingRow::cycle(
            loc.get_or(desc.label_key, desc.label_key),
            cat_label,
            zone_label.to_string(),
            format!("tb_widget:{}", desc.id),
        ));
    }
    push_all(SettingsSection::TopBar, top_bar_rows);

    push_all(
        SettingsSection::DynamicIsland,
        vec![
            SettingRow::toggle(
                loc.get_or("SetTitle_di_enabled", "Enable Dynamic Island"),
                loc.get_or(
                    "SetSub_di_enabled",
                    "Top-attached interactive pill on every display",
                ),
                s.dynamic_island_enabled,
                "di_enabled",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_di_fs", "Hide Island in Fullscreen"),
                loc.get_or("SetSub_di_fs", "Automatically hides during games or video"),
                s.dynamic_island_hide_in_fullscreen,
                "di_fs",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_di_assign_clock", "Assign Clock to Dynamic Island"),
                loc.get_or(
                    "SetSub_di_assign_clock",
                    "Moves Clock widget off dock into Island",
                ),
                s.dynamic_island_placements.contains_key("Clock"),
                "di_assign:Clock",
            ),
            SettingRow::toggle(
                loc.get_or(
                    "SetTitle_di_assign_stats",
                    "Assign SystemStats to Dynamic Island",
                ),
                loc.get_or(
                    "SetSub_di_assign_stats",
                    "Moves System Stats off dock into Island",
                ),
                s.dynamic_island_placements.contains_key("SystemStats"),
                "di_assign:SystemStats",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_di_assign_media", "Assign Media to Dynamic Island"),
                loc.get_or(
                    "SetSub_di_assign_media",
                    "Moves Media widget off dock into Island",
                ),
                s.dynamic_island_placements.contains_key("Media"),
                "di_assign:Media",
            ),
        ],
    );

    push_all(
        SettingsSection::MediaFlyout,
        vec![
            SettingRow::toggle(
                loc.get_or("SetTitle_mf_enabled", "Enable Fluent Media Flyout"),
                loc.get_or(
                    "SetSub_mf_enabled",
                    "Modern Fluent 2 OSD on track change or media keys",
                ),
                s.media_flyout_enabled,
                "mf_enabled",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_mf_compact", "Compact Layout"),
                loc.get_or("SetSub_mf_compact", "Slimmer flyout card"),
                s.compact_layout,
                "mf_compact",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_mf_pos", "Flyout Screen Position"),
                loc.get_or("SetSub_mf_pos", "6 screen anchor points"),
                format!("{:?}", s.flyout_position),
                "mf_pos",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_mf_seekbar", "Show Seekbar & Duration"),
                loc.get_or(
                    "SetSub_mf_seekbar",
                    "Interactive scrub bar for supported players",
                ),
                s.seekbar_enabled,
                "mf_seekbar",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_mf_shuf_rep", "Show Shuffle & Repeat Buttons"),
                loc.get_or("SetSub_mf_shuf_rep", "Full playback mode controls"),
                s.shuffle_enabled && s.repeat_enabled,
                "mf_shuf_rep",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_mf_album_accent", "Use Album Art as Accent Color"),
                loc.get_or(
                    "SetSub_mf_album_accent",
                    "Tints flyout glow from dominant cover color",
                ),
                s.use_album_art_as_accent_color,
                "mf_album_accent",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_mf_always", "Always Display Media Flyout"),
                loc.get_or("SetSub_mf_always", "Keep flyout pinned on screen"),
                s.media_flyout_always_display,
                "mf_always",
            ),
            SettingRow::action(
                loc.get_or("SetTitle_test_mf", "Preview Media Flyout Now"),
                loc.get_or("SetSub_test_mf", "Trigger the Fluent Media OSD immediately"),
                loc.get_or("SetBtn_Show", "Show"),
                "test_mf",
            ),
        ],
    );

    push_all(
        SettingsSection::VolumeMixer,
        vec![
            SettingRow::toggle(
                loc.get_or("SetTitle_vol_enabled", "Enable Fluent Volume OSD"),
                loc.get_or(
                    "SetSub_vol_enabled",
                    "Replaces legacy Windows volume overlay",
                ),
                s.volume_control_enabled,
                "vol_enabled",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_vol_mixer", "Expandable Per-App Volume Mixer"),
                loc.get_or("SetSub_vol_mixer", "Adjust individual running app volumes"),
                s.volume_mixer_enabled,
                "vol_mixer",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_vol_highlight", "Highlight Active Audio Apps"),
                loc.get_or(
                    "SetSub_vol_highlight",
                    "Real-time WASAPI peak meter highlight",
                ),
                s.volume_mixer_highlight_active_apps,
                "vol_highlight",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_vol_above", "Position Volume Above Media Flyout"),
                loc.get_or("SetSub_vol_above", "Stacks cleanly above the Media OSD"),
                s.volume_control_above_media_flyout,
                "vol_above",
            ),
            SettingRow::action(
                loc.get_or("SetTitle_test_vol", "Preview Volume Mixer Now"),
                loc.get_or("SetSub_test_vol", "Opens Volume OSD expanded"),
                loc.get_or("SetBtn_Show", "Show"),
                "test_vol",
            ),
        ],
    );

    push_all(
        SettingsSection::LockKeys,
        vec![
            SettingRow::toggle(
                loc.get_or("SetTitle_lk_enabled", "Enable Lock Keys OSD"),
                loc.get_or(
                    "SetSub_lk_enabled",
                    "Shows Caps / Num / Scroll / Insert state",
                ),
                s.lock_keys_enabled,
                "lk_enabled",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_lk_caps", "Caps Lock Indicator"),
                loc.get_or("SetSub_lk_caps", "Show flyout on Caps Lock"),
                s.lock_keys_caps_enabled,
                "lk_caps",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_lk_num", "Num Lock Indicator"),
                loc.get_or("SetSub_lk_num", "Show flyout on Num Lock"),
                s.lock_keys_num_enabled,
                "lk_num",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_lk_scroll", "Scroll Lock & Insert"),
                loc.get_or("SetSub_lk_scroll", "Show flyout on Scroll Lock / Insert"),
                s.lock_keys_scroll_enabled,
                "lk_scroll",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_lk_anim", "Animated Lock Shackle & Bold UI"),
                loc.get_or("SetSub_lk_anim", "Smooth easing indicator bar"),
                s.lock_keys_animated,
                "lk_anim",
            ),
        ],
    );

    push_all(
        SettingsSection::NextUp,
        vec![
            SettingRow::toggle(
                loc.get_or("SetTitle_nu_enabled", "Enable 'Up Next' Track Flyout"),
                loc.get_or(
                    "SetSub_nu_enabled",
                    "Notifies cleanly when next track begins",
                ),
                s.next_up_enabled,
                "nu_enabled",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_nu_acrylic", "Acrylic Blur Backdrop"),
                loc.get_or("SetSub_nu_acrylic", "Translucent Fluent 2 Acrylic material"),
                s.next_up_acrylic_enabled,
                "nu_acrylic",
            ),
        ],
    );

    push_all(
        SettingsSection::TaskbarMedia,
        vec![
            SettingRow::toggle(
                loc.get_or("SetTitle_tm_enabled", "Enable Taskbar Media Widget"),
                loc.get_or(
                    "SetSub_tm_enabled",
                    "Album art, title, controls directly on dock",
                ),
                s.taskbar_widget_enabled,
                "tm_enabled",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_tm_ctrls", "Inline Playback Controls"),
                loc.get_or("SetSub_tm_ctrls", "Previous / Play-Pause / Next buttons"),
                s.taskbar_widget_controls_enabled,
                "tm_ctrls",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_tm_fixed", "Fixed Widget Width"),
                loc.get_or(
                    "SetSub_tm_fixed",
                    "Prevents dock items shifting when tracks change",
                ),
                s.taskbar_widget_fixed_width,
                "tm_fixed",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_tm_hide_idle", "Hide When Nothing Is Playing"),
                loc.get_or(
                    "SetSub_tm_hide_idle",
                    "Slides away a few seconds after playback stops, back in when it starts",
                ),
                s.taskbar_widget_hide_when_paused,
                "tm_hide_idle",
            ),
            SettingRow::toggle(
                loc.get_or(
                    "SetTitle_prefer_playing_media",
                    "Prefer Playing Media Session Automatically",
                ),
                loc.get_or(
                    "SetSub_prefer_playing_media",
                    "Keeps active Spotify/music ahead of paused YouTube browser tabs unless pinned",
                ),
                s.prefer_playing_media_session,
                "prefer_playing_media",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_tv_enabled", "Enable WASAPI Audio Visualizer"),
                loc.get_or(
                    "SetSub_tv_enabled",
                    "Real-time FFT spectrum bars (0% CPU when silent)",
                ),
                s.taskbar_visualizer_enabled,
                "tv_enabled",
            ),
            SettingRow::slider(
                loc.get_or("SetTitle_tv_bars", "Visualizer Bar Count (4 - 32)"),
                loc.get_or("SetSub_tv_bars", "Number of spectrum bars"),
                (s.taskbar_visualizer_bar_count.saturating_sub(4) as f32) / 28.0,
                s.taskbar_visualizer_bar_count.to_string(),
                "tv_bars",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_tv_centered", "Centered / Mirrored Bars"),
                loc.get_or("SetSub_tv_centered", "Symmetrical spectrum animation"),
                s.taskbar_visualizer_centered_bars,
                "tv_centered",
            ),
        ],
    );

    push_all(
        SettingsSection::AppFiltering,
        vec![
            SettingRow::toggle(
                loc.get_or("SetTitle_af_enabled", "Enable Media App Filtering"),
                loc.get_or(
                    "SetSub_af_enabled",
                    "Whitelist or blacklist apps from Media OSD & widget",
                ),
                s.app_filtering_enabled,
                "af_enabled",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_af_mode", "Filter Mode"),
                loc.get_or("SetSub_af_mode", "Whitelist / Blacklist"),
                format!("{:?}", s.app_filtering_mode),
                "af_mode",
            ),
        ],
    );

    let mut prof_rows = vec![
        SettingRow::action(
            loc.get_or(
                "SetTitle_prof_save_work",
                "Save Current Layout as 'Work' Profile",
            ),
            loc.get_or(
                "SetSub_prof_save_work",
                "Snapshots widgets, theme, hotkeys & width",
            ),
            loc.get_or("SetBtn_Save", "Save"),
            "prof_save_work",
        ),
        SettingRow::action(
            loc.get_or(
                "SetTitle_backup_export",
                "Export Full Backup Archive (.zip)",
            ),
            loc.get_or(
                "SetSub_backup_export",
                "Saves settings + all themes to Desktop",
            ),
            loc.get_or("SetBtn_Export", "Export"),
            "backup_export",
        ),
    ];
    for p in &s.profiles {
        prof_rows.push(SettingRow::action(
            format!("{}: {}", loc.get_or("SetBtn_Apply", "Apply"), p.name),
            format!("{} widgets", p.widgets.len()),
            loc.get_or("SetBtn_Apply", "Apply"),
            format!("prof_apply:{}", p.name),
        ));
    }
    push_all(SettingsSection::Profiles, prof_rows);

    push_all(
        SettingsSection::Hotkeys,
        vec![
            SettingRow::toggle(
                loc.get_or(
                    "SetTitle_hk_launcher_enabled",
                    "Enable Launcher Hotkey (Alt+Space)",
                ),
                loc.get_or(
                    "SetSub_hk_launcher_enabled",
                    "Turn off to avoid conflicts with Flow Launcher or PowerToys Run",
                ),
                s.launcher_hotkey != crate::config::HotkeyChoice::Disabled,
                "hk_launcher_enabled",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_hk_launcher", "Launcher Hotkey"),
                loc.get_or("SetSub_hk_launcher", "Global shortcut to open App Launcher"),
                s.launcher_hotkey.label().to_string(),
                "hk_launcher",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_hk_dock", "Dock Toggle Hotkey"),
                loc.get_or("SetSub_hk_dock", "Global shortcut to reveal/hide dock"),
                s.dock_hotkey.label().to_string(),
                "hk_dock",
            ),
            SettingRow::cycle(
                loc.get_or("SetTitle_start_action", "Start Button Action"),
                loc.get_or(
                    "SetSub_start_action",
                    "Windows Start Menu or Built-in Fuzzy Launcher",
                ),
                format!("{:?}", s.start_action),
                "start_action",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_show_bin", "Show Recycle Bin on Dock"),
                loc.get_or("SetSub_show_bin", "Toggle Recycle Bin on dock"),
                s.show_recycle_bin,
                "show_bin",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_win_nums", "Win+1..0 Dock Slot Shortcuts"),
                loc.get_or(
                    "SetSub_win_nums",
                    "Activate or launch apps 1-10 using Win + Number",
                ),
                s.win_number_shortcuts,
                "win_nums",
            ),
            SettingRow::toggle(
                loc.get_or("SetTitle_todo_hk", "Alt+T Quick To-Do Shortcut"),
                loc.get_or(
                    "SetSub_todo_hk",
                    "Opens Smart Launcher ready to capture a task",
                ),
                s.todo_hotkey_enabled,
                "todo_hk",
            ),
        ],
    );

    push_all(
        SettingsSection::About,
        vec![
            SettingRow::action(
                format!(
                    "BetterBetterTaskBar (BBTaskbar) v{} (Native Rust + Direct2D)",
                    env!("CARGO_PKG_VERSION")
                ),
                loc.get_or(
                    "SetSub_about",
                    "Native Rust · Direct2D · PowerToys integration · Zero .NET",
                ),
                loc.get_or("SetBtn_open_data", "Data Dir"),
                "open_data",
            ),
            match &st.update_available {
                // One row that turns from "Check now" into "Update now" once a release is found.
                Some(ver) => SettingRow::action(
                    loc.get_or("SetTitle_update_ready", "Update available: v{ver}")
                        .replace("{ver}", ver),
                    if st.update_status.is_empty() {
                        loc.get_or(
                            "SetSub_update_ready",
                            "You have v{cur}. Downloads, checks the SHA-256 and restarts the taskbar in a few seconds.",
                        )
                        .replace("{cur}", env!("CARGO_PKG_VERSION"))
                    } else {
                        st.update_status.clone()
                    },
                    loc.get_or("SetBtn_install_update", "Update Now"),
                    "install_update",
                ),
                None => SettingRow::action(
                    loc.get_or("SetTitle_check_update", "Check for Updates"),
                    if st.update_status.is_empty() {
                        loc.get_or("SetSub_check_update", "Looks for a newer release on GitHub")
                            .to_string()
                    } else {
                        st.update_status.clone()
                    },
                    loc.get_or("SetBtn_check_update", "Check Now"),
                    "check_update",
                ),
            },
            SettingRow::toggle(
                loc.get_or(
                    "SetTitle_auto_check_updates",
                    "Check for Updates Automatically",
                ),
                loc.get_or(
                    "SetSub_auto_check_updates",
                    "Once a day, in the background. Nothing installs without your click.",
                ),
                s.auto_check_updates,
                "auto_check_updates",
            ),
            SettingRow::action(
                loc.get_or("SetTitle_quit_app", "Restore Native Windows Taskbar & Quit"),
                loc.get_or("SetSub_quit_app", "Safely restores Shell_TrayWnd and exits"),
                loc.get_or("SetBtn_quit_app", "Restore & Quit"),
                "quit_app",
            ),
        ],
    );

    rows
}
