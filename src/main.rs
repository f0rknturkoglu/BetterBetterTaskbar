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
                    std::thread::sleep(std::time::Duration::from_millis(800));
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
