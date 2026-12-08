#![cfg_attr(not(test), windows_subsystem = "windows")]

use bettertaskbar::app;
use bettertaskbar::config::{Localization, SettingsStore};
use bettertaskbar::hardware::HardwareReader;
use bettertaskbar::layout::{DockMetrics, RectF};
use bettertaskbar::platform::monitors::enumerate_monitors;
use bettertaskbar::platform::recovery::{
    heartbeat_age_secs_at, heartbeat_path, install_panic_hook, restore_native_taskbars,
    run_watchdog, taskbar_journal_path,
};
use bettertaskbar::platform::shell::{
    is_scheduled_task_installed, set_scheduled_task_autostart, set_startup_enabled,
};
use bettertaskbar::platform::windows::enumerate_taskbar_windows;
use bettertaskbar::render::engine::RenderContext;
use bettertaskbar::render::primitives::draw_glass_surface;
use bettertaskbar::theme::{ThemeManager, ThemeTokens};
use bettertaskbar::ui::window_base::{create_popup_window, register_class};
use bettertaskbar::widgets::WIDGET_CATALOG;
use chrono::Utc;
use std::time::Instant;
use windows::core::HSTRING;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, FindWindowExW, PostMessageW, HWND_MESSAGE, WM_CLOSE,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--version") {
        println!(
            "BetterBetterTaskBar (BBTaskbar) v{}",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }

    if let Some(idx) = args.iter().position(|a| a == "--liquid-glass-preview") {
        attach_parent_console();
        let out = args
            .get(idx + 1)
            .cloned()
            .unwrap_or_else(|| "liquid-glass-preview.png".into());
        let mut opt = bettertaskbar::render::liquid_glass::PreviewOptions::default();
        let val = |name: &str| -> Option<String> {
            args.iter()
                .position(|a| a == name)
                .and_then(|i| args.get(i + 1).cloned())
        };
        let pair = |v: String| -> Option<(u32, u32)> {
            let (a, b) = v.split_once('x')?;
            Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
        };
        if let Some(b) = val("--backdrop") {
            opt.backdrop = Some(b.into());
        }
        if let Some(c) = val("--canvas").and_then(pair) {
            opt.canvas = c;
        }
        if let Some(b) = val("--bar").and_then(pair) {
            opt.bar = b;
        }
        if let Some(r) = val("--radius").and_then(|v| v.parse().ok()) {
            opt.radius = r;
        }
        if let Some(r) = val("--refraction").and_then(|v| v.parse().ok()) {
            opt.refraction = r;
        }
        if let Some(d) = val("--dispersion").and_then(|v| v.parse().ok()) {
            opt.dispersion = d;
        }
        if let Some(f) = val("--frost").and_then(|v| v.parse().ok()) {
            opt.frost = f;
        }
        if let Some(o) = val("--opacity").and_then(|v| v.parse().ok()) {
            opt.surface_opacity = o;
        }
        match val("--theme").as_deref() {
            Some("dark") => opt.adapt = bettertaskbar::render::liquid_glass::GlassAdapt::dock(true),
            Some("light") => {
                opt.adapt = bettertaskbar::render::liquid_glass::GlassAdapt::dock(false)
            }
            _ => {}
        }
        if let Some(c) = val("--cursor").and_then(|v| {
            let (a, b) = v.split_once(',')?;
            Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
        }) {
            opt.cursor = Some(c);
        }
        match bettertaskbar::render::liquid_glass::render_preview_png(
            std::path::Path::new(&out),
            &opt,
        ) {
            Ok(()) => println!("LIQUID_GLASS_PREVIEW: ok -> {out}"),
            Err(e) => {
                println!("LIQUID_GLASS_PREVIEW_ERROR: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if args.iter().any(|a| a == "--ai-quota-check") {
        // Prints what the AI quota widgets would show (no credentials are printed).
        attach_parent_console();
        let ag = bettertaskbar::config::AntigravityGroupsFlags::default();
        for q in bettertaskbar::hardware::AiUsageService::query_all(ag) {
            if !q.configured {
                continue;
            }
            println!(
                "{:<12} exact={:<5} 5h/A={:>5.1}% 7d/B={:>5.1}%  {}",
                q.provider.short_name(),
                q.exact,
                q.session_used_pct,
                q.weekly_used_pct,
                q.reset_countdown
            );
            for l in &q.detail_lines {
                println!("{:<12}   {l}", "");
            }
        }
        return;
    }

    if let Some(idx) = args.iter().position(|a| a == "--export-dock-qa") {
        attach_parent_console();
        let out = args
            .get(idx + 1)
            .cloned()
            .unwrap_or_else(|| "target/dock-qa".to_string());
        match bettertaskbar::ui::widget_gallery_export::export_dock_qa(std::path::Path::new(&out)) {
            Ok(n) => println!("EXPORT_DOCK_QA: ok -> {n} PNGs written to {out}"),
            Err(e) => {
                println!("EXPORT_DOCK_QA_ERROR: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(idx) = args.iter().position(|a| a == "--export-top-bar") {
        attach_parent_console();
        let out = args
            .get(idx + 1)
            .cloned()
            .unwrap_or_else(|| "target/top-bar".to_string());
        match bettertaskbar::ui::widget_gallery_export::export_top_bar_widgets(
            std::path::Path::new(&out),
        ) {
            Ok(n) => println!("EXPORT_TOP_BAR: ok -> {n} PNGs written to {out}"),
            Err(e) => {
                println!("EXPORT_TOP_BAR_ERROR: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(idx) = args.iter().position(|a| a == "--export-widget-phase") {
        attach_parent_console();
        let phase: u32 = args.get(idx + 1).and_then(|v| v.parse().ok()).unwrap_or(1);
        let out = args
            .get(idx + 2)
            .cloned()
            .unwrap_or_else(|| format!("target/widget-phase-{phase}"));
        match bettertaskbar::ui::widget_gallery_export::export_widget_phase(
            std::path::Path::new(&out),
            phase,
        ) {
            Ok(n) => println!("EXPORT_WIDGET_PHASE: ok -> {n} PNGs written to {out}"),
            Err(e) => {
                println!("EXPORT_WIDGET_PHASE_ERROR: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if let Some(idx) = args.iter().position(|a| a == "--export-everyday-widgets") {
        attach_parent_console();
        let out = args
            .get(idx + 1)
            .cloned()
            .unwrap_or_else(|| "target/everyday-widgets".into());
        match bettertaskbar::ui::widget_gallery_export::export_everyday_widget_states(
            std::path::Path::new(&out),
        ) {
            Ok(n) => println!("EXPORT_EVERYDAY_WIDGETS: ok -> {n} PNGs written to {out}"),
            Err(e) => {
                println!("EXPORT_EVERYDAY_WIDGETS_ERROR: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if let Some(idx) = args.iter().position(|a| a == "--export-widget-screens") {
        attach_parent_console();
        let out = args
            .get(idx + 1)
            .cloned()
            .unwrap_or_else(|| "docs/assets/widgets".into());
        match bettertaskbar::ui::widget_gallery_export::export_all_widget_screens(
            std::path::Path::new(&out),
        ) {
            Ok(n) => println!("EXPORT_WIDGET_SCREENS: ok -> {n} PNGs written to {out}"),
            Err(e) => {
                println!("EXPORT_WIDGET_SCREENS_ERROR: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if args.iter().any(|a| a == "--check-update") {
        attach_parent_console();
        let current = env!("CARGO_PKG_VERSION");
        match bettertaskbar::platform::updater::check_latest_release() {
            Ok(rel) => {
                let newer =
                    bettertaskbar::platform::updater::is_newer_version(current, &rel.version);
                println!(
                    "UPDATE_CHECK: current={} latest={} update_available={} url={}",
                    current, rel.version, newer, rel.html_url
                );
            }
            Err(err) => {
                println!("UPDATE_CHECK_ERROR: current={} err={}", current, err);
            }
        }
        return;
    }

    if let Some(idx) = args.iter().position(|a| a == "--apply-update") {
        if let (Some(staged), Some(target), Some(pid_str)) =
            (args.get(idx + 1), args.get(idx + 2), args.get(idx + 3))
        {
            if let Ok(parent_pid) = pid_str.parse::<u32>() {
                // So a failed swap leaves a line in log.txt instead of vanishing.
                bettertaskbar::log::init_logger();
                let _ = bettertaskbar::platform::updater::run_apply_update(
                    std::path::Path::new(staged),
                    std::path::Path::new(target),
                    parent_pid,
                );
            }
        }
        return;
    }

    if args.iter().any(|a| a == "--restore") {
        restore_native_taskbars();
        return;
    }

    if let Some(idx) = args.iter().position(|a| a == "--watchdog") {
        if let Some(pid_str) = args.get(idx + 1) {
            if let Ok(pid) = pid_str.parse::<u32>() {
                let auto_restart = args.iter().any(|a| a == "--auto-restart");
                // Without this the watchdog's recovery/relaunch/circuit-breaker events
                // were silently dropped from log.txt.
                bettertaskbar::log::init_logger();
                run_watchdog(pid, auto_restart);
            }
        }
        return;
    }

    if args.iter().any(|a| a == "--install-autostart") {
        attach_parent_console();
        set_startup_enabled(true);
        let task_ok = set_scheduled_task_autostart(true);
        let mut s = SettingsStore::load();
        s.start_with_windows = true;
        s.scheduled_task_autostart = task_ok;
        let _ = SettingsStore::save(&s);
        println!(
            "AUTOSTART_INSTALLED: hkcu_run=true, scheduled_task={}",
            task_ok
        );
        return;
    }

    if args.iter().any(|a| a == "--uninstall-autostart") {
        attach_parent_console();
        set_startup_enabled(false);
        let _ = set_scheduled_task_autostart(false);
        let mut s = SettingsStore::load();
        s.start_with_windows = false;
        s.scheduled_task_autostart = false;
        let _ = SettingsStore::save(&s);
        println!("AUTOSTART_REMOVED: hkcu_run=false, scheduled_task=false");
        return;
    }

    if args.iter().any(|a| a == "--health") {
        attach_parent_console();
        let hb_age = heartbeat_age_secs_at(&heartbeat_path(), Utc::now().timestamp());
        let journal = taskbar_journal_path().exists();
        let sched = is_scheduled_task_installed();
        let monitors = enumerate_monitors().len();
        let themes = ThemeManager::list_themes().len();
        println!(
            "HEALTH OK: journal_pending={}, heartbeat_age_s={:?}, scheduled_task={}, monitors={}, themes={}, widgets={}",
            journal,
            hb_age,
            sched,
            monitors,
            themes,
            WIDGET_CATALOG.len()
        );
        return;
    }

    if let Some(idx) = args.iter().position(|a| a == "--click-slot") {
        // Automation: click a dock / top-bar slot (e.g. "widget:Weather", "tray",
        // "quicksettings") in the running instance. `--right` sends a right click.
        attach_parent_console();
        let Some(key) = args.get(idx + 1).cloned() else {
            println!("usage: --click-slot <key> [--right]");
            return;
        };
        let right = args.iter().any(|a| a == "--right");
        unsafe {
            use windows::Win32::System::DataExchange::COPYDATASTRUCT;
            use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_COPYDATA};
            let cls = HSTRING::from("BetterTaskbar_Controller");
            let Ok(h) = FindWindowExW(HWND_MESSAGE, None, &cls, None) else {
                println!("CLICK_SLOT: BBTaskbar is not running");
                return;
            };
            let data = COPYDATASTRUCT {
                dwData: if right {
                    bettertaskbar::app::SLOT_CLICK_RIGHT
                } else {
                    bettertaskbar::app::SLOT_CLICK_LEFT
                },
                cbData: key.len() as u32,
                lpData: key.as_ptr() as *mut core::ffi::c_void,
            };
            let r = SendMessageW(
                h,
                WM_COPYDATA,
                WPARAM(0),
                LPARAM(&data as *const _ as isize),
            );
            println!(
                "CLICK_SLOT: {} -> {}",
                key,
                if r.0 != 0 {
                    "ok"
                } else {
                    "not found (see log.txt)"
                }
            );
        }
        return;
    }

    if args.iter().any(|a| a == "--quit") {
        // Clean shutdown of a running instance (restores the native taskbar), without
        // starting a new one. Used by scripts and automated UI tests.
        unsafe {
            let cls = HSTRING::from("BetterTaskbar_Controller");
            if let Ok(existing) = FindWindowExW(HWND_MESSAGE, None, &cls, None) {
                if !existing.0.is_null() {
                    let _ = PostMessageW(existing, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
        return;
    }

    if args.iter().any(|a| a == "--restart") {
        unsafe {
            let cls = HSTRING::from("BetterTaskbar_Controller");
            if let Ok(existing) = FindWindowExW(HWND_MESSAGE, None, &cls, None) {
                if !existing.0.is_null() {
                    let _ = PostMessageW(existing, WM_CLOSE, WPARAM(0), LPARAM(0));
                    // Wait for the old instance to finish restoring the native taskbar
                    // and release its single-instance lock; starting earlier makes this
                    // process exit as a duplicate and leaves no bar running.
                    let deadline = Instant::now() + std::time::Duration::from_secs(8);
                    while Instant::now() < deadline {
                        std::thread::sleep(std::time::Duration::from_millis(150));
                        let still = FindWindowExW(HWND_MESSAGE, None, &cls, None)
                            .is_ok_and(|h| !h.0.is_null());
                        if !still {
                            break;
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
            }
        }
    }

    if args.iter().any(|a| a == "--smoke-test") {
        attach_parent_console();
        run_smoke_test();
        return;
    }

    if args.iter().any(|a| a == "--perf-bench") {
        attach_parent_console();
        run_perf_bench();
        return;
    }

    install_panic_hook();
    let open_settings = args.iter().any(|a| a == "--settings");
    app::run_interactive(open_settings);
}

fn attach_parent_console() {
    unsafe {
        let _ = windows::Win32::System::Console::AttachConsole(
            windows::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

fn run_smoke_test() {
    ThemeManager::install_bundled_themes();
    let settings = SettingsStore::load();
    let _tokens = ThemeManager::load_tokens(settings.theme, settings.theme_pack.as_deref());
    let loc = Localization::new(&settings.language);
    let monitors = enumerate_monitors();
    let wins = enumerate_taskbar_windows(std::process::id(), false);
    let mut hw = HardwareReader::new();
    let snap = hw.sample(true);
    let geom = DockMetrics::compute_geometry(
        &settings,
        monitors
            .first()
            .map(|m| m.bounds)
            .unwrap_or(RectF::new(0.0, 0.0, 1920.0, 1080.0)),
        480.0,
    );
    let d2d_ok = RenderContext::new().is_ok();

    println!(
        "SMOKE_TEST OK: locale={}, themes={}, monitors={}, tracked_windows={}, cpu={:.1}%, ram={:.1}%, dock_rect={}x{}, d2d={}",
        loc.active_code(),
        ThemeManager::list_themes().len(),
        monitors.len(),
        wins.len(),
        snap.cpu_percent,
        snap.ram_percent,
        geom.bar_rect.width,
        geom.bar_rect.height,
        d2d_ok
    );
}

fn run_perf_bench() {
    unsafe extern "system" fn bench_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    let ctx = RenderContext::new().expect("Direct2D RenderContext");
    register_class("BetterTaskbar_Bench", Some(bench_proc));
    // Hidden off-screen window (never shown, never hides Shell_TrayWnd)
    let hwnd = create_popup_window(
        "BetterTaskbar_Bench",
        "Bench",
        RectF::new(-4000.0, -4000.0, 900.0, 64.0),
        true,
        false,
        0,
    )
    .expect("bench HWND");
    let mut target = ctx
        .create_hwnd_target(hwnd, 900, 64)
        .expect("D2D HwndTarget");
    let bench_rt = target.rt().expect("D2D HwndTarget");
    let tokens = ThemeTokens::aurora_dark();

    let t0 = Instant::now();
    for _ in 0..200 {
        unsafe {
            let rt = &bench_rt;
            rt.BeginDraw();
            rt.Clear(Some(&bettertaskbar::render::engine::d2d_color(
                bettertaskbar::theme::ColorRgba::new(0.0, 0.0, 0.0, 0.0),
            )));
            draw_glass_surface(
                rt,
                RectF::new(2.0, 2.0, 896.0, 60.0),
                16.0,
                tokens.dock_material_top,
                tokens.dock_material_bottom,
                tokens.border_rim,
                1.0,
                Some(tokens.sheen_color),
            );
            let _ = rt.EndDraw(None, None);
        }
    }
    let elapsed_us = t0.elapsed().as_micros();
    let avg_frame_us = elapsed_us as f64 / 200.0;

    let (rss_mb, cpu_ms) = unsafe {
        let proc = GetCurrentProcess();
        let mut pmc = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        let _ = GetProcessMemoryInfo(proc, &mut pmc, pmc.cb);
        let rss = pmc.WorkingSetSize as f64 / (1024.0 * 1024.0);

        let (mut cr, mut ex, mut kt, mut ut) = Default::default();
        let _ = GetProcessTimes(proc, &mut cr, &mut ex, &mut kt, &mut ut);
        let k_ms = (((kt.dwHighDateTime as u64) << 32) | kt.dwLowDateTime as u64) as f64 / 10_000.0;
        let u_ms = (((ut.dwHighDateTime as u64) << 32) | ut.dwLowDateTime as u64) as f64 / 10_000.0;
        (rss, k_ms + u_ms)
    };

    unsafe {
        let _ = DestroyWindow(hwnd);
    }

    println!(
        "PERF_BENCH: working_set_mb={:.2} MB | total_cpu_time_ms={:.2} ms | d2d_avg_frame_us={:.1} us (200 frames)",
        rss_mb, cpu_ms, avg_frame_us
    );
}
