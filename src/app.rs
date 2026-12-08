use crate::automations::{AutomationEngine, AutomationTrigger};
use crate::config::{AppSettings, EmptySpaceDoubleClickAction, Localization, SettingsStore};
use crate::hardware::{
    eject_usb_drive, list_removable_usb_drives, market::fetch_crypto_tickers, AiProviderId,
    AiUsageService, BrightnessController, HardwareReader, HardwareSnapshot, MarketSnapshot,
    ProcessSampler, QuickSettingsAction, QuickSettingsService, RemovableDrive, TopProcessStats,
    WeatherService, WeatherSnapshot, WirelessBatteryAggregator, WirelessDeviceBattery,
};
use crate::layout::{AutoHideController, AutoHideState, RectF};
use crate::log;
use crate::media::{
    smtc::filter_session_id, AudioCommand, AudioEngine, AudioVisualizer, MediaCommand,
    MediaPlaybackState, SmtcManager,
};
use crate::platform::hotkeys::{HotkeyEvent, HotkeyWorker};
use crate::platform::jumplist::import_windows_taskbar_pins;
use crate::platform::monitors::{
    enumerate_monitors, is_fullscreen_app_running, monitor_with_cursor, MonitorInfoData,
};
use crate::platform::osd_suppress::show_native_volume_osd;
use crate::platform::recovery::{
    heal_pending_journals_on_startup, mark_clean_exit, restore_native_taskbars, write_heartbeat,
};
use crate::platform::shell::{
    close_virtual_desktop, is_scheduled_task_installed, lock_workstation, new_virtual_desktop,
    open_clipboard_history, open_folder, open_ms_settings, open_notifications_center,
    open_recent_files_folder, open_recycle_bin, open_snipping_tool, open_task_manager,
    open_task_view, open_touch_keyboard, open_url, read_clipboard_preview, restart_workstation,
    sample_cursor_pixel_hex, set_scheduled_task_autostart, set_startup_enabled,
    shutdown_workstation, sleep_workstation, switch_virtual_desktop, toggle_on_screen_keyboard,
    toggle_show_desktop,
};
use crate::platform::taskbar::{AppBarRegistration, TaskbarReplacementSession};
use crate::platform::tray::{discover_tray_apps, OwnTrayIcon, TrayAppItem};
use crate::platform::windows::{
    activate_or_toggle_window, center_window_in_rect, close_window, enumerate_taskbar_windows,
    launch_app, minimize_window, move_window_to_rect, open_file_location, project_running_apps,
    query_virtual_desktop_state, snap_window_half, start_win_event_listener,
    terminate_process_by_pid, toggle_maximize_window, toggle_window_always_on_top, TrackedWindow,
    WindowTrackerEvent,
};
use crate::productivity::{
    calendar::{next_upcoming_event, sync_ical_feeds, CalendarEvent},
    NotesStore, ScreenTimeTracker, SmartCommand, TodoStore,
};
use crate::theme::{ThemeManager, ThemeTokens};
use crate::ui::dock_window::{BarRole, DockAction, DockWindow, TopBarActiveApp};
use crate::ui::dynamic_island::DynamicIslandWindow;
use crate::ui::launcher::LauncherWindow;
use crate::ui::lockkeys_flyout::LockKeysFlyoutWindow;
use crate::ui::media_flyout::{MediaFlyoutAction, MediaFlyoutWindow};
use crate::ui::nextup_flyout::NextUpFlyoutWindow;
use crate::ui::preview_window::PreviewWindow;
use crate::ui::settings_window::{SettingsUiAction, SettingsWindow};
use crate::ui::tray_popup::{TrayPopupAction, TrayPopupWindow};
use crate::ui::volume_flyout::VolumeFlyoutWindow;
use crate::ui::widget_popover::PopoverContent;
use crate::ui::window_base::{register_class, WM_APP_STATE_UPDATED, WM_APP_TRAY_CALLBACK};
use crate::widgets::focus::{CountdownState, FocusTimerState, StopwatchState};
use crate::widgets::WidgetDataContext;
use chrono::Utc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CAPITAL, VK_INSERT, VK_NUMLOCK, VK_SCROLL};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow, GetMessageW,
    GetWindowLongPtrW, KillTimer, PostMessageW, PostQuitMessage, RegisterShellHookWindow,
    RegisterWindowMessageW, SetTimer, SetWindowLongPtrW, TranslateMessage, CREATESTRUCTW,
    GWLP_USERDATA, HWND_MESSAGE, MSG, WM_CLOSE, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_LBUTTONUP,
    WM_NCCREATE, WM_QUERYENDSESSION, WM_QUIT, WM_RBUTTONUP, WM_TIMER,
};

const CONTROLLER_CLASS: &str = "BetterTaskbar_Controller";
/// `COPYDATASTRUCT::dwData` tags for `--click-slot`.
pub const SLOT_CLICK_LEFT: usize = 0xBB01;
pub const SLOT_CLICK_RIGHT: usize = 0xBB02;
const TIMER_1HZ: usize = 100;
const TIMER_AUTOHIDE: usize = 101;
static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);
static SHELL_HOOK_MSG: AtomicU32 = AtomicU32::new(0);

pub fn run_interactive(open_settings_on_start: bool) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        // Single-instance check
        let mutex_name = HSTRING::from("Local\\BetterTaskbar_SingleInstance_Mutex");
        let _mutex = CreateMutexW(None, true, &mutex_name);
        if windows::Win32::Foundation::GetLastError()
            == windows::Win32::Foundation::ERROR_ALREADY_EXISTS
        {
            log::info("Another BetterTaskbar instance is already running; exiting");
            if open_settings_on_start {
                // Start-menu "BBTaskbar Settings" shortcut while the bar is running.
                let cls = HSTRING::from("BetterTaskbar_Controller");
                if let Ok(existing) = windows::Win32::UI::WindowsAndMessaging::FindWindowExW(
                    windows::Win32::UI::WindowsAndMessaging::HWND_MESSAGE,
                    None,
                    &cls,
                    None,
                ) {
                    if !existing.0.is_null() {
                        let _ = PostMessageW(
                            existing,
                            crate::ui::window_base::WM_APP_OPEN_SETTINGS,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
            return;
        }
    }

    log::init_logger();
    log::info("BetterTaskbar starting up");

    // Self-healing startup before touching desktop
    heal_pending_journals_on_startup();
    ThemeManager::install_bundled_themes();

    let settings = SettingsStore::load();
    set_startup_enabled(settings.start_with_windows);
    if settings.scheduled_task_autostart && !is_scheduled_task_installed() {
        let _ = set_scheduled_task_autostart(true);
    }
    let tokens = ThemeManager::tokens_for(&settings);
    let loc = Localization::new(&settings.language);

    unsafe {
        let tb_msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        TASKBAR_CREATED_MSG.store(tb_msg, Ordering::SeqCst);
    }

    register_class(CONTROLLER_CLASS, Some(ctrl_wnd_proc));
    let ctrl_hwnd = unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(
            Default::default(),
            &HSTRING::from(CONTROLLER_CLASS),
            &HSTRING::from("BetterTaskbarCtrl"),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinst,
            None,
        )
        .unwrap_or_default()
    };
    unsafe {
        if !ctrl_hwnd.0.is_null() {
            let _ = RegisterShellHookWindow(ctrl_hwnd);
            let sh_msg = RegisterWindowMessageW(w!("SHELLHOOK"));
            SHELL_HOOK_MSG.store(sh_msg, Ordering::SeqCst);
        }
    }

    let wake_cb: Arc<dyn Fn() + Send + Sync> = {
        let h_raw = ctrl_hwnd.0 as usize;
        Arc::new(move || unsafe {
            let h = HWND(h_raw as *mut core::ffi::c_void);
            if !h.0.is_null() {
                let _ = PostMessageW(h, WM_APP_STATE_UPDATED, WPARAM(0), LPARAM(0));
            }
        })
    };

    // Spectrum frames get their own coalesced message so they repaint the dock without
    // running the full refresh (media, audio, flyouts, slot rebuild) 30 times a second.
    let viz_pending = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let viz_cb: Arc<dyn Fn() + Send + Sync> = {
        let h_raw = ctrl_hwnd.0 as usize;
        let pending = Arc::clone(&viz_pending);
        Arc::new(move || unsafe {
            let h = HWND(h_raw as *mut core::ffi::c_void);
            if !h.0.is_null() && !pending.swap(true, std::sync::atomic::Ordering::AcqRel) {
                let _ = PostMessageW(
                    h,
                    crate::ui::window_base::WM_APP_VIZ_FRAME,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        })
    };

    crate::ui::window_base::set_wake_target(ctrl_hwnd);

    // Channels
    let (dock_tx, dock_rx) = mpsc::channel::<DockAction>();
    let (mf_tx, mf_rx) = mpsc::channel::<MediaFlyoutAction>();
    let (tray_tx, tray_rx) = mpsc::channel::<TrayPopupAction>();
    let (set_tx, set_rx) = mpsc::channel::<SettingsUiAction>();
    let (hk_tx, hk_rx) = mpsc::channel::<HotkeyEvent>();
    let (hc_tx, hc_rx) = mpsc::channel::<crate::platform::hot_corners::Corner>();
    let hot_corners = crate::platform::hot_corners::HotCornerWorker::start(hc_tx);
    let (win_tx, win_rx) = mpsc::channel::<WindowTrackerEvent>();
    let (wx_tx, wx_rx) = mpsc::channel::<Option<WeatherSnapshot>>();
    let (smart_tx, smart_rx) = mpsc::channel::<SmartCommand>();
    let (cal_tx, cal_rx) = mpsc::channel::<Vec<CalendarEvent>>();
    let (mkt_tx, mkt_rx) = mpsc::channel::<MarketSnapshot>();
    let (ai_tx, ai_rx) = mpsc::channel::<Vec<crate::hardware::AiQuotaInfo>>();
    let (script_tx, script_rx) = mpsc::channel::<crate::widgets::CustomScriptOutput>();
    let (upd_tx, upd_rx) = mpsc::channel::<Result<crate::platform::updater::ReleaseInfo, String>>();
    let (install_upd_tx, install_upd_rx) = mpsc::channel::<Result<std::path::PathBuf, String>>();
    let (stream_tx, stream_rx) = mpsc::channel::<(String, crate::widgets::CustomScriptOutput)>();
    let (accent_tx, accent_rx) = mpsc::channel::<Option<crate::theme::ColorRgba>>();

    let mut stream_mgr = crate::widgets::ScriptStreamManager::new(stream_tx, Arc::clone(&wake_cb));
    stream_mgr.sync_configs(&settings.custom_widgets);

    if settings.accent_source == crate::config::AccentColorSource::WallpaperDominant {
        let tx = accent_tx.clone();
        let wake = Arc::clone(&wake_cb);
        std::thread::Builder::new()
            .name("bt-wallpaper-accent".into())
            .spawn(move || {
                let _ = tx.send(crate::theme::wallpaper::sample_wallpaper_accent());
                wake();
            })
            .ok();
    }

    // Background engines
    let smtc = SmtcManager::start(Arc::clone(&wake_cb));
    smtc.send(MediaCommand::SetPreferPlaying(
        settings.prefer_playing_media_session,
    ));
    if !settings.pinned_session_id.trim().is_empty() {
        smtc.send(MediaCommand::SelectSession(
            settings.pinned_session_id.clone(),
        ));
    }
    let audio = AudioEngine::start(Arc::clone(&wake_cb));
    let visualizer = AudioVisualizer::start(Arc::clone(&viz_cb));
    visualizer.configure(
        settings.taskbar_visualizer_enabled,
        settings.taskbar_visualizer_bar_count,
        settings.taskbar_visualizer_audio_sensitivity,
        settings.taskbar_visualizer_audio_peak_level,
        settings.taskbar_visualizer_centered_bars,
    );

    let hotkeys = HotkeyWorker::start(
        hk_tx.clone(),
        settings.launcher_hotkey,
        settings.dock_hotkey,
        settings.volume_flyout_shortcut_enabled,
        settings.todo_hotkey_enabled,
        false, // Win+1..0 are handled in the keyboard hook (see WIN_NUMBERS)
    );
    start_win_event_listener(win_tx);

    let initial_weather_city = settings.weather_city.clone();
    crate::platform::hotkeys::SWALLOW_VOLUME_KEYS.store(
        settings.volume_control_enabled,
        std::sync::atomic::Ordering::Relaxed,
    );
    // With the native taskbar replaced, Win+1..0 belong to our dock.
    crate::platform::hotkeys::WIN_NUMBERS.store(
        settings.win_number_shortcuts || settings.replace_native_taskbar,
        std::sync::atomic::Ordering::Relaxed,
    );
    // Initial weather fetch on background thread
    {
        let city = settings.weather_city.clone();
        let wake = Arc::clone(&wake_cb);
        let tx = wx_tx.clone();
        std::thread::Builder::new()
            .name("bt-weather".into())
            .spawn(move || {
                let snap = WeatherService::fetch_weather(&city);
                let _ = tx.send(snap);
                wake();
            })
            .ok();
    }

    // Create docks BEFORE hiding native taskbar; retry up to 3 times if monitors/DWM are still initializing on boot
    let mut monitors = enumerate_monitors();
    let mut docks = Vec::new();
    let mut islands = Vec::new();
    let mut appbars = Vec::new();
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(500));
            monitors = enumerate_monitors();
        }
        docks.clear();
        islands.clear();
        appbars.clear();
        for (idx, mon) in monitors.iter().enumerate() {
            if idx == 0 || settings.show_on_all_monitors {
                if let Some(d) =
                    DockWindow::new(mon.clone(), idx == 0, &settings, &tokens, dock_tx.clone())
                {
                    if settings.replace_native_taskbar {
                        let ab = AppBarRegistration::new(d.hwnd);
                        ab.update(
                            settings.edge,
                            d.bar_screen_rect(),
                            mon.bounds,
                            settings.auto_hide == crate::config::AutoHideMode::Disabled,
                        );
                        appbars.push(ab);
                    }
                    docks.push(d);
                }
                if let Some(isl) =
                    DynamicIslandWindow::new(&mon.device_name, &settings, &tokens, dock_tx.clone())
                {
                    islands.push(isl);
                }
            }
        }
        if !docks.is_empty() {
            break;
        }
        log::warn("Dock creation retry waiting for display initialization");
    }

    if settings.replace_native_taskbar && !docks.is_empty() {
        TaskbarReplacementSession::begin(settings.self_healing_auto_restart);
    }
    write_heartbeat();

    let preview = PreviewWindow::new(&settings, &tokens);
    let media_flyout = MediaFlyoutWindow::new(&settings, &tokens, mf_tx);
    let widget_popover =
        crate::ui::widget_popover::WidgetPopover::new(&settings, &tokens, dock_tx.clone());
    let volume_flyout = VolumeFlyoutWindow::new(&settings, &tokens, audio.sender());
    let nextup_flyout = NextUpFlyoutWindow::new(&settings, &tokens, loc.get("UpNext"));
    let lockkeys_flyout = LockKeysFlyoutWindow::new(&settings, &tokens);
    let launcher = LauncherWindow::new(&settings, &tokens, smart_tx);
    let tray_popup = TrayPopupWindow::new(&settings, &tokens, tray_tx);
    let stack_popup = crate::ui::stack_popup::StackPopup::new(&tokens);
    let mut settings_win = SettingsWindow::new(&settings, &tokens, set_tx);
    crate::platform::updater::cleanup_update_leftovers();
    let own_tray = Some(OwnTrayIcon::new(
        ctrl_hwnd,
        WM_APP_TRAY_CALLBACK,
        settings.tray_icon_hide,
    ));

    if open_settings_on_start {
        let mon_opt = monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| monitors.first());
        if let (Some(ref mut sw), Some(mon)) = (&mut settings_win, mon_opt) {
            sw.open(mon, &settings, &tokens);
        }
    }

    let own_pid = std::process::id();
    let mut hw_reader = HardwareReader::new();
    let hw_snap = hw_reader.sample(true);
    let brightness_ctrl = BrightnessController::new();
    let brightness_pct = brightness_ctrl.current();
    let focus_state = FocusTimerState::new(
        settings.focus_minutes,
        settings.focus_break_minutes,
        settings.focus_sessions,
    );
    let dnd_enabled = settings.focus_mode_enabled;
    crate::platform::powertoys::set_always_awake(settings.powertoys_always_awake);

    let mut state = Box::new(AppController {
        _ctrl_hwnd: ctrl_hwnd,
        wake_cb,
        settings,
        tokens,
        loc,
        monitors,
        docks,
        top_bars: Vec::new(),
        islands,
        _appbars: appbars,
        top_appbars: Vec::new(),
        own_tray,
        preview,
        media_flyout,
        widget_popover,
        media_anchor: None,
        audio_anchor: None,
        volume_flyout,
        nextup_flyout,
        lockkeys_flyout,
        countdown_done_at: None,
        launcher,
        tray_popup,
        stack_popup,
        settings_win,
        smtc,
        audio,
        visualizer,
        hw_reader,
        hw_snap,
        weather: None,
        wireless: Vec::new(),
        ai_quotas: Vec::new(),
        proc_sampler: ProcessSampler::new(),
        top_procs: TopProcessStats::default(),
        brightness_ctrl,
        brightness_pct,
        usb_drives: Vec::new(),
        market: MarketSnapshot::default(),
        automations: AutomationEngine::default(),
        screen_time: ScreenTimeTracker::default(),
        todos: TodoStore::default(),
        notes: NotesStore::default(),
        calendar_events: Vec::new(),
        virtual_desktop_index: 1,
        virtual_desktop_count: 1,
        clipboard_preview: String::new(),
        dnd_enabled,
        focus_state,
        stopwatch: StopwatchState::default(),
        countdown: CountdownState::default(),
        autohide: AutoHideController::default(),
        last_autohide_hidden: false,
        autohide_leave_since: None,
        autohide_timer_on: false,
        top_bar_fs_hover_since: None,
        top_bar_fs_leave_since: None,
        top_bar_fs_revealed: false,
        last_top_bar_hidden: false,
        tracked_windows: enumerate_taskbar_windows(own_pid, false),
        last_fg_window: None,
        flashing_hwnds: std::collections::HashSet::new(),
        color_pick_due: None,
        last_wireless_poll: Instant::now() - Duration::from_secs(60),
        last_ai_poll: Instant::now() - Duration::from_secs(60),
        ai_poll_in_flight: false,
        last_ai_updated: None,
        ai_popover_show_all: false,
        ai_popover_focused: None,
        last_kbd_target_hwnd: None,
        recent_files_cache: Vec::new(),
        color_history: Vec::new(),
        last_proc_poll: Instant::now() - Duration::from_secs(60),
        last_tray_poll: Instant::now() - Duration::from_secs(10),
        pinned_tray_items: Vec::new(),
        last_usb_poll: Instant::now() - Duration::from_secs(60),
        last_clip_poll: Instant::now() - Duration::from_secs(60),
        last_recent_poll: Instant::now() - Duration::from_secs(600),
        last_market_poll: Instant::now() - Duration::from_secs(120),
        last_cal_poll: Instant::now() - Duration::from_secs(600),
        last_volume: -1.0,
        last_track_title: String::new(),
        heartbeat_tick: 0,
        dock_tx,
        dock_rx,
        mf_rx,
        tray_rx,
        set_rx,
        hk_tx,
        hk_rx,
        hotkeys: Some(hotkeys),
        hc_rx,
        hot_corners,
        win_rx,
        wx_rx,
        viz_pending,
        last_viz_has_content: false,
        wx_tx,
        last_weather_poll: Instant::now(),
        last_weather_city: initial_weather_city,
        smart_rx,
        cal_tx,
        cal_rx,
        mkt_tx,
        mkt_rx,
        ai_tx,
        ai_rx,
        script_tx,
        script_rx,
        custom_script_output: crate::widgets::CustomScriptOutput::default(),
        last_script_poll: Instant::now() - Duration::from_secs(600),
        script_poll_in_flight: false,
        upd_tx,
        upd_rx,
        install_upd_tx,
        install_upd_rx,
        pending_release: None,
        upd_check_in_flight: false,
        upd_check_silent: false,
        custom_widget_outputs: std::collections::HashMap::new(),
        last_custom_polls: std::collections::HashMap::new(),
        stream_mgr,
        stream_rx,
        wallpaper_accent: None,
        accent_tx,
        accent_rx,
        last_wireless_levels: std::collections::HashMap::new(),
    });

    // Builds the optional top status bar (and its AppBar reservation) when it is enabled
    // at startup; afterwards it only runs again when the relevant settings change.
    if state.settings.top_bar.enabled {
        state.sync_monitors_and_docks();
    }
    state.configure_hot_corners();
    state.sync_autohide_timer();
    state.refresh_all(true);

    unsafe {
        let ptr = (&mut *state as *mut AppController) as isize;
        SetWindowLongPtrW(ctrl_hwnd, GWLP_USERDATA, ptr);
        SetTimer(ctrl_hwnd, TIMER_1HZ, 1000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_QUIT {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            // Clicks, keys, wheel and drops in our windows queue actions on channels:
            // handle them now rather than on the next wake.
            let m = msg.message;
            if msg.hwnd != ctrl_hwnd
                && ((0x100..=0x109).contains(&m) || (0x201..=0x20E).contains(&m) || m == 0x233)
            {
                (*(ptr as *mut AppController)).drain_events();
            }
        }
        let _ = KillTimer(ctrl_hwnd, TIMER_1HZ);
        let _ = KillTimer(ctrl_hwnd, TIMER_AUTOHIDE);
    }

    // Guaranteed clean shutdown
    show_native_volume_osd();
    mark_clean_exit();
    TaskbarReplacementSession::end();
    log::info("BetterTaskbar exited cleanly");
}

struct AppController {
    _ctrl_hwnd: HWND,
    wake_cb: Arc<dyn Fn() + Send + Sync>,
    settings: AppSettings,
    tokens: ThemeTokens,
    loc: Localization,
    monitors: Vec<MonitorInfoData>,
    docks: Vec<DockWindow>,
    top_bars: Vec<DockWindow>,
    islands: Vec<DynamicIslandWindow>,
    _appbars: Vec<AppBarRegistration>,
    top_appbars: Vec<AppBarRegistration>,
    own_tray: Option<OwnTrayIcon>,
    preview: Option<PreviewWindow>,
    media_flyout: Option<MediaFlyoutWindow>,
    widget_popover: Option<crate::ui::widget_popover::WidgetPopover>,
    /// Screen rects of the dock's Media / Audio widgets (primary dock) so their flyouts
    /// open right above them instead of at a fixed screen corner.
    media_anchor: Option<RectF>,
    audio_anchor: Option<RectF>,
    volume_flyout: Option<VolumeFlyoutWindow>,
    nextup_flyout: Option<NextUpFlyoutWindow>,
    lockkeys_flyout: Option<LockKeysFlyoutWindow>,
    countdown_done_at: Option<Instant>,
    launcher: Option<LauncherWindow>,
    tray_popup: Option<TrayPopupWindow>,
    stack_popup: Option<crate::ui::stack_popup::StackPopup>,
    settings_win: Option<SettingsWindow>,

    smtc: SmtcManager,
    audio: AudioEngine,
    visualizer: AudioVisualizer,
    hw_reader: HardwareReader,
    hw_snap: HardwareSnapshot,
    weather: Option<WeatherSnapshot>,
    wireless: Vec<WirelessDeviceBattery>,
    ai_quotas: Vec<crate::hardware::AiQuotaInfo>,
    proc_sampler: ProcessSampler,
    top_procs: TopProcessStats,
    brightness_ctrl: BrightnessController,
    brightness_pct: u32,
    usb_drives: Vec<RemovableDrive>,
    market: MarketSnapshot,
    automations: AutomationEngine,
    screen_time: ScreenTimeTracker,
    todos: TodoStore,
    notes: NotesStore,
    calendar_events: Vec<CalendarEvent>,
    virtual_desktop_index: u32,
    virtual_desktop_count: u32,
    clipboard_preview: String,
    dnd_enabled: bool,
    focus_state: FocusTimerState,
    stopwatch: StopwatchState,
    countdown: CountdownState,
    autohide: AutoHideController,
    last_autohide_hidden: bool,
    autohide_leave_since: Option<Instant>,
    autohide_timer_on: bool,
    top_bar_fs_hover_since: Option<Instant>,
    top_bar_fs_leave_since: Option<Instant>,
    top_bar_fs_revealed: bool,
    last_top_bar_hidden: bool,
    tracked_windows: Vec<TrackedWindow>,
    last_fg_window: Option<TopBarActiveApp>,
    flashing_hwnds: std::collections::HashSet<usize>,
    color_pick_due: Option<Instant>,
    last_wireless_poll: Instant,
    last_ai_poll: Instant,
    ai_poll_in_flight: bool,
    last_ai_updated: Option<String>,
    ai_popover_show_all: bool,
    ai_popover_focused: Option<AiProviderId>,
    last_kbd_target_hwnd: Option<usize>,
    recent_files_cache: Vec<crate::platform::shell::RecentFileEntry>,
    color_history: Vec<(String, u8, u8, u8)>,
    last_proc_poll: Instant,
    last_tray_poll: Instant,
    pinned_tray_items: Vec<TrayAppItem>,
    last_usb_poll: Instant,
    last_clip_poll: Instant,
    /// Recent-files tile refresh (the folder is only read while the widget is shown).
    last_recent_poll: Instant,
    last_market_poll: Instant,
    last_cal_poll: Instant,
    last_volume: f32,
    last_track_title: String,
    heartbeat_tick: u32,

    dock_tx: mpsc::Sender<DockAction>,
    dock_rx: Receiver<DockAction>,
    mf_rx: Receiver<MediaFlyoutAction>,
    tray_rx: Receiver<TrayPopupAction>,
    set_rx: Receiver<SettingsUiAction>,
    hk_tx: mpsc::Sender<HotkeyEvent>,
    hk_rx: Receiver<HotkeyEvent>,
    hotkeys: Option<HotkeyWorker>,
    hc_rx: Receiver<crate::platform::hot_corners::Corner>,
    hot_corners: crate::platform::hot_corners::HotCornerWorker,
    win_rx: Receiver<WindowTrackerEvent>,
    wx_rx: Receiver<Option<WeatherSnapshot>>,
    viz_pending: Arc<std::sync::atomic::AtomicBool>,
    last_viz_has_content: bool,
    /// Weather used to be fetched once at startup and never again; it now refreshes
    /// every 30 minutes and immediately when the configured city changes.
    wx_tx: std::sync::mpsc::Sender<Option<WeatherSnapshot>>,
    last_weather_poll: Instant,
    last_weather_city: String,
    smart_rx: Receiver<SmartCommand>,
    cal_tx: mpsc::Sender<Vec<CalendarEvent>>,
    cal_rx: Receiver<Vec<CalendarEvent>>,
    mkt_tx: mpsc::Sender<MarketSnapshot>,
    mkt_rx: Receiver<MarketSnapshot>,
    ai_tx: mpsc::Sender<Vec<crate::hardware::AiQuotaInfo>>,
    ai_rx: Receiver<Vec<crate::hardware::AiQuotaInfo>>,
    script_tx: mpsc::Sender<crate::widgets::CustomScriptOutput>,
    script_rx: Receiver<crate::widgets::CustomScriptOutput>,
    custom_script_output: crate::widgets::CustomScriptOutput,
    last_script_poll: Instant,
    script_poll_in_flight: bool,
    upd_tx: mpsc::Sender<Result<crate::platform::updater::ReleaseInfo, String>>,
    upd_rx: Receiver<Result<crate::platform::updater::ReleaseInfo, String>>,
    install_upd_tx: mpsc::Sender<Result<std::path::PathBuf, String>>,
    install_upd_rx: Receiver<Result<std::path::PathBuf, String>>,
    pending_release: Option<crate::platform::updater::ReleaseInfo>,
    upd_check_in_flight: bool,
    upd_check_silent: bool,
    custom_widget_outputs: std::collections::HashMap<String, crate::widgets::CustomScriptOutput>,
    last_custom_polls: std::collections::HashMap<String, Instant>,
    stream_mgr: crate::widgets::ScriptStreamManager,
    stream_rx: Receiver<(String, crate::widgets::CustomScriptOutput)>,
    wallpaper_accent: Option<crate::theme::ColorRgba>,
    accent_tx: mpsc::Sender<Option<crate::theme::ColorRgba>>,
    accent_rx: Receiver<Option<crate::theme::ColorRgba>>,
    last_wireless_levels: std::collections::HashMap<String, u8>,
}

impl AppController {
    fn drain_events(&mut self) {
        let mut dirty = false;

        while let Ok(wx) = self.wx_rx.try_recv() {
            let status = match wx.as_ref() {
                Some(w) => format!(
                    "✓ Found {} · {}",
                    w.city,
                    WeatherService::format_temp(w.temp_c, self.settings.weather_unit)
                ),
                None => "✗ Location not found (or no internet). Try another spelling.".to_string(),
            };
            if let Some(ref mut sw) = self.settings_win {
                sw.set_weather_status(&status);
            }
            if wx.is_some() {
                self.weather = wx;
                dirty = true;
            }
        }
        while let Ok(evs) = self.cal_rx.try_recv() {
            self.calendar_events = evs;
            let content = self.popover_content("Calendar");
            if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                if p.open_widget() == Some("Calendar") {
                    p.update(c);
                }
            }
            dirty = true;
        }
        while let Ok(mkt) = self.mkt_rx.try_recv() {
            self.market = mkt;
            let open_mkt = self
                .widget_popover
                .as_ref()
                .and_then(|p| p.open_widget().map(str::to_string))
                .filter(|w| w == "Crypto" || w == "Currency" || w == "GitHubActivity");
            if let Some(wid) = open_mkt {
                let content = self.popover_content(&wid);
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    p.update(c);
                }
            }
            dirty = true;
        }
        while let Ok(quotas) = self.ai_rx.try_recv() {
            self.ai_quotas = quotas;
            self.ai_poll_in_flight = false;
            self.last_ai_updated = Some(chrono::Local::now().format("%H:%M:%S").to_string());
            self.refresh_ai_popover_if_open();
            dirty = true;
        }
        while let Ok(out) = self.script_rx.try_recv() {
            self.custom_script_output = out;
            self.script_poll_in_flight = false;
            let content = self.popover_content("CustomScript");
            if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                if p.open_widget() == Some("CustomScript") {
                    p.update(c);
                }
            }
            dirty = true;
        }
        while let Ok((cid, out)) = self.stream_rx.try_recv() {
            self.custom_widget_outputs.insert(cid, out);
            dirty = true;
        }
        while let Ok(acc) = self.accent_rx.try_recv() {
            self.wallpaper_accent = acc;
            self.tokens =
                ThemeManager::tokens_for_with_accent(&self.settings, self.wallpaper_accent);
            dirty = true;
        }
        while let Ok(res) = self.upd_rx.try_recv() {
            self.upd_check_in_flight = false;
            let silent = self.upd_check_silent;
            self.upd_check_silent = false;
            let current = env!("CARGO_PKG_VERSION");
            let msg = match res {
                Ok(rel) => {
                    let epoch = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    self.settings.last_update_check_epoch = epoch;
                    let _ = SettingsStore::save(&self.settings);

                    if crate::platform::updater::is_newer_version(current, &rel.version) {
                        let ver = rel.version.clone();
                        self.pending_release = Some(rel);
                        for isl in &mut self.islands {
                            isl.show_osd(&format!("Update v{ver} ready"), 1.0);
                        }
                        // Settings offers the one-click update; no browser tab is opened.
                        if let Some(ref mut sw) = self.settings_win {
                            sw.set_update_available(Some(&ver));
                        }
                        Some(String::new())
                    } else {
                        self.pending_release = None;
                        if let Some(ref mut sw) = self.settings_win {
                            sw.set_update_available(None);
                        }
                        (!silent).then(|| format!("You're up to date (v{current})"))
                    }
                }
                Err(e) => (!silent).then(|| format!("Update check failed: {e}")),
            };
            if let (Some(ref msg), Some(ref mut sw)) = (msg, &mut self.settings_win) {
                sw.set_update_status(msg);
            }
        }
        while let Ok(res) = self.install_upd_rx.try_recv() {
            match res {
                Ok(staged) => {
                    let res =
                        std::env::current_exe()
                            .map_err(|e| e.to_string())
                            .and_then(|cur_exe| {
                                crate::platform::updater::ensure_replaceable(&cur_exe)?;
                                crate::platform::updater::spawn_apply_update(&staged, &cur_exe)
                            });
                    match res {
                        Ok(()) => {
                            if let Some(ref mut sw) = self.settings_win {
                                sw.set_update_status("Restarting BBTaskbar…");
                            }
                            // A normal quit: the native taskbar is restored and the watchdog
                            // sees a clean exit; the updater relaunches the new version.
                            unsafe {
                                PostQuitMessage(0);
                            }
                            return;
                        }
                        Err(e) => {
                            if let Some(ref mut sw) = self.settings_win {
                                sw.set_update_status(&format!("Update failed: {e}"));
                            }
                        }
                    }
                }
                Err(e) => {
                    if let Some(ref mut sw) = self.settings_win {
                        sw.set_update_status(&format!("Update failed: {e}"));
                    }
                }
            }
        }
        while let Ok(cmd) = self.smart_rx.try_recv() {
            self.handle_smart_command(cmd);
            dirty = true;
        }

        while let Ok(ev) = self.win_rx.try_recv() {
            match ev {
                WindowTrackerEvent::WindowsChanged | WindowTrackerEvent::ForegroundChanged(_) => {
                    self.tracked_windows = enumerate_taskbar_windows(
                        std::process::id(),
                        self.settings.current_desktop_only,
                    );
                    self.apply_flashing_state();
                    dirty = true;
                }
            }
        }

        while let Ok(act) = self.dock_rx.try_recv() {
            dirty = true;
            match act {
                DockAction::SettingCommand(cmd) => {
                    self.run_setting_command(&cmd);
                    dirty = true;
                }
                DockAction::OpenWidgetPopover { id, anchor } => {
                    // Opening the headphones card (or Quick Settings) re-reads battery
                    // levels and connection state right away instead of waiting for
                    // the next poll.
                    if id == "BluetoothBattery" || id == "QuickSettings" {
                        self.refresh_wireless();
                    } else if id == "UsbEject" {
                        self.usb_drives = list_removable_usb_drives();
                    } else if id == "AiLimits" || id.starts_with("AiUsage") {
                        self.ai_popover_focused = AiProviderId::from_widget_id(&id);
                        if self.ai_quotas.is_empty() && !self.ai_poll_in_flight {
                            self.trigger_ai_quota_poll();
                        }
                    } else if id == "KeyboardLayout" {
                        self.last_kbd_target_hwnd = self
                            .tracked_windows
                            .iter()
                            .find(|w| w.is_foreground)
                            .map(|w| w.hwnd_raw);
                    } else if id == "RecentFiles" {
                        self.recent_files_cache = crate::platform::shell::list_recent_files(8);
                    } else if id == "ClipboardQuick" {
                        self.clipboard_preview = read_clipboard_preview(320);
                    } else if (id == "Crypto" && self.market.crypto.is_empty())
                        || (id == "Currency" && self.market.currency_rate.is_none())
                        || (id == "GitHubActivity"
                            && self.market.github_summary.is_empty()
                            && !self.settings.github_username.trim().is_empty())
                    {
                        self.trigger_market_poll();
                    }
                    let content = self.popover_content(&id);
                    if let (Some(ref mut pop), Some(content)) = (&mut self.widget_popover, content)
                    {
                        if let Some(ref mut sp) = self.stack_popup {
                            sp.hide();
                        }
                        if let Some(ref mut tp) = self.tray_popup {
                            tp.hide();
                        }
                        if let Some(ref mut mf) = self.media_flyout {
                            mf.hide();
                        }
                        if let Some(ref mut vf) = self.volume_flyout {
                            vf.hide();
                        }
                        if pop.is_shown_for(&id) && (pop.current_anchor().y - anchor.y).abs() < 60.0
                        {
                            pop.hide();
                        } else {
                            pop.open(
                                &id,
                                content,
                                anchor,
                                &self.monitors,
                                &self.settings,
                                &self.tokens,
                            );
                        }
                    }
                }
                DockAction::ActivateMediaApp => {
                    if !self.activate_media_app() {
                        if let Some(ref mut mf) = self.media_flyout {
                            // No player window: toggle the media flyout instead.
                            if mf.current_rect().is_some() {
                                mf.hide();
                            } else {
                                mf.show(&self.monitors, self.media_anchor);
                            }
                        }
                    }
                }
                DockAction::OpenSettings => {
                    let mon_opt = self
                        .monitors
                        .iter()
                        .find(|m| m.is_primary)
                        .or_else(|| self.monitors.first());
                    if let (Some(ref mut sw), Some(mon)) = (&mut self.settings_win, mon_opt) {
                        sw.open(mon, &self.settings, &self.tokens);
                    }
                }
                DockAction::ToggleLauncher => {
                    if let (Some(ref mut l), Some(mon)) =
                        (&mut self.launcher, self.monitors.first())
                    {
                        l.toggle(mon, &self.settings, &self.tokens);
                    }
                }
                DockAction::ToggleTrayPopup(anchor) => {
                    if let Some(ref mut sp) = self.stack_popup {
                        sp.hide();
                    }
                    if let Some(ref mut pop) = self.widget_popover {
                        pop.hide();
                    }
                    if let Some(ref mut mf) = self.media_flyout {
                        mf.hide();
                    }
                    if let Some(ref mut vf) = self.volume_flyout {
                        vf.hide();
                    }
                    if let Some(ref mut tp) = self.tray_popup {
                        tp.toggle(anchor, &self.monitors, &self.settings, &self.tokens);
                    }
                }
                DockAction::ToggleStackPopup {
                    folder,
                    anchor,
                    edge,
                } => {
                    if let Some(ref mut pop) = self.widget_popover {
                        pop.hide();
                    }
                    if let Some(ref mut tp) = self.tray_popup {
                        tp.hide();
                    }
                    if let Some(ref mut mf) = self.media_flyout {
                        mf.hide();
                    }
                    if let Some(ref mut vf) = self.volume_flyout {
                        vf.hide();
                    }
                    match self.stack_popup {
                        Some(ref mut p) if p.is_open_for(&folder) || p.just_closed_for(&folder) => {
                            p.hide();
                        }
                        Some(ref mut p) => {
                            p.open(&folder, anchor, edge, &self.monitors, &self.tokens);
                        }
                        None => {
                            if folder == crate::ui::stack_popup::RECYCLE_KEY {
                                open_recycle_bin();
                            } else {
                                open_folder(&folder);
                            }
                        }
                    }
                }
                DockAction::OpenMediaFlyout(opt_anchor) => {
                    // Clicking one dock widget dismisses other open popups/flyouts so
                    // two never overlap.
                    if let Some(ref mut sp) = self.stack_popup {
                        sp.hide();
                    }
                    if let Some(ref mut pop) = self.widget_popover {
                        pop.hide();
                    }
                    if let Some(ref mut tp) = self.tray_popup {
                        tp.hide();
                    }
                    if let Some(ref mut vf) = self.volume_flyout {
                        vf.hide();
                    }
                    let anchor = opt_anchor.or(self.media_anchor);
                    if let Some(ref mut mf) = self.media_flyout {
                        let same_bar = mf
                            .current_anchor()
                            .zip(anchor)
                            .is_none_or(|(a, b)| (a.y - b.y).abs() < 60.0);
                        if mf.current_rect().is_some() && same_bar {
                            mf.hide();
                        } else {
                            mf.show(&self.monitors, anchor);
                        }
                    }
                }
                DockAction::OpenVolumeFlyout(opt_anchor) => {
                    let anchor = opt_anchor.or(self.audio_anchor);
                    if let Some(ref mut sp) = self.stack_popup {
                        sp.hide();
                    }
                    if let Some(ref mut pop) = self.widget_popover {
                        pop.hide();
                    }
                    if let Some(ref mut tp) = self.tray_popup {
                        tp.hide();
                    }
                    // Second click on the Audio widget closes the mixer.
                    if let Some(ref mut vf) = self.volume_flyout {
                        let same_bar = vf
                            .current_anchor()
                            .zip(anchor)
                            .is_none_or(|(a, b)| (a.y - b.y).abs() < 60.0);
                        if vf.is_visible() && same_bar {
                            vf.hide();
                            continue;
                        }
                    }
                    self.audio.send(AudioCommand::Refresh);
                    self.refresh_wireless();
                    if !self.settings.volume_control_above_media_flyout {
                        if let Some(ref mut mf) = self.media_flyout {
                            mf.hide();
                        }
                    }
                    let mf_rc = self.media_flyout.as_ref().and_then(|m| m.current_rect());
                    if let Some(ref mut vf) = self.volume_flyout {
                        vf.refresh_bluetooth(&self.wireless);
                        vf.show(true, &self.monitors, mf_rc, anchor);
                    }
                }
                DockAction::Media(cmd) => self.smtc.send(cmd),
                DockAction::AdjustMasterVolume(notches) => {
                    // Wheel detents -> perceptual (dB) steps.
                    self.audio.send(AudioCommand::NudgeMasterVolume(notches));
                    let vol = self.audio.snapshot().master_volume;
                    for isl in &mut self.islands {
                        isl.show_osd(&format!("Volume {:.0}%", (vol * 100.0).round()), vol);
                    }
                }
                DockAction::AdjustBrightness(delta) => {
                    self.brightness_pct = self.brightness_ctrl.adjust(delta);
                    for isl in &mut self.islands {
                        isl.show_osd(
                            &format!("Brightness {}%", self.brightness_pct),
                            self.brightness_pct as f32 / 100.0,
                        );
                    }
                }
                DockAction::ToggleWidgetInteraction(wid) => match wid.as_str() {
                    "Focus" => self.focus_state.toggle(),
                    "Stopwatch" => self.stopwatch.toggle(),
                    "Countdown" => self.countdown.toggle(),
                    "QuickSettings" => QuickSettingsService::trigger(QuickSettingsAction::Networks),
                    "NightLight" => {
                        crate::hardware::quick_settings::toggle_night_light_or_open_settings();
                        let on = crate::hardware::quick_settings::is_night_light_enabled();
                        for isl in &mut self.islands {
                            isl.show_osd(
                                if on {
                                    "Night Light On"
                                } else {
                                    "Night Light Off"
                                },
                                if on { 1.0 } else { 0.0 },
                            );
                        }
                        dirty = true;
                    }
                    "SystemStats" | "TopCpu" | "TopRam" => open_task_manager(),
                    "Clock" => {
                        self.settings.clock_show_seconds = !self.settings.clock_show_seconds;
                        let _ = SettingsStore::save(&self.settings);
                    }
                    "Microphone" => {
                        let will_mute = !self.audio.snapshot().mic_muted;
                        self.audio.send(AudioCommand::ToggleMicMute);
                        for isl in &mut self.islands {
                            isl.show_osd(
                                if will_mute {
                                    "Microphone Muted"
                                } else {
                                    "Microphone On"
                                },
                                if will_mute { 0.0 } else { 1.0 },
                            );
                        }
                    }
                    "Brightness" => {
                        let next = match self.brightness_pct {
                            0..=35 => 50,
                            36..=65 => 75,
                            66..=90 => 100,
                            _ => 25,
                        };
                        self.brightness_pct = self.brightness_ctrl.set(next);
                    }
                    "Todos" => {
                        let idx = monitor_with_cursor(&self.monitors);
                        if let (Some(ref mut l), Some(mon)) =
                            (&mut self.launcher, self.monitors.get(idx))
                        {
                            l.open_with_query(mon, &self.settings, &self.tokens, "todo ");
                        }
                    }
                    "Notes" => {
                        let idx = monitor_with_cursor(&self.monitors);
                        if let (Some(ref mut l), Some(mon)) =
                            (&mut self.launcher, self.monitors.get(idx))
                        {
                            l.open_with_query(mon, &self.settings, &self.tokens, "note ");
                        }
                    }
                    "UsbEject" => {
                        if let Some(d) = self.usb_drives.first() {
                            let _ = eject_usb_drive(d.letter);
                            self.usb_drives = list_removable_usb_drives();
                        }
                    }
                    "OnScreenKeyboard" => toggle_on_screen_keyboard(),
                    "Notifications" => open_notifications_center(),
                    "DoNotDisturb" => {
                        self.dnd_enabled = !self.dnd_enabled;
                        self.settings.focus_mode_enabled = self.dnd_enabled;
                        let _ = SettingsStore::save(&self.settings);
                        for isl in &mut self.islands {
                            isl.show_osd(
                                if self.dnd_enabled {
                                    "Do Not Disturb On"
                                } else {
                                    "Do Not Disturb Off"
                                },
                                if self.dnd_enabled { 1.0 } else { 0.0 },
                            );
                        }
                    }
                    "RecentFiles" => open_recent_files_folder(),
                    "ClipboardQuick" => open_clipboard_history(),
                    "VirtualDesktops" => {
                        switch_virtual_desktop(true);
                        let cnt = self.virtual_desktop_count.max(1);
                        self.virtual_desktop_index = (self.virtual_desktop_index % cnt) + 1;
                    }
                    "ActiveWindow" => {
                        if let Some(fg) = self.tracked_windows.iter().find(|w| w.is_foreground) {
                            toggle_maximize_window(fg.hwnd_raw);
                        }
                    }
                    "Screenshot" => open_snipping_tool(),
                    "ColorPicker" => {
                        if crate::platform::powertoys::is_powertoys_installed() {
                            crate::platform::powertoys::trigger_color_picker();
                        } else {
                            self.color_pick_due = Some(Instant::now() + Duration::from_secs(2));
                            for isl in &mut self.islands {
                                isl.show_osd("Pick color (2s)...", 1.0);
                            }
                            if let Some(ref mut lk) = self.lockkeys_flyout {
                                lk.show_notice(
                                    &self.monitors,
                                    "Point cursor to sample color (2s)...",
                                );
                            }
                        }
                    }
                    _ => {}
                },
                DockAction::PinApp(path) => {
                    if !self
                        .settings
                        .pin_order
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(&path))
                    {
                        self.settings.pin_order.push(path);
                        let _ = SettingsStore::save(&self.settings);
                    }
                }
                DockAction::UnpinApp(path) => {
                    self.settings
                        .pin_order
                        .retain(|p| !p.eq_ignore_ascii_case(&path));
                    let _ = SettingsStore::save(&self.settings);
                }
                DockAction::AddStackFolder(folder) => {
                    let mut list = self.settings.stack_folders.clone().unwrap_or_default();
                    if !list.iter().any(|f| f.eq_ignore_ascii_case(&folder)) {
                        list.push(folder);
                        self.settings.stack_folders = Some(list);
                        let _ = SettingsStore::save(&self.settings);
                    }
                }
                DockAction::RemoveStackFolder(folder) => {
                    if let Some(ref mut list) = self.settings.stack_folders {
                        list.retain(|f| !f.eq_ignore_ascii_case(&folder));
                        let _ = SettingsStore::save(&self.settings);
                    }
                }
                DockAction::ImportWindowsPins => {
                    for p in import_windows_taskbar_pins() {
                        if !self
                            .settings
                            .pin_order
                            .iter()
                            .any(|x| x.eq_ignore_ascii_case(&p))
                        {
                            self.settings.pin_order.push(p);
                        }
                    }
                    let _ = SettingsStore::save(&self.settings);
                }
                DockAction::SetDockWidthPixels(w) => {
                    self.settings.dock_width_mode = crate::config::DockWidthMode::Pixels;
                    self.settings.dock_width_pixels = w;
                    self.settings.validate();
                    let _ = SettingsStore::save(&self.settings);
                }
                DockAction::HoverApp {
                    windows,
                    anchor_rect,
                    monitor_index,
                    icon_size,
                } => {
                    if let (Some(ref mut pv), Some(mon)) =
                        (&mut self.preview, self.monitors.get(monitor_index))
                    {
                        pv.show_for_windows(&windows, anchor_rect, mon, icon_size);
                    }
                }
                DockAction::ClearHoverApp => {
                    // The preview closes itself ~250ms after the cursor leaves both
                    // the app icon and the preview (Windows behaviour), so the user can
                    // still cross the gap from the icon up to the thumbnails.
                }
                DockAction::DismissPreview => {
                    if let Some(ref mut pv) = self.preview {
                        pv.hide();
                    }
                }
                DockAction::EmptySpaceDoubleClick => match self.settings.empty_space_double_click {
                    EmptySpaceDoubleClickAction::Off => {}
                    EmptySpaceDoubleClickAction::ShowDesktop => toggle_show_desktop(),
                    EmptySpaceDoubleClickAction::LockPc => lock_workstation(),
                    EmptySpaceDoubleClickAction::Sleep => sleep_workstation(),
                    EmptySpaceDoubleClickAction::ToggleLauncher => {
                        let idx = monitor_with_cursor(&self.monitors);
                        if let (Some(ref mut l), Some(mon)) =
                            (&mut self.launcher, self.monitors.get(idx))
                        {
                            l.toggle(mon, &self.settings, &self.tokens);
                        }
                    }
                },
                DockAction::SetPinOrder(order) => {
                    // Pins not shown in this dock keep their place at the end.
                    let mut merged: Vec<String> = order
                        .iter()
                        .filter(|o| {
                            self.settings
                                .pin_order
                                .iter()
                                .any(|p| p.eq_ignore_ascii_case(o))
                        })
                        .cloned()
                        .collect();
                    for p in &self.settings.pin_order {
                        if !merged.iter().any(|m| m.eq_ignore_ascii_case(p)) {
                            merged.push(p.clone());
                        }
                    }
                    self.settings.pin_order = merged;
                    let _ = SettingsStore::save(&self.settings);
                    dirty = true;
                }
                DockAction::SetAppOrder(order) => {
                    // Full app order (pinned + running), deduplicated by exe path, then
                    // anything remembered from earlier sessions that is not on screen.
                    let mut merged: Vec<String> = Vec::new();
                    for o in order.iter() {
                        if !merged.iter().any(|m| m.eq_ignore_ascii_case(o)) {
                            merged.push(o.clone());
                        }
                    }
                    if let Some(ref old) = self.settings.dock_item_order {
                        for o in old {
                            if !merged.iter().any(|m| m.eq_ignore_ascii_case(o)) {
                                merged.push(o.clone());
                            }
                        }
                    }
                    merged.truncate(200);
                    // Keep pin_order consistent with the new visual order.
                    let rank = |p: &String| {
                        merged
                            .iter()
                            .position(|m| m.eq_ignore_ascii_case(p))
                            .unwrap_or(usize::MAX)
                    };
                    self.settings.pin_order.sort_by_key(|p| rank(p));
                    self.settings.dock_item_order = Some(merged);
                    let _ = SettingsStore::save(&self.settings);
                    dirty = true;
                }
                DockAction::SetWidgetOrder(order) => {
                    // Reorder only the widgets this dock shows; widgets living elsewhere
                    // (e.g. the Dynamic Island) keep their slots in the list.
                    let mut queue = order.iter().filter(|w| self.settings.widgets.contains(w));
                    let new_list: Vec<String> = self
                        .settings
                        .widgets
                        .iter()
                        .map(|w| {
                            if order.contains(w) {
                                queue.next().cloned().unwrap_or_else(|| w.clone())
                            } else {
                                w.clone()
                            }
                        })
                        .collect();
                    self.settings.widgets = new_list;
                    let _ = SettingsStore::save(&self.settings);
                    dirty = true;
                }
                DockAction::SetTopBarWidgetOrder(order) => {
                    let list = &mut self.settings.top_bar.widgets;
                    let mut queue = order.iter().filter(|w| list.contains(w)).cloned();
                    let new_list: Vec<String> = list
                        .iter()
                        .map(|w| {
                            if order.contains(w) {
                                queue.next().unwrap_or_else(|| w.clone())
                            } else {
                                w.clone()
                            }
                        })
                        .collect();
                    *list = new_list;
                    let _ = SettingsStore::save(&self.settings);
                    dirty = true;
                }
                DockAction::SetDockScale { scale, commit } => {
                    self.settings.dock_scale = scale;
                    self.settings.validate();
                    if commit {
                        let _ = SettingsStore::save(&self.settings);
                    }
                    dirty = true;
                }
                DockAction::ReorderPinnedApp { from_exe, to_exe } => {
                    let from_pos = self
                        .settings
                        .pin_order
                        .iter()
                        .position(|p| p.eq_ignore_ascii_case(&from_exe));
                    let to_pos = self
                        .settings
                        .pin_order
                        .iter()
                        .position(|p| p.eq_ignore_ascii_case(&to_exe));
                    if let (Some(fp), Some(tp)) = (from_pos, to_pos) {
                        let item = self.settings.pin_order.remove(fp);
                        let insert_at = tp.min(self.settings.pin_order.len());
                        self.settings.pin_order.insert(insert_at, item);
                        let _ = SettingsStore::save(&self.settings);
                    }
                }
                DockAction::CycleVirtualDesktop(next) => {
                    switch_virtual_desktop(next);
                    let cnt = self.virtual_desktop_count.max(1);
                    if next {
                        self.virtual_desktop_index = (self.virtual_desktop_index % cnt) + 1;
                    } else {
                        self.virtual_desktop_index = if self.virtual_desktop_index <= 1 {
                            cnt
                        } else {
                            self.virtual_desktop_index - 1
                        };
                    }
                }
                DockAction::ToggleTrayPin(id) => {
                    if let Some(pos) = self
                        .settings
                        .pinned_tray_icons
                        .iter()
                        .position(|x| x == &id)
                    {
                        self.settings.pinned_tray_icons.remove(pos);
                    } else {
                        self.settings.pinned_tray_icons.push(id);
                    }
                    let _ = SettingsStore::save(&self.settings);
                    self.sync_pinned_tray_items();
                }
                DockAction::ToggleWindowTopmost(hwnd_raw) => {
                    let on = toggle_window_always_on_top(hwnd_raw);
                    self.tracked_windows = enumerate_taskbar_windows(
                        std::process::id(),
                        self.settings.current_desktop_only,
                    );
                    self.apply_flashing_state();
                    let label = if on {
                        self.loc.get_or("AlwaysOnTop", "Always on Top")
                    } else {
                        "Unpinned from Top"
                    };
                    for isl in &mut self.islands {
                        isl.show_osd(label, if on { 1.0 } else { 0.0 });
                    }
                }
                DockAction::SnapWindowHalf { hwnd_raw, left } => {
                    let idx = monitor_with_cursor(&self.monitors);
                    if let Some(mon) = self.monitors.get(idx) {
                        snap_window_half(hwnd_raw, mon.work_area, left);
                    }
                }
                DockAction::MoveWindowNextMonitor(hwnd_raw) => {
                    if self.monitors.len() > 1 {
                        let cur_idx = monitor_with_cursor(&self.monitors);
                        let next_idx = (cur_idx + 1) % self.monitors.len();
                        if let Some(mon) = self.monitors.get(next_idx) {
                            move_window_to_rect(hwnd_raw, mon.work_area);
                        }
                    }
                }
                DockAction::AdjustAppVolume { pid, delta } => {
                    self.audio.send(AudioCommand::NudgeSessionVolume {
                        pid,
                        notches: delta,
                    });
                }
                DockAction::ToggleAppMute(pid) => {
                    self.audio.send(AudioCommand::ToggleSessionMute { pid });
                }
                DockAction::RestoreAndQuit => unsafe {
                    PostQuitMessage(0);
                },
            }
        }

        while let Ok(mf_act) = self.mf_rx.try_recv() {
            match mf_act {
                MediaFlyoutAction::Media(cmd) => {
                    if let MediaCommand::SelectSession(ref id) = cmd {
                        if self.settings.pause_other_sessions_enabled {
                            self.smtc.send(MediaCommand::PauseOthers(id.clone()));
                        }
                    }
                    self.smtc.send(cmd);
                }
                MediaFlyoutAction::OpenApp => {
                    if self.activate_media_app() {
                        if let Some(ref mut mf) = self.media_flyout {
                            mf.hide();
                        }
                    }
                }
                MediaFlyoutAction::PinSession(id) => {
                    if id.is_empty() || self.settings.pinned_session_id == id {
                        self.settings.pinned_session_id.clear();
                        self.smtc.send(MediaCommand::ClearPinnedSession);
                    } else {
                        self.settings.pinned_session_id = id;
                    }
                    let _ = SettingsStore::save(&self.settings);
                }
            }
        }

        while let Ok(tr_act) = self.tray_rx.try_recv() {
            match tr_act {
                TrayPopupAction::TogglePin(id) => {
                    if let Some(pos) = self
                        .settings
                        .pinned_tray_icons
                        .iter()
                        .position(|x| x == &id)
                    {
                        self.settings.pinned_tray_icons.remove(pos);
                    } else {
                        self.settings.pinned_tray_icons.push(id);
                    }
                    let _ = SettingsStore::save(&self.settings);
                    self.sync_pinned_tray_items();
                    dirty = true;
                }
            }
        }

        while let Ok(s_act) = self.set_rx.try_recv() {
            dirty = true;
            match s_act {
                SettingsUiAction::SettingsUpdated(new_s) => {
                    self.apply_updated_settings(*new_s);
                }
                SettingsUiAction::TestMediaFlyout => {
                    if let Some(ref mut mf) = self.media_flyout {
                        mf.show(&self.monitors, self.media_anchor);
                    }
                }
                SettingsUiAction::TestVolumeFlyout => {
                    self.audio.send(AudioCommand::Refresh);
                    let mf_rc = self.media_flyout.as_ref().and_then(|m| m.current_rect());
                    if let Some(ref mut vf) = self.volume_flyout {
                        vf.show(true, &self.monitors, mf_rc, self.audio_anchor);
                    }
                }
                SettingsUiAction::RepairNativeTaskbar => {
                    restore_native_taskbars();
                    self.monitors = enumerate_monitors();
                    if self.settings.replace_native_taskbar && !self.docks.is_empty() {
                        TaskbarReplacementSession::begin(self.settings.self_healing_auto_restart);
                        TaskbarReplacementSession::enforce_hidden();
                    }
                }
                SettingsUiAction::RestoreAndQuit => unsafe {
                    PostQuitMessage(0);
                },
                SettingsUiAction::CheckForUpdates => {
                    if !self.upd_check_in_flight {
                        self.upd_check_in_flight = true;
                        self.upd_check_silent = false;
                        let tx = self.upd_tx.clone();
                        let wake = Arc::clone(&self.wake_cb);
                        std::thread::Builder::new()
                            .name("bt-update-check".into())
                            .spawn(move || {
                                let res = crate::platform::updater::check_latest_release();
                                let _ = tx.send(res);
                                wake();
                            })
                            .ok();
                    }
                }
                SettingsUiAction::InstallUpdate => {
                    let cached = self.pending_release.clone();
                    let tx = self.install_upd_tx.clone();
                    let wake = Arc::clone(&self.wake_cb);
                    std::thread::Builder::new()
                        .name("bt-update-install".into())
                        .spawn(move || {
                            let res = match cached {
                                Some(r) => crate::platform::updater::download_and_stage_update(&r),
                                None => {
                                    crate::platform::updater::check_latest_release().and_then(|r| {
                                        crate::platform::updater::download_and_stage_update(&r)
                                    })
                                }
                            };
                            let _ = tx.send(res);
                            wake();
                        })
                        .ok();
                }
            }
        }

        while let Ok(corner) = self.hc_rx.try_recv() {
            self.run_hot_corner(corner);
        }

        while let Ok(hk) = self.hk_rx.try_recv() {
            match hk {
                HotkeyEvent::ToggleLauncher => {
                    if self.settings.launcher_hotkey != crate::config::HotkeyChoice::Disabled {
                        let idx = monitor_with_cursor(&self.monitors);
                        if let (Some(ref mut l), Some(mon)) =
                            (&mut self.launcher, self.monitors.get(idx))
                        {
                            l.toggle(mon, &self.settings, &self.tokens);
                        }
                    }
                }
                HotkeyEvent::ToggleDock => {
                    self.autohide.win_key_revealed = !self.autohide.win_key_revealed;
                    dirty = true;
                }
                HotkeyEvent::ToggleVolumeFlyout => {
                    self.audio.send(AudioCommand::Refresh);
                    self.refresh_wireless();
                    let mf_rc = self.media_flyout.as_ref().and_then(|m| m.current_rect());
                    if let Some(ref mut vf) = self.volume_flyout {
                        vf.refresh_bluetooth(&self.wireless);
                        vf.show(true, &self.monitors, mf_rc, self.audio_anchor);
                    }
                }
                HotkeyEvent::LockKeyChanged { vk, is_on } => {
                    if !self.settings.disable_if_fullscreen
                        || !is_fullscreen_app_running(std::process::id())
                    {
                        let key_name = match vk {
                            x if x == VK_CAPITAL.0 => self.loc.get("CapsLock"),
                            x if x == VK_NUMLOCK.0 => self.loc.get("NumLock"),
                            x if x == VK_SCROLL.0 => self.loc.get("ScrollLock"),
                            x if x == VK_INSERT.0 => self.loc.get("InsertKey"),
                            _ => "Lock",
                        };
                        let state_str = if is_on {
                            self.loc.get("StateOn")
                        } else {
                            self.loc.get("StateOff")
                        };
                        let label = format!("{key_name}: {state_str}");
                        if let Some(ref mut lk) = self.lockkeys_flyout {
                            lk.show_key(vk, is_on, &self.monitors, &label);
                        }
                    }
                }
                HotkeyEvent::VolumeKey { vk } => {
                    use windows::Win32::UI::Input::KeyboardAndMouse::{
                        VK_VOLUME_DOWN, VK_VOLUME_UP,
                    };
                    let cmd = if vk == VK_VOLUME_UP.0 {
                        AudioCommand::NudgeMasterVolume(1.0)
                    } else if vk == VK_VOLUME_DOWN.0 {
                        AudioCommand::NudgeMasterVolume(-1.0)
                    } else {
                        AudioCommand::ToggleMasterMute
                    };
                    self.audio.send(cmd);
                    let fs = self.settings.disable_if_fullscreen
                        && is_fullscreen_app_running(std::process::id());
                    if !fs {
                        // Only our volume OSD (stacked over the media flyout if it is
                        // already open) — no media flyout, no Windows OSD.
                        let mf_rc = self.media_flyout.as_ref().and_then(|m| m.current_rect());
                        if let Some(ref mut vf) = self.volume_flyout {
                            if vf.is_visible() {
                                vf.bump();
                            } else {
                                vf.show(false, &self.monitors, mf_rc, self.audio_anchor);
                            }
                        }
                    }
                }
                HotkeyEvent::VolumeKeyPressed => {
                    self.audio.send(AudioCommand::Refresh);
                    let fs = self.settings.disable_if_fullscreen
                        && is_fullscreen_app_running(std::process::id());
                    if !fs {
                        let mf_rc = if self.settings.media_flyout_enabled
                            && !self.settings.media_flyout_volume_keys_excluded
                        {
                            self.media_flyout
                                .as_mut()
                                .map(|mf| mf.show(&self.monitors, self.media_anchor))
                        } else {
                            self.media_flyout.as_ref().and_then(|m| m.current_rect())
                        };
                        if let Some(ref mut vf) = self.volume_flyout {
                            vf.show(false, &self.monitors, mf_rc, self.audio_anchor);
                        }
                    }
                }
                HotkeyEvent::WinKeyTapped => {
                    if self.settings.reveal_dock_on_win_key {
                        self.autohide.win_key_revealed = !self.autohide.win_key_revealed;
                        dirty = true;
                    }
                }
                HotkeyEvent::QuickTodoShortcut => {
                    let idx = monitor_with_cursor(&self.monitors);
                    if let (Some(ref mut l), Some(mon)) =
                        (&mut self.launcher, self.monitors.get(idx))
                    {
                        l.open_with_query(mon, &self.settings, &self.tokens, "todo ");
                    }
                }
                HotkeyEvent::LaunchDockSlot(slot_idx) => {
                    self.activate_dock_slot(slot_idx);
                    dirty = true;
                }
            }
        }

        if dirty {
            self.refresh_all(false);
        }
    }

    fn sync_pinned_tray_items(&mut self) {
        if self.settings.pinned_tray_icons.is_empty() {
            self.pinned_tray_items.clear();
            return;
        }
        let all = discover_tray_apps(std::process::id());
        let mut pinned = Vec::new();
        for id in &self.settings.pinned_tray_icons {
            if let Some(found) = all.iter().find(|a| a.id.eq_ignore_ascii_case(id)) {
                pinned.push(found.clone());
            }
        }
        self.pinned_tray_items = pinned;
    }

    /// Re-reads wireless battery levels (and which devices are still connected),
    /// announcing newly connected devices and low batteries in the Dynamic Island.
    fn refresh_wireless(&mut self) {
        self.last_wireless_poll = Instant::now();
        let next_w = WirelessBatteryAggregator::poll(&self.settings);
        for dev in &next_w {
            let prev = self.last_wireless_levels.get(&dev.id).copied();
            let newly_connected = prev.is_none();
            let newly_low = dev.is_low
                && prev.is_some_and(|p| p > self.settings.wireless_battery_low_threshold as u8);
            if newly_connected || newly_low {
                let notice = format!("{} · {}%", dev.name, dev.percent);
                for isl in &mut self.islands {
                    isl.show_osd(&notice, dev.percent as f32 / 100.0);
                }
            }
            self.last_wireless_levels
                .insert(dev.id.clone(), dev.percent);
        }
        // Forget devices that went away, so reconnecting announces them again.
        self.last_wireless_levels
            .retain(|id, _| next_w.iter().any(|d| &d.id == id));
        self.wireless = next_w;
    }

    fn popover_content(&self, id: &str) -> Option<crate::ui::widget_popover::PopoverContent> {
        use crate::ui::widget_popover::PopoverContent;
        Some(match id {
            "Weather" => PopoverContent::Weather {
                snap: self.weather.clone(),
                unit: self.settings.weather_unit,
            },
            "SystemStats" => PopoverContent::System {
                hw: self.hw_snap.clone(),
            },
            "TopCpu" => PopoverContent::TopProcesses {
                mode_cpu: true,
                hw: self.hw_snap.clone(),
                procs: self.top_procs.clone(),
            },
            "TopRam" => PopoverContent::TopProcesses {
                mode_cpu: false,
                hw: self.hw_snap.clone(),
                procs: self.top_procs.clone(),
            },
            "Brightness" => PopoverContent::Brightness {
                percent: self.brightness_pct,
                monitors: self.brightness_ctrl.monitors().to_vec(),
                night_light_on: QuickSettingsService::read_state().night_light_on,
            },
            "NetSpeed" => PopoverContent::NetSpeed {
                hw: self.hw_snap.clone(),
            },
            "Battery" => PopoverContent::Battery {
                hw: self.hw_snap.clone(),
            },
            "UsbEject" => PopoverContent::UsbEject {
                drives: self.usb_drives.clone(),
            },
            "VirtualDesktops" => PopoverContent::VirtualDesktops {
                index: self.virtual_desktop_index,
                count: self.virtual_desktop_count,
            },
            "PowerMenu" => PopoverContent::PowerMenu {
                battery_pct: self.hw_snap.battery_percent,
                charging: self.hw_snap.battery_charging,
            },
            "Clock" => PopoverContent::Clock {
                world: self.settings.world_clock_cities.clone(),
                h24: self.settings.clock_24_hour,
            },
            "SunriseSunset" => PopoverContent::SunriseSunset {
                snap: crate::productivity::sunrise::today_solar_snapshot(
                    self.settings.sunrise_lat,
                    self.settings.sunrise_lon,
                ),
                lat: self.settings.sunrise_lat,
                lon: self.settings.sunrise_lon,
            },
            "DayProgress" => PopoverContent::DayProgress {
                snap: crate::widgets::DayProgressSnapshot::now(),
            },
            "Stopwatch" => PopoverContent::Stopwatch {
                running: self.stopwatch.running,
                elapsed_sec: self.stopwatch.elapsed_sec,
                laps: self.stopwatch.laps.clone(),
            },
            "Countdown" => PopoverContent::Countdown {
                running: self.countdown.running,
                total_sec: self.countdown.total_sec,
                remaining_sec: self.countdown.remaining_sec,
            },
            "Storage" => PopoverContent::Storage {
                drives: crate::hardware::stats::sample_drives_detailed(),
            },
            "Todos" => PopoverContent::Todos {
                items: self.todos.items().to_vec(),
            },
            "QuickSettings" => {
                let qs = QuickSettingsService::read_state();
                let audio = self.audio.snapshot();
                PopoverContent::QuickSettings {
                    night_light_on: qs.night_light_on,
                    dnd_on: self.dnd_enabled,
                    wifi_on: qs.wifi_on,
                    bt_on: qs.bluetooth_on,
                    brightness_pct: self.brightness_pct,
                    master_volume: audio.master_volume,
                    master_muted: audio.master_muted,
                    mic_muted: audio.mic_muted,
                    battery_pct: self.hw_snap.battery_percent,
                    battery_charging: self.hw_snap.battery_charging,
                    wireless: self.wireless.clone(),
                }
            }
            "KeyboardLayout" => PopoverContent::KeyboardLayout {
                layouts: crate::hardware::stats::list_keyboard_layouts(),
                active_code: self.hw_snap.keyboard_layout.clone(),
            },
            "Notes" => PopoverContent::Notes {
                items: self.notes.notes().to_vec(),
            },
            "ScreenTime" => PopoverContent::ScreenTime {
                total_formatted: self.screen_time.formatted_total(),
                total_secs: self.screen_time.today_total_secs(),
                hourly_secs: *self.screen_time.hourly_secs(),
                top_apps: self.screen_time.top_apps(6),
            },
            "Calendar" => PopoverContent::Calendar {
                events: self.calendar_events.clone(),
            },
            "Focus" => PopoverContent::Focus {
                running: self.focus_state.running,
                is_break: matches!(
                    self.focus_state.phase,
                    crate::widgets::focus::FocusPhase::Break
                ),
                remaining_sec: self.focus_state.remaining_sec,
                total_sec: self.focus_state.total_sec,
                session_index: self.focus_state.session_index,
                total_sessions: self.focus_state.total_sessions,
                work_minutes: self.focus_state.work_minutes,
                break_minutes: self.focus_state.break_minutes,
            },
            "RecentFiles" => PopoverContent::RecentFiles {
                files: if self.recent_files_cache.is_empty() {
                    crate::platform::shell::list_recent_files(8)
                } else {
                    self.recent_files_cache.clone()
                },
            },
            "ClipboardQuick" => PopoverContent::Clipboard {
                char_count: self.clipboard_preview.chars().count(),
                preview: self.clipboard_preview.clone(),
            },
            "BluetoothBattery" => PopoverContent::BluetoothBattery {
                devices: self.wireless.clone(),
            },
            "AiLimits" => self.build_ai_popover_content(None),
            w if w.starts_with("AiUsage") => {
                self.build_ai_popover_content(AiProviderId::from_widget_id(w))
            }
            "PowerToys" => PopoverContent::PowerToys {
                installed: crate::platform::powertoys::is_powertoys_installed(),
                awake_on: crate::platform::powertoys::is_always_awake_enabled(),
            },
            "Crypto" => PopoverContent::Crypto {
                tickers: self.market.crypto.clone(),
                last_updated: self.market.last_updated.clone(),
            },
            "Currency" => PopoverContent::Currency {
                from: self.settings.currency_from.clone(),
                to: self.settings.currency_to.clone(),
                amount: self.settings.currency_amount,
                rate: self.market.currency_rate,
                date: self.market.currency_date.clone(),
            },
            "GitHubActivity" => PopoverContent::GitHubActivity {
                username: self.settings.github_username.clone(),
                summary: self.market.github_summary.clone(),
                push_count: self.market.github_push_count,
                events: self.market.github_events.clone(),
            },
            "ColorPicker" => PopoverContent::ColorPicker {
                history: self.color_history.clone(),
            },
            "CustomScript" => PopoverContent::CustomScript {
                label: self.settings.custom_script_label.clone(),
                command: self.settings.custom_script_command.clone(),
                interval_secs: self.settings.custom_script_interval_secs.max(5) as u64,
                output: self.custom_script_output.clone(),
            },
            id if id.starts_with("custom:") => {
                let cfg = self.settings.custom_widgets.iter().find(|c| c.id == id)?;
                let output = self
                    .custom_widget_outputs
                    .get(id)
                    .cloned()
                    .unwrap_or_default();
                PopoverContent::CustomScript {
                    label: cfg.title.clone(),
                    command: cfg.command.clone(),
                    interval_secs: cfg.interval_secs.max(1) as u64,
                    output,
                }
            }
            _ => return None,
        })
    }

    /// Finds the window of the app behind the active media session (Spotify, a browser,
    /// a video player...) and brings it to the front. Returns false when none is found.
    fn activate_media_app(&mut self) -> bool {
        let snap = self.smtc.snapshot();
        let Some(active) = snap.active() else {
            return false;
        };
        // Media sessions identify their app in many ways: an AUMID ("Spotify.exe",
        // "SpotifyAB.SpotifyMusic_…!Spotify"), or a reverse-DNS id ("com.limusic.desktop")
        // that shares only a word with the exe ("limusic-app.exe"). Try, in order: exact
        // AUMID, a shared meaningful word, then a window whose title shows the song.
        const GENERIC: &[&str] = &[
            "com",
            "net",
            "org",
            "app",
            "apps",
            "desktop",
            "exe",
            "windows",
            "microsoft",
            "player",
            "media",
            "music",
            "client",
            "launcher",
            "setup",
            "x64",
            "win",
        ];
        let words = |s: &str| -> Vec<String> {
            s.to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| w.len() >= 3 && !GENERIC.contains(w))
                .map(|w| w.to_string())
                .collect()
        };
        let id_words = words(&format!("{} {}", active.id, active.player_name));
        let title = active.title.trim().to_lowercase();
        let windows = &self.tracked_windows;
        let target = windows
            .iter()
            .find(|w| {
                w.aumid
                    .as_deref()
                    .is_some_and(|a| a.eq_ignore_ascii_case(&active.id))
            })
            .or_else(|| {
                windows.iter().find(|w| {
                    let exe = w.exe_name.to_lowercase();
                    exe == active.id.to_lowercase()
                        || words(exe.trim_end_matches(".exe"))
                            .iter()
                            .any(|ew| id_words.contains(ew))
                })
            })
            .or_else(|| {
                (title.chars().count() >= 3)
                    .then(|| {
                        windows
                            .iter()
                            .find(|w| w.title.to_lowercase().contains(&title))
                    })
                    .flatten()
            });
        match target {
            Some(w) => {
                // Like a taskbar button: a click on an already-focused player minimises it.
                crate::platform::windows::activate_or_toggle_window(w.hwnd_raw, true);
                true
            }
            None => false,
        }
    }

    /// Applies a context-menu command such as `edge:Top`, `toggle:magnification` or
    /// `widget_toggle:Weather`.
    fn run_setting_command(&mut self, cmd: &str) {
        fn parse<T: serde::de::DeserializeOwned>(v: &str) -> Option<T> {
            serde_json::from_value(serde_json::Value::String(v.to_string())).ok()
        }
        let (key, val) = cmd.split_once(':').unwrap_or((cmd, ""));
        let mut s = self.settings.clone();
        match key {
            "edge" => {
                if let Some(v) = parse(val) {
                    s.edge = v;
                }
            }
            "layout" => {
                if let Some(v) = parse(val) {
                    s.layout = v;
                }
            }
            "size" => {
                if let Some(v) = parse(val) {
                    s.size = v;
                }
            }
            "width" => {
                if let Some(v) = parse(val) {
                    s.dock_width_mode = v;
                }
            }
            "autohide" => {
                if let Some(v) = parse(val) {
                    s.auto_hide = v;
                }
            }
            "theme" => {
                if let Some(v) = parse(val) {
                    s.theme = v;
                }
            }
            "dock_bg" => {
                if let Some(v) = parse(val) {
                    s.dock_surface.background = v;
                }
            }
            "toggle" => match val {
                "magnification" => s.magnification_enabled = !s.magnification_enabled,
                "icon_highlight" => s.icon_highlight = !s.icon_highlight,
                "recycle_bin" => s.show_recycle_bin = !s.show_recycle_bin,
                "search_button" => s.show_search_button = !s.show_search_button,
                "task_view_button" => s.show_task_view_button = !s.show_task_view_button,
                "quick_settings_button" => {
                    s.show_quick_settings_button = !s.show_quick_settings_button
                }
                _ => return,
            },
            "widget_size" => {
                if let Some((id, size)) = val.rsplit_once(':') {
                    if size == "medium" {
                        s.widget_sizes.remove(id);
                    } else {
                        s.widget_sizes.insert(id.to_string(), size.to_string());
                    }
                }
            }
            "tb_widget_toggle" => {
                if s.top_bar.widgets.iter().any(|w| w == val) {
                    s.top_bar.widgets.retain(|w| w != val);
                    s.top_bar.widget_zones.remove(val);
                } else if !val.is_empty() {
                    s.top_bar.widgets.push(val.to_string());
                }
            }
            "widget_toggle" => {
                if let Some(pos) = s.widgets.iter().position(|w| w == val) {
                    s.widgets.remove(pos);
                } else if !val.is_empty() {
                    s.widgets.push(val.to_string());
                }
            }
            "settings" => {
                if let (Some(ref mut sw), Some(mon)) =
                    (&mut self.settings_win, self.monitors.first())
                {
                    sw.open_section(mon, &self.settings, &self.tokens, val);
                }
                return;
            }
            "media" => {
                match val {
                    "activate" if self.activate_media_app() => return,
                    "next_session" => {
                        self.smtc.send(MediaCommand::CycleSession(true));
                        return;
                    }
                    "unpin_session" => {
                        self.settings.pinned_session_id.clear();
                        let _ = SettingsStore::save(&self.settings);
                        self.smtc.send(MediaCommand::ClearPinnedSession);
                        return;
                    }
                    "toggle_prefer_playing" => {
                        let next = !self.settings.prefer_playing_media_session;
                        self.settings.prefer_playing_media_session = next;
                        let _ = SettingsStore::save(&self.settings);
                        self.smtc.send(MediaCommand::SetPreferPlaying(next));
                        return;
                    }
                    _ => {}
                }
                if let Some(ref mut mf) = self.media_flyout {
                    if mf.current_rect().is_some() {
                        mf.hide();
                    } else {
                        mf.show(&self.monitors, self.media_anchor);
                    }
                }
                return;
            }
            "audio" => {
                if val == "toggle_mute" {
                    self.audio.send(AudioCommand::ToggleMasterMute);
                    self.refresh_all(false);
                    return;
                }
                self.audio.send(AudioCommand::Refresh);
                let mf_rc = self.media_flyout.as_ref().and_then(|m| m.current_rect());
                if let Some(ref mut vf) = self.volume_flyout {
                    vf.show(true, &self.monitors, mf_rc, self.audio_anchor);
                }
                return;
            }
            "mic" => {
                if val == "toggle" {
                    self.audio.send(AudioCommand::ToggleMicMute);
                    self.refresh_all(false);
                }
                return;
            }
            "qs_mic" => {
                self.audio.send(AudioCommand::ToggleMicMute);
                let qs_content = self.popover_content("QuickSettings");
                if let (
                    Some(ref mut p),
                    Some(PopoverContent::QuickSettings {
                        night_light_on,
                        dnd_on,
                        wifi_on,
                        bt_on,
                        brightness_pct,
                        master_volume,
                        master_muted,
                        mic_muted,
                        battery_pct,
                        battery_charging,
                        wireless,
                    }),
                ) = (&mut self.widget_popover, qs_content)
                {
                    if p.open_widget() == Some("QuickSettings") {
                        p.update(PopoverContent::QuickSettings {
                            night_light_on,
                            dnd_on,
                            wifi_on,
                            bt_on,
                            brightness_pct,
                            master_volume,
                            master_muted,
                            mic_muted: !mic_muted,
                            battery_pct,
                            battery_charging,
                            wireless,
                        });
                    }
                }
                self.refresh_all(false);
                return;
            }
            "kbd" => {
                let target = self.last_kbd_target_hwnd;
                if val == "next" {
                    crate::hardware::stats::switch_keyboard_layout(target, None, true);
                } else if val == "prev" {
                    crate::hardware::stats::switch_keyboard_layout(target, None, false);
                } else if let Some(hkl_s) = val.strip_prefix("set:") {
                    if let Ok(hkl) = hkl_s.parse::<isize>() {
                        crate::hardware::stats::switch_keyboard_layout(target, Some(hkl), true);
                    }
                }
                self.hw_snap.keyboard_layout = crate::hardware::stats::sample_keyboard_layout();
                let content = self.popover_content("KeyboardLayout");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("KeyboardLayout") {
                        p.update(c);
                    }
                }
                self.refresh_all(false);
                return;
            }
            "open" | "run" => {
                crate::platform::shell::open_url(val);
                return;
            }
            "todo_toggle" | "todo_remove" | "todo_add" | "todo_clear_done" => {
                match key {
                    "todo_toggle" => {
                        if let Ok(id) = val.parse::<u64>() {
                            self.todos.toggle(id);
                        }
                    }
                    "todo_remove" => {
                        if let Ok(id) = val.parse::<u64>() {
                            self.todos.remove(id);
                        }
                    }
                    "todo_add" => {
                        let _ = self.todos.add(val);
                    }
                    _ => {
                        let ids: Vec<u64> = self
                            .todos
                            .items()
                            .iter()
                            .filter(|i| i.done)
                            .map(|i| i.id)
                            .collect();
                        for id in ids {
                            self.todos.remove(id);
                        }
                    }
                }
                let content = self.popover_content("Todos");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("Todos") {
                        p.update(c);
                    }
                }
                return;
            }
            "night_light" | "qs_nightlight" => {
                crate::hardware::quick_settings::toggle_night_light_or_open_settings();
                for target_id in ["QuickSettings", "Brightness"] {
                    let content = self.popover_content(target_id);
                    if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                        if p.open_widget() == Some(target_id) {
                            p.update(c);
                        }
                    }
                }
                self.refresh_all(false);
                return;
            }
            "qs_dnd" => {
                self.dnd_enabled = !self.dnd_enabled;
                self.settings.focus_mode_enabled = self.dnd_enabled;
                let _ = SettingsStore::save(&self.settings);
                let content = self.popover_content("QuickSettings");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("QuickSettings") {
                        p.update(c);
                    }
                }
                self.refresh_all(false);
                return;
            }
            "note_add" | "note_remove" => {
                match key {
                    "note_add" => {
                        let _ = self.notes.add_or_update(None, val);
                    }
                    _ => {
                        if let Ok(id) = val.parse::<u64>() {
                            self.notes.remove(id);
                        }
                    }
                }
                let content = self.popover_content("Notes");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("Notes") {
                        p.update(c);
                    }
                }
                return;
            }
            "brightness_set" => {
                if let Ok(pct) = val.parse::<i32>() {
                    self.brightness_pct = self.brightness_ctrl.set(pct.clamp(5, 100) as u32);
                    for isl in &mut self.islands {
                        isl.show_osd(
                            &format!("Brightness {}%", self.brightness_pct),
                            self.brightness_pct as f32 / 100.0,
                        );
                    }
                    for target_id in ["QuickSettings", "Brightness"] {
                        let content = self.popover_content(target_id);
                        if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                            if p.open_widget() == Some(target_id) {
                                p.update(c);
                            }
                        }
                    }
                    self.refresh_all(false);
                }
                return;
            }
            "brightness_mon" => {
                if let Some((mon_id, pct_s)) = val.rsplit_once(':') {
                    if let Ok(pct) = pct_s.parse::<u32>() {
                        self.brightness_pct = self.brightness_ctrl.set_monitor(mon_id, pct);
                        let content = self.popover_content("Brightness");
                        if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                            if p.open_widget() == Some("Brightness") {
                                p.update(c);
                            }
                        }
                        self.refresh_all(false);
                    }
                }
                return;
            }
            "volume_set" => {
                if let Ok(pct) = val.parse::<f32>() {
                    let frac = (pct / 100.0).clamp(0.0, 1.0);
                    self.audio.send(AudioCommand::SetMasterVolume(frac));
                    for isl in &mut self.islands {
                        isl.show_osd(&format!("Volume {:.0}%", pct.clamp(0.0, 100.0)), frac);
                    }
                }
                return;
            }
            "volume_mute" => {
                self.audio.send(AudioCommand::ToggleMasterMute);
                return;
            }
            "pt" => {
                match val {
                    "fancyzones" => crate::platform::powertoys::trigger_fancy_zones_editor(),
                    "colorpicker" => crate::platform::powertoys::trigger_color_picker(),
                    "ocr" => crate::platform::powertoys::trigger_text_extractor(),
                    "ruler" => crate::platform::powertoys::trigger_screen_ruler(),
                    "alwaysontop" => crate::platform::powertoys::trigger_always_on_top_shortcut(),
                    "awake" => {
                        let on = crate::platform::powertoys::toggle_always_awake();
                        s.powertoys_always_awake = on;
                        s.validate();
                        let _ = SettingsStore::save(&s);
                        self.settings.powertoys_always_awake = on;
                        for isl in &mut self.islands {
                            isl.show_osd(
                                if on {
                                    "Always Awake On"
                                } else {
                                    "Always Awake Off"
                                },
                                if on { 1.0 } else { 0.0 },
                            );
                        }
                        let content = self.popover_content("PowerToys");
                        if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                            if p.open_widget() == Some("PowerToys") {
                                p.update(c);
                            }
                        }
                    }
                    "workspaces" => crate::platform::powertoys::trigger_workspaces(),
                    "settings" => {
                        crate::platform::powertoys::open_powertoys_settings();
                    }
                    _ => {}
                }
                return;
            }
            "mkt" => {
                if val == "refresh" {
                    self.trigger_market_poll();
                }
                return;
            }
            "fx" => {
                if val == "swap" {
                    std::mem::swap(&mut s.currency_from, &mut s.currency_to);
                    s.validate();
                    let _ = SettingsStore::save(&s);
                    self.apply_updated_settings(s);
                    self.trigger_market_poll();
                } else if let Some(amt_s) = val.strip_prefix("amount:") {
                    if let Ok(amt) = amt_s.parse::<f64>() {
                        s.currency_amount = amt;
                        s.validate();
                        let _ = SettingsStore::save(&s);
                        self.apply_updated_settings(s);
                    }
                }
                let content = self.popover_content("Currency");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("Currency") {
                        p.update(c);
                    }
                }
                self.refresh_all(false);
                return;
            }
            "gh" => {
                if val == "profile" {
                    let u = self.settings.github_username.trim();
                    if !u.is_empty() {
                        open_url(&format!("https://github.com/{u}"));
                    }
                }
                return;
            }
            "cp" => {
                if val == "sample_2s" {
                    self.color_pick_due = Some(Instant::now() + Duration::from_secs(2));
                    for isl in &mut self.islands {
                        isl.show_osd("Pick color (2s)...", 1.0);
                    }
                } else if let Some(hex) = val.strip_prefix("copy:") {
                    let _ = crate::platform::shell::write_clipboard_text(hex);
                    self.clipboard_preview = hex.to_string();
                    for isl in &mut self.islands {
                        isl.show_osd(&format!("Copied {hex}"), 1.0);
                    }
                } else if val == "open_popover" {
                    let content = self.popover_content("ColorPicker");
                    let anchor = self
                        .osd_center_anchor()
                        .unwrap_or(RectF::new(100.0, 100.0, 40.0, 40.0));
                    if let (Some(ref mut pop), Some(c)) = (&mut self.widget_popover, content) {
                        pop.open(
                            "ColorPicker",
                            c,
                            anchor,
                            &self.monitors,
                            &self.settings,
                            &self.tokens,
                        );
                    }
                }
                return;
            }
            "focus" => {
                if val == "toggle" {
                    self.focus_state.toggle();
                } else if val == "skip" {
                    self.focus_state.skip_phase();
                } else if val == "reset" {
                    self.focus_state.reset();
                } else if let Some(rest) = val.strip_prefix("preset:") {
                    if let Some((wm_s, bm_s)) = rest.split_once(':') {
                        if let (Ok(wm), Ok(bm)) = (wm_s.parse::<i32>(), bm_s.parse::<i32>()) {
                            self.focus_state.set_work_minutes(wm, bm);
                        }
                    }
                }
                let content = self.popover_content("Focus");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("Focus") {
                        p.update(c);
                    }
                }
                self.refresh_all(false);
                return;
            }
            "st" => {
                if val == "reset" {
                    self.screen_time.reset_today();
                    let content = self.popover_content("ScreenTime");
                    if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                        if p.open_widget() == Some("ScreenTime") {
                            p.update(c);
                        }
                    }
                    self.refresh_all(false);
                }
                return;
            }
            "note_copy" => {
                if let Ok(id) = val.parse::<u64>() {
                    if let Some(note) = self.notes.notes().iter().find(|n| n.id == id) {
                        let _ = crate::platform::shell::write_clipboard_text(&note.text);
                        for isl in &mut self.islands {
                            isl.show_osd("Note copied", 1.0);
                        }
                    }
                }
                return;
            }
            "note_copy_latest" => {
                if let Some(note) = self.notes.notes().first() {
                    let _ = crate::platform::shell::write_clipboard_text(&note.text);
                    for isl in &mut self.islands {
                        isl.show_osd("Note copied", 1.0);
                    }
                }
                return;
            }
            "cal" => {
                if val == "refresh" && !self.settings.ical_urls.is_empty() {
                    self.last_cal_poll = Instant::now();
                    let urls = self.settings.ical_urls.clone();
                    let tx = self.cal_tx.clone();
                    let wake = Arc::clone(&self.wake_cb);
                    let now_epoch = Utc::now().timestamp();
                    std::thread::Builder::new()
                        .name("bt-ical".into())
                        .spawn(move || {
                            let evs = sync_ical_feeds(&urls, now_epoch);
                            let _ = tx.send(evs);
                            wake();
                        })
                        .ok();
                }
                return;
            }
            "rf" => {
                if val == "refresh" {
                    self.recent_files_cache = crate::platform::shell::list_recent_files(8);
                    let content = self.popover_content("RecentFiles");
                    if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                        if p.open_widget() == Some("RecentFiles") {
                            p.update(c);
                        }
                    }
                } else if val == "folder" {
                    open_recent_files_folder();
                } else if let Some(idx_s) = val.strip_prefix("open:") {
                    if let Ok(idx) = idx_s.parse::<usize>() {
                        if let Some(entry) = self.recent_files_cache.get(idx) {
                            launch_app(&entry.path);
                        }
                    }
                }
                return;
            }
            "aw" => {
                let target = self
                    .tracked_windows
                    .iter()
                    .find(|w| w.is_foreground && w.pid != std::process::id())
                    .map(|w| TopBarActiveApp {
                        hwnd_raw: w.hwnd_raw,
                        pid: w.pid,
                        exe_path: w.exe_path.clone(),
                        app_name: w.exe_name.clone(),
                        title: w.title.clone(),
                    })
                    .or_else(|| self.last_fg_window.clone());
                if let Some(fg) = target {
                    match val {
                        "minimize" => minimize_window(fg.hwnd_raw),
                        "maximize" => toggle_maximize_window(fg.hwnd_raw),
                        "center" => {
                            let idx = monitor_with_cursor(&self.monitors);
                            if let Some(mon) =
                                self.monitors.get(idx).or_else(|| self.monitors.first())
                            {
                                center_window_in_rect(fg.hwnd_raw, mon.work_area);
                            }
                        }
                        "snap_left" => {
                            let idx = monitor_with_cursor(&self.monitors);
                            if let Some(mon) =
                                self.monitors.get(idx).or_else(|| self.monitors.first())
                            {
                                snap_window_half(fg.hwnd_raw, mon.work_area, true);
                            }
                        }
                        "snap_right" => {
                            let idx = monitor_with_cursor(&self.monitors);
                            if let Some(mon) =
                                self.monitors.get(idx).or_else(|| self.monitors.first())
                            {
                                snap_window_half(fg.hwnd_raw, mon.work_area, false);
                            }
                        }
                        "next_mon" => {
                            if self.monitors.len() > 1 {
                                let cur_idx = monitor_with_cursor(&self.monitors);
                                let next_idx = (cur_idx + 1) % self.monitors.len();
                                if let Some(next_mon) = self.monitors.get(next_idx) {
                                    move_window_to_rect(fg.hwnd_raw, next_mon.work_area);
                                }
                            }
                        }
                        "topmost" => {
                            let _ = toggle_window_always_on_top(fg.hwnd_raw);
                        }
                        "new_window" => {
                            if !fg.exe_path.is_empty() {
                                launch_app(&fg.exe_path);
                            }
                        }
                        "open_location" => {
                            if !fg.exe_path.is_empty() {
                                open_file_location(&fg.exe_path);
                            }
                        }
                        "close" => close_window(fg.hwnd_raw),
                        "force_quit" => {
                            let is_shell = fg.app_name.eq_ignore_ascii_case("explorer.exe")
                                || fg.app_name.eq_ignore_ascii_case("explorer");
                            if fg.pid != 0 && fg.pid != std::process::id() && !is_shell {
                                let _ = terminate_process_by_pid(fg.pid);
                            }
                        }
                        _ => {}
                    }
                }
                return;
            }
            "sys" => {
                match val {
                    "about" => open_ms_settings("ms-settings:about"),
                    "settings" => open_ms_settings("ms-settings:"),
                    "bt_settings" => {
                        let mon_opt = self
                            .monitors
                            .iter()
                            .find(|m| m.is_primary)
                            .or_else(|| self.monitors.first());
                        if let (Some(ref mut sw), Some(mon)) = (&mut self.settings_win, mon_opt) {
                            sw.open(mon, &self.settings, &self.tokens);
                        }
                    }
                    "taskmgr" => open_task_manager(),
                    "force_quit" => {
                        if let Some(fg) = self.last_fg_window.as_ref() {
                            let is_shell = fg.app_name.eq_ignore_ascii_case("explorer.exe")
                                || fg.app_name.eq_ignore_ascii_case("explorer");
                            if fg.pid != 0 && fg.pid != std::process::id() && !is_shell {
                                let _ = terminate_process_by_pid(fg.pid);
                            }
                        }
                    }
                    "lock" => lock_workstation(),
                    "sleep" => sleep_workstation(),
                    "restart" => restart_workstation(),
                    "shutdown" => shutdown_workstation(),
                    _ => {}
                }
                return;
            }
            "view" => {
                match val {
                    "task_view" => open_task_view(),
                    "show_desktop" => toggle_show_desktop(),
                    "vd_prev" | "vd_next" => {
                        let next = val == "vd_next";
                        switch_virtual_desktop(next);
                        let cnt = self.virtual_desktop_count.max(1);
                        self.virtual_desktop_index = if next {
                            (self.virtual_desktop_index % cnt) + 1
                        } else if self.virtual_desktop_index <= 1 {
                            cnt
                        } else {
                            self.virtual_desktop_index - 1
                        };
                    }
                    "vd_new" => new_virtual_desktop(),
                    "dnd" => {
                        self.dnd_enabled = !self.dnd_enabled;
                        self.settings.focus_mode_enabled = self.dnd_enabled;
                        let _ = SettingsStore::save(&self.settings);
                        self.refresh_all(false);
                    }
                    "night_light" => {
                        crate::hardware::quick_settings::toggle_night_light_or_open_settings();
                        self.refresh_all(false);
                    }
                    "always_awake" => {
                        let on = crate::platform::powertoys::toggle_always_awake();
                        self.settings.powertoys_always_awake = on;
                        self.settings.validate();
                        let _ = SettingsStore::save(&self.settings);
                        for isl in &mut self.islands {
                            isl.show_osd(
                                if on {
                                    "Always Awake On"
                                } else {
                                    "Always Awake Off"
                                },
                                if on { 1.0 } else { 0.0 },
                            );
                        }
                        self.refresh_all(false);
                    }
                    _ => {}
                }
                return;
            }
            "clip" => {
                match val {
                    "history" => open_clipboard_history(),
                    "clear" => {
                        let _ = crate::platform::shell::clear_clipboard();
                        self.clipboard_preview.clear();
                    }
                    "refresh" => {
                        self.clipboard_preview = read_clipboard_preview(320);
                    }
                    _ => {}
                }
                let content = self.popover_content("ClipboardQuick");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("ClipboardQuick") {
                        p.update(c);
                    }
                }
                self.refresh_all(false);
                return;
            }
            "snip" => {
                match val {
                    "region" => open_snipping_tool(),
                    "app" => crate::platform::shell::open_snipping_tool_app(),
                    "folder" => crate::platform::shell::open_screenshots_folder(),
                    _ => {}
                }
                return;
            }
            "cs" => {
                match val {
                    "run" => {
                        self.last_script_poll = Instant::now() - Duration::from_secs(3600);
                        self.trigger_custom_script_poll();
                    }
                    "copy_prompt" => {
                        let tr = self.loc.active_code().starts_with("tr");
                        let prompt = crate::widgets::ai_widget_prompt(tr);
                        let _ = crate::platform::shell::write_clipboard_text(prompt);
                    }
                    "copy_output" => {
                        let txt = if self.custom_script_output.secondary.is_empty() {
                            self.custom_script_output.primary.clone()
                        } else {
                            format!(
                                "{} — {}",
                                self.custom_script_output.primary,
                                self.custom_script_output.secondary
                            )
                        };
                        if !txt.trim().is_empty() {
                            let _ = crate::platform::shell::write_clipboard_text(txt.trim());
                            for isl in &mut self.islands {
                                isl.show_osd("Output copied", 1.0);
                            }
                        }
                    }
                    _ => {}
                }
                return;
            }
            "sw" => {
                match val {
                    "toggle" => self.stopwatch.toggle(),
                    "lap" => self.stopwatch.lap(),
                    "reset" => self.stopwatch.reset(),
                    _ => {}
                }
                let content = self.popover_content("Stopwatch");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("Stopwatch") {
                        p.update(c);
                    }
                }
                self.refresh_all(false);
                return;
            }
            "cd" => {
                if val == "toggle" {
                    self.countdown.toggle();
                    if self.countdown.running {
                        self.countdown_done_at = None;
                    }
                } else if val == "reset" {
                    self.countdown.reset();
                    self.countdown_done_at = None;
                } else if let Some(secs_str) = val.strip_prefix("set:") {
                    if let Ok(secs) = secs_str.parse::<u32>() {
                        self.countdown.set_seconds(secs);
                        self.countdown_done_at = None;
                    }
                } else if let Some(delta_str) = val.strip_prefix("add:") {
                    if let Ok(delta) = delta_str.parse::<i32>() {
                        self.countdown.adjust_seconds(delta);
                        self.countdown_done_at = None;
                    }
                }
                let content = self.popover_content("Countdown");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("Countdown") {
                        p.update(c);
                    }
                }
                self.refresh_all(false);
                return;
            }
            "usb" => {
                if let Some(letter_s) = val.strip_prefix("eject:") {
                    if let Some(ch) = letter_s.chars().next() {
                        let _ = eject_usb_drive(ch);
                    }
                    self.usb_drives = list_removable_usb_drives();
                } else if let Some(letter_s) = val.strip_prefix("open:") {
                    if let Some(ch) = letter_s.chars().next() {
                        open_folder(&format!("{ch}:\\"));
                    }
                } else if val == "refresh" {
                    self.usb_drives = list_removable_usb_drives();
                }
                let content = self.popover_content("UsbEject");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("UsbEject") {
                        p.update(c);
                    }
                }
                self.refresh_all(false);
                return;
            }
            "vd" => {
                match val {
                    "prev" => {
                        switch_virtual_desktop(false);
                        let cnt = self.virtual_desktop_count.max(1);
                        self.virtual_desktop_index = if self.virtual_desktop_index <= 1 {
                            cnt
                        } else {
                            self.virtual_desktop_index - 1
                        };
                    }
                    "next" => {
                        switch_virtual_desktop(true);
                        let cnt = self.virtual_desktop_count.max(1);
                        self.virtual_desktop_index = (self.virtual_desktop_index % cnt) + 1;
                    }
                    "new" => {
                        new_virtual_desktop();
                        self.virtual_desktop_count = self.virtual_desktop_count.saturating_add(1);
                        self.virtual_desktop_index = self.virtual_desktop_count;
                    }
                    "close" => {
                        close_virtual_desktop();
                        if self.virtual_desktop_count > 1 {
                            self.virtual_desktop_count -= 1;
                            self.virtual_desktop_index =
                                self.virtual_desktop_index.min(self.virtual_desktop_count);
                        }
                    }
                    "taskview" => open_task_view(),
                    _ => {}
                }
                let content = self.popover_content("VirtualDesktops");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("VirtualDesktops") {
                        p.update(c);
                    }
                }
                self.refresh_all(false);
                return;
            }
            "pwr" => {
                match val {
                    "lock" => lock_workstation(),
                    "sleep" => sleep_workstation(),
                    "restart" => restart_workstation(),
                    "shutdown" => shutdown_workstation(),
                    _ => {}
                }
                return;
            }
            "osk" => {
                match val {
                    "toggle" => toggle_on_screen_keyboard(),
                    "tabtip" => open_touch_keyboard(),
                    _ => {}
                }
                self.refresh_all(false);
                return;
            }
            "notif" => {
                if val == "open" {
                    open_notifications_center();
                }
                return;
            }
            "bt" => {
                if val == "refresh" {
                    self.refresh_wireless();
                    let content = self.popover_content("BluetoothBattery");
                    if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                        if p.open_widget() == Some("BluetoothBattery") {
                            p.update(c);
                        }
                    }
                    self.refresh_all(false);
                }
                return;
            }
            "ai" => {
                if val == "refresh" {
                    self.trigger_ai_quota_poll();
                    self.refresh_ai_popover_if_open();
                    self.refresh_all(false);
                } else if val == "toggle_all" {
                    self.ai_popover_show_all = !self.ai_popover_show_all;
                    self.refresh_ai_popover_if_open();
                } else if let Some(wid) = val.strip_prefix("focus:") {
                    let target = AiProviderId::from_widget_id(wid);
                    if self.ai_popover_focused == target {
                        self.ai_popover_focused = None;
                    } else {
                        self.ai_popover_focused = target;
                    }
                    self.refresh_ai_popover_if_open();
                } else if let Some(mode_str) = val.strip_prefix("ring:") {
                    use crate::config::AiUsageRing;
                    let mode = match mode_str {
                        "Session" => Some(AiUsageRing::Session),
                        "Weekly" => Some(AiUsageRing::Weekly),
                        "Highest" => Some(AiUsageRing::Highest),
                        _ => None,
                    };
                    if let Some(m) = mode {
                        s.ai_usage_ring = m;
                        s.validate();
                        let _ = SettingsStore::save(&s);
                        self.apply_updated_settings(s);
                        self.refresh_ai_popover_if_open();
                    }
                }
                return;
            }
            "tb" => {
                if val == "refresh" {
                    self.refresh_all(false);
                }
                return;
            }
            _ => return,
        }
        s.validate();
        let _ = SettingsStore::save(&s);
        self.apply_updated_settings(s);
    }

    fn apply_updated_settings(&mut self, new_s: AppSettings) {
        crate::platform::hotkeys::SWALLOW_VOLUME_KEYS.store(
            new_s.volume_control_enabled,
            std::sync::atomic::Ordering::Relaxed,
        );
        crate::platform::hotkeys::WIN_NUMBERS.store(
            new_s.win_number_shortcuts || new_s.replace_native_taskbar,
            std::sync::atomic::Ordering::Relaxed,
        );
        let was_replaced = self.settings.replace_native_taskbar;
        let was_sched = self.settings.scheduled_task_autostart;
        let was_all_mon = self.settings.show_on_all_monitors;
        let was_top_bar = self.settings.top_bar.enabled;
        let was_edge = self.settings.edge;
        let was_accent_src = self.settings.accent_source;
        let hotkeys_changed = self.settings.launcher_hotkey != new_s.launcher_hotkey
            || self.settings.dock_hotkey != new_s.dock_hotkey
            || self.settings.volume_flyout_shortcut_enabled != new_s.volume_flyout_shortcut_enabled
            || self.settings.todo_hotkey_enabled != new_s.todo_hotkey_enabled;
        let cmd_changed = self.settings.custom_script_command != new_s.custom_script_command;
        self.settings = new_s;
        if hotkeys_changed {
            // Drop first so UnregisterHotKey completes synchronously before re-registering.
            self.hotkeys = None;
            self.hotkeys = Some(HotkeyWorker::start(
                self.hk_tx.clone(),
                self.settings.launcher_hotkey,
                self.settings.dock_hotkey,
                self.settings.volume_flyout_shortcut_enabled,
                self.settings.todo_hotkey_enabled,
                false,
            ));
        }
        if cmd_changed && !self.settings.custom_script_command.trim().is_empty() {
            self.last_script_poll = Instant::now() - Duration::from_secs(3600);
        }
        self.stream_mgr.sync_configs(&self.settings.custom_widgets);
        self.smtc.send(MediaCommand::SetPreferPlaying(
            self.settings.prefer_playing_media_session,
        ));
        if self.settings.accent_source != was_accent_src
            && self.settings.accent_source == crate::config::AccentColorSource::WallpaperDominant
            && self.wallpaper_accent.is_none()
        {
            let tx = self.accent_tx.clone();
            let wake = Arc::clone(&self.wake_cb);
            std::thread::Builder::new()
                .name("bt-wallpaper-accent".into())
                .spawn(move || {
                    let _ = tx.send(crate::theme::wallpaper::sample_wallpaper_accent());
                    wake();
                })
                .ok();
        }
        self.tokens = ThemeManager::tokens_for_with_accent(&self.settings, self.wallpaper_accent);
        self.loc.set_language(&self.settings.language);
        set_startup_enabled(self.settings.start_with_windows);
        if self.settings.scheduled_task_autostart != was_sched {
            let _ = set_scheduled_task_autostart(self.settings.scheduled_task_autostart);
        }
        self.visualizer.configure(
            self.settings.taskbar_visualizer_enabled,
            self.settings.taskbar_visualizer_bar_count,
            self.settings.taskbar_visualizer_audio_sensitivity,
            self.settings.taskbar_visualizer_audio_peak_level,
            self.settings.taskbar_visualizer_centered_bars,
        );
        if self.settings.replace_native_taskbar && !was_replaced {
            TaskbarReplacementSession::begin(self.settings.self_healing_auto_restart);
        } else if !self.settings.replace_native_taskbar && was_replaced {
            TaskbarReplacementSession::end();
        }
        if self.settings.show_on_all_monitors != was_all_mon
            || self.settings.replace_native_taskbar != was_replaced
            || self.settings.top_bar.enabled != was_top_bar
            || self.settings.edge != was_edge
        {
            self.sync_monitors_and_docks();
        }
        self.configure_hot_corners();
        self.sync_autohide_timer();
        self.refresh_all(false);
    }

    fn trigger_market_poll(&mut self) {
        self.last_market_poll = Instant::now();
        let pairs = self.settings.crypto_pairs.clone();
        let from = self.settings.currency_from.clone();
        let to = self.settings.currency_to.clone();
        let gh = self.settings.github_username.clone();
        let tx = self.mkt_tx.clone();
        let wake = Arc::clone(&self.wake_cb);
        std::thread::Builder::new()
            .name("bt-market".into())
            .spawn(move || {
                let fx = crate::hardware::market::fetch_currency_rate_with_date(&from, &to);
                let (gh_sum, gh_push, gh_events) =
                    crate::hardware::market::fetch_github_activity_detailed(&gh);
                let m = MarketSnapshot {
                    crypto: fetch_crypto_tickers(&pairs),
                    currency_rate: fx.as_ref().map(|(r, _)| *r),
                    currency_date: fx.map(|(_, d)| d).unwrap_or_default(),
                    github_summary: gh_sum,
                    github_push_count: gh_push,
                    github_events: gh_events,
                    last_updated: chrono::Local::now().format("%H:%M:%S").to_string(),
                };
                let _ = tx.send(m);
                wake();
            })
            .ok();
    }

    fn trigger_ai_quota_poll(&mut self) {
        if self.ai_poll_in_flight {
            return;
        }
        self.last_ai_poll = Instant::now();
        self.ai_poll_in_flight = true;
        let ag = self.settings.antigravity_groups;
        let tx = self.ai_tx.clone();
        let wake = Arc::clone(&self.wake_cb);
        std::thread::Builder::new()
            .name("bt-ai-usage".into())
            .spawn(move || {
                let quotas = AiUsageService::query_all(ag);
                let _ = tx.send(quotas);
                wake();
            })
            .ok();
    }

    fn build_ai_popover_content(&self, default_focus: Option<AiProviderId>) -> PopoverContent {
        let quotas = if self.ai_quotas.is_empty() {
            AiProviderId::ALL
                .iter()
                .map(|&provider| crate::hardware::AiQuotaInfo {
                    provider,
                    exact: false,
                    configured: false,
                    session_used_pct: 0.0,
                    weekly_used_pct: 0.0,
                    reset_countdown: "Checking…".into(),
                    detail_lines: vec!["Scanning local usage…".into()],
                })
                .collect()
        } else {
            self.ai_quotas.clone()
        };
        PopoverContent::AiLimits {
            quotas,
            focused: self.ai_popover_focused.or(default_focus),
            ring_mode: self.settings.ai_usage_ring,
            refreshing: self.ai_poll_in_flight,
            last_updated: self
                .last_ai_updated
                .clone()
                .unwrap_or_else(|| "Ready".into()),
            show_all: self.ai_popover_show_all,
        }
    }

    fn refresh_ai_popover_if_open(&mut self) {
        let open_ai = self
            .widget_popover
            .as_ref()
            .and_then(|p| p.open_widget().map(str::to_string))
            .filter(|w| w == "AiLimits" || w.starts_with("AiUsage"));
        if let Some(wid) = open_ai {
            let content = self.popover_content(&wid);
            if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                p.update(c);
            }
        }
    }

    fn trigger_custom_script_poll(&mut self) {
        let cmd = self.settings.custom_script_command.trim().to_string();
        if cmd.is_empty() || self.script_poll_in_flight {
            return;
        }
        self.last_script_poll = Instant::now();
        self.script_poll_in_flight = true;
        let tx = self.script_tx.clone();
        let wake = Arc::clone(&self.wake_cb);
        std::thread::Builder::new()
            .name("bt-custom-script".into())
            .spawn(move || {
                let out = crate::widgets::run_custom_script_command(&cmd);
                let _ = tx.send(out);
                wake();
            })
            .ok();
    }

    fn sync_autohide_timer(&mut self) {
        let needed = self.settings.auto_hide != crate::config::AutoHideMode::Disabled
            || (self.settings.top_bar.enabled && self.settings.top_bar.fullscreen_reveal);
        if needed == self.autohide_timer_on {
            return;
        }
        unsafe {
            if needed {
                let _ = SetTimer(self._ctrl_hwnd, TIMER_AUTOHIDE, 90, None);
            } else {
                let _ = KillTimer(self._ctrl_hwnd, TIMER_AUTOHIDE);
                self.autohide_leave_since = None;
                self.last_autohide_hidden = false;
                self.top_bar_fs_hover_since = None;
                self.top_bar_fs_leave_since = None;
                self.top_bar_fs_revealed = false;
                self.last_top_bar_hidden = false;
            }
        }
        self.autohide_timer_on = needed;
    }

    fn update_top_bar_fullscreen_hidden(&mut self, fs_active: bool) -> bool {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

        if !fs_active || !self.settings.top_bar.enabled {
            self.top_bar_fs_hover_since = None;
            self.top_bar_fs_leave_since = None;
            self.top_bar_fs_revealed = false;
            self.last_top_bar_hidden = false;
            return false;
        }
        if !self.settings.top_bar.fullscreen_reveal {
            self.top_bar_fs_hover_since = None;
            self.top_bar_fs_leave_since = None;
            self.top_bar_fs_revealed = false;
            self.last_top_bar_hidden = true;
            return true;
        }

        let mut pt = POINT::default();
        let has_cursor = unsafe { GetCursorPos(&mut pt) }.is_ok();
        let (px, py) = (pt.x as f32, pt.y as f32);

        let at_top_edge = has_cursor
            && self.monitors.iter().any(|mon| {
                let trig_px = (4.0 * mon.scale_factor()).max(4.0);
                px >= mon.bounds.x
                    && px <= mon.bounds.right()
                    && py >= mon.bounds.y
                    && py <= mon.bounds.y + trig_px
            });

        let popup_open = self
            .widget_popover
            .as_ref()
            .is_some_and(|p| p.open_widget().is_some())
            || self.tray_popup.as_ref().is_some_and(|t| t.is_visible());
        let over_bar = has_cursor
            && self.top_bar_fs_revealed
            && self.top_bars.iter().any(|tb| {
                let b = tb.bar_screen_rect();
                px >= b.x - 4.0 && px <= b.right() + 4.0 && py >= b.y && py <= b.bottom() + 10.0
            });
        let over_bar_or_popup = over_bar || popup_open;

        let dwell_ms = if at_top_edge {
            self.top_bar_fs_hover_since
                .get_or_insert_with(Instant::now)
                .elapsed()
                .as_millis()
        } else {
            self.top_bar_fs_hover_since = None;
            0
        };
        let leave_ms = if self.top_bar_fs_revealed && !at_top_edge && !over_bar_or_popup {
            self.top_bar_fs_leave_since
                .get_or_insert_with(Instant::now)
                .elapsed()
                .as_millis()
        } else {
            self.top_bar_fs_leave_since = None;
            0
        };

        let hidden = crate::ui::dock_window::evaluate_top_bar_fullscreen_hidden(
            fs_active,
            true,
            at_top_edge,
            over_bar_or_popup,
            dwell_ms,
            leave_ms,
            self.top_bar_fs_revealed,
        );
        self.top_bar_fs_revealed = !hidden;
        if hidden {
            self.top_bar_fs_leave_since = None;
        }
        self.last_top_bar_hidden = hidden;
        hidden
    }

    fn update_autohide_inputs(&mut self, fs_active: bool) -> bool {
        use crate::config::AutoHideMode;
        use crate::layout::pointer_hits_trigger_zone;
        use crate::platform::windows::does_any_window_overlap_rect;
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

        self.autohide.fullscreen_active = fs_active;
        if self.settings.auto_hide == AutoHideMode::Disabled && !fs_active {
            self.autohide_leave_since = None;
            let hidden = self.autohide.evaluate(self.settings.auto_hide) == AutoHideState::Hidden;
            self.last_autohide_hidden = hidden;
            return hidden;
        }

        let mut pt = POINT::default();
        let has_cursor = unsafe { GetCursorPos(&mut pt) }.is_ok();
        let (px, py) = (pt.x as f32, pt.y as f32);

        let in_trigger = has_cursor
            && self.docks.iter().enumerate().any(|(i, _)| {
                let Some(mon) = self.monitors.get(i) else {
                    return false;
                };
                let trig_px = (6.0 * mon.scale_factor()).max(6.0);
                pointer_hits_trigger_zone(self.settings.edge, mon.bounds, px, py, trig_px)
            });

        let over_dock = has_cursor
            && !self.last_autohide_hidden
            && self.docks.iter().any(|d| {
                let b = d.bar_screen_rect();
                let pad = 8.0;
                px >= b.x - pad
                    && px <= b.right() + pad
                    && py >= b.y - pad
                    && py <= b.bottom() + pad
            });

        let flyout_open = self
            .widget_popover
            .as_ref()
            .is_some_and(|p| p.open_widget().is_some())
            || self.tray_popup.as_ref().is_some_and(|t| t.is_visible())
            || self.preview.as_ref().is_some_and(|p| p.is_cursor_over());

        let overlaps = self.settings.auto_hide == AutoHideMode::Smart
            && self.docks.iter().any(|d| {
                does_any_window_overlap_rect(
                    &self.tracked_windows,
                    d.bar_screen_rect(),
                    d.monitor_bounds(),
                )
            });

        self.autohide.pointer_in_trigger_zone = in_trigger;
        self.autohide.pointer_over_dock = over_dock;
        self.autohide.flyout_open = flyout_open;
        self.autohide.active_window_overlaps = overlaps;

        let wants_hidden = self.autohide.evaluate(self.settings.auto_hide) == AutoHideState::Hidden;

        // Instant reveal; short 350ms grace delay before hiding so pointer flicks don't flicker.
        let hidden = if !wants_hidden {
            self.autohide_leave_since = None;
            false
        } else if self.last_autohide_hidden || fs_active {
            true
        } else {
            let since = self.autohide_leave_since.get_or_insert_with(Instant::now);
            since.elapsed().as_millis() >= 350
        };
        if !hidden {
            self.autohide.state = AutoHideState::Visible;
        }
        self.last_autohide_hidden = hidden;
        hidden
    }

    /// Without an Audio widget the volume OSD sits where Windows puts its own: centred
    /// on the screen, just off the (horizontal) dock. Returns a thin anchor at that spot.
    fn osd_center_anchor(&self) -> Option<RectF> {
        use crate::config::DockEdge;
        if matches!(self.settings.edge, DockEdge::Left | DockEdge::Right) {
            return None;
        }
        let bar = self.docks.first()?.bar_screen_rect();
        let (bx, by) = (bar.x + bar.width * 0.5, bar.y + bar.height * 0.5);
        let mon = self
            .monitors
            .iter()
            .find(|m| m.bounds.contains(bx, by))
            .or_else(|| self.monitors.first())?;
        let cx = mon.bounds.x + mon.bounds.width * 0.5;
        Some(RectF::new(cx - 1.0, bar.y, 2.0, bar.height))
    }

    /// Arms the screen corners that have an action (see `platform::hot_corners`).
    fn configure_hot_corners(&mut self) {
        use crate::config::{HotCornerAction, HotCornersMode};
        let s = &self.settings;
        let active = match s.hot_corners_mode {
            HotCornersMode::Off => false,
            HotCornersMode::Always => true,
            HotCornersMode::FullTaskbarOnly => s.layout == crate::config::DockLayout::FullWidth,
        };
        let mut mask = 0u8;
        if active {
            for (bit, a) in [
                (1u8, s.hot_corner_top_left),
                (2, s.hot_corner_top_right),
                (4, s.hot_corner_bottom_left),
                (8, s.hot_corner_bottom_right),
            ] {
                if a != HotCornerAction::None {
                    mask |= bit;
                }
            }
        }
        let bounds: Vec<RectF> = self.monitors.iter().map(|m| m.bounds).collect();
        self.hot_corners.configure(&bounds, mask);
    }

    fn run_hot_corner(&mut self, corner: crate::platform::hot_corners::Corner) {
        use crate::config::HotCornerAction;
        use crate::platform::hot_corners::Corner;
        // Never fire over a fullscreen game / video.
        if is_fullscreen_app_running(std::process::id()) {
            return;
        }
        let action = match corner {
            Corner::TopLeft => self.settings.hot_corner_top_left,
            Corner::TopRight => self.settings.hot_corner_top_right,
            Corner::BottomLeft => self.settings.hot_corner_bottom_left,
            Corner::BottomRight => self.settings.hot_corner_bottom_right,
        };
        match action {
            HotCornerAction::None => {}
            HotCornerAction::ShowDesktop => crate::platform::shell::toggle_show_desktop(),
            HotCornerAction::TaskView => crate::platform::shell::open_task_view(),
            HotCornerAction::StartMenu => crate::platform::shell::open_windows_start(),
            HotCornerAction::Notifications => crate::platform::shell::open_notifications_center(),
            HotCornerAction::QuickSettings => crate::platform::shell::open_windows_quick_settings(),
            HotCornerAction::LockPc => crate::platform::shell::lock_workstation(),
            HotCornerAction::Launcher => {
                let idx = monitor_with_cursor(&self.monitors);
                if let (Some(ref mut l), Some(mon)) = (&mut self.launcher, self.monitors.get(idx)) {
                    l.toggle(mon, &self.settings, &self.tokens);
                }
            }
        }
    }

    fn apply_flashing_state(&mut self) {
        for w in &self.tracked_windows {
            if w.is_foreground {
                self.flashing_hwnds.remove(&w.hwnd_raw);
            }
        }
        for w in &mut self.tracked_windows {
            w.is_flashing = self.flashing_hwnds.contains(&w.hwnd_raw);
        }
    }

    fn sync_monitors_and_docks(&mut self) {
        let desired = if self.settings.show_on_all_monitors {
            self.monitors.len()
        } else {
            self.monitors.len().min(1)
        };
        if self.docks.len() > desired {
            self.docks.truncate(desired);
        }
        if self.islands.len() > desired {
            self.islands.truncate(desired);
        }
        for idx in self.docks.len()..desired {
            if let Some(d) = DockWindow::new(
                self.monitors[idx].clone(),
                idx == 0,
                &self.settings,
                &self.tokens,
                self.dock_tx.clone(),
            ) {
                self.docks.push(d);
            }
        }
        for idx in self.islands.len()..desired {
            if let Some(isl) = DynamicIslandWindow::new(
                &self.monitors[idx].device_name,
                &self.settings,
                &self.tokens,
                self.dock_tx.clone(),
            ) {
                self.islands.push(isl);
            }
        }
        let want_top =
            self.settings.top_bar.enabled && self.settings.edge != crate::config::DockEdge::Top;
        let top_desired = if want_top { desired } else { 0 };

        if self.top_bars.len() > top_desired {
            self.top_bars.truncate(top_desired);
        }
        for idx in self.top_bars.len()..top_desired {
            if let Some(tb) = DockWindow::new_with_role(
                self.monitors[idx].clone(),
                idx == 0,
                &self.settings,
                &self.tokens,
                self.dock_tx.clone(),
                BarRole::TopStatusBar,
            ) {
                self.top_bars.push(tb);
            } else {
                log::warn(format!(
                    "Top status bar: window creation failed on monitor {idx}"
                ));
            }
        }
        self._appbars.clear();
        self.top_appbars.clear();
        if self.settings.replace_native_taskbar {
            for d in &self.docks {
                let ab = AppBarRegistration::new(d.hwnd);
                ab.update(
                    self.settings.edge,
                    d.bar_screen_rect(),
                    d.monitor_bounds(),
                    self.settings.auto_hide == crate::config::AutoHideMode::Disabled,
                );
                self._appbars.push(ab);
            }
            for tb in &self.top_bars {
                let ab = AppBarRegistration::new(tb.hwnd);
                ab.update(
                    crate::config::DockEdge::Top,
                    tb.bar_screen_rect(),
                    tb.monitor_bounds(),
                    true,
                );
                self.top_appbars.push(ab);
            }
        }
    }

    fn handle_smart_command(&mut self, cmd: SmartCommand) {
        match cmd {
            SmartCommand::SetVolume(v) => self.audio.send(AudioCommand::SetMasterVolume(v)),
            SmartCommand::ToggleMute => {
                self.audio.send(AudioCommand::ToggleMasterMute);
            }
            SmartCommand::SetBrightness(b) => {
                self.brightness_pct = self.brightness_ctrl.set(b);
            }
            SmartCommand::SetDockEdge(edge) => {
                self.settings.edge = edge;
                let _ = SettingsStore::save(&self.settings);
            }
            SmartCommand::SetDockSize(size) => {
                self.settings.size = size;
                let _ = SettingsStore::save(&self.settings);
            }
            SmartCommand::AdjustDockScale(delta) => {
                self.settings.dock_scale += delta;
                self.settings.validate();
                let _ = SettingsStore::save(&self.settings);
            }
            SmartCommand::SetTheme(theme) => {
                self.settings.theme = theme;
                self.tokens = ThemeManager::tokens_for(&self.settings);
                let _ = SettingsStore::save(&self.settings);
            }
            SmartCommand::StartCountdownMinutes(mins) => {
                self.countdown.set_minutes(mins);
                if !self.countdown.running {
                    self.countdown.toggle();
                }
            }
            SmartCommand::TogglePomodoro => self.focus_state.toggle(),
            SmartCommand::AddTodo(text) => {
                let _ = self.todos.add(&text);
            }
            SmartCommand::AddNote(text) => {
                let _ = self.notes.add_or_update(None, &text);
            }
            SmartCommand::EvaluateMath { .. } => {}
            SmartCommand::OpenSettings => {
                let idx = monitor_with_cursor(&self.monitors);
                if let (Some(ref mut sw), Some(mon)) =
                    (&mut self.settings_win, self.monitors.get(idx))
                {
                    sw.open(mon, &self.settings, &self.tokens);
                }
            }
            SmartCommand::OpenTaskManager => open_task_manager(),
            SmartCommand::LockPc => lock_workstation(),
            SmartCommand::OpenRecycleBin => open_recycle_bin(),
            SmartCommand::OpenOnScreenKeyboard => toggle_on_screen_keyboard(),
            SmartCommand::WebSearch(q) => {
                let encoded = q
                    .replace('%', "%25")
                    .replace(' ', "+")
                    .replace('&', "%26")
                    .replace('?', "%3F");
                open_url(&format!("https://www.google.com/search?q={encoded}"));
            }
            SmartCommand::RunCommand(c) => launch_app(&c),
            SmartCommand::ToggleNightLight => {
                crate::hardware::quick_settings::toggle_night_light_or_open_settings();
            }
            SmartCommand::ToggleAlwaysOnTop => {
                if let Some(fg) = self.tracked_windows.iter().find(|w| w.is_foreground) {
                    let on = toggle_window_always_on_top(fg.hwnd_raw);
                    for isl in &mut self.islands {
                        isl.show_osd(
                            self.loc.get_or("AlwaysOnTop", "Always on Top"),
                            if on { 1.0 } else { 0.0 },
                        );
                    }
                }
            }
            SmartCommand::SnapWindow { left } => {
                if let Some(fg) = self.tracked_windows.iter().find(|w| w.is_foreground) {
                    let idx = monitor_with_cursor(&self.monitors);
                    if let Some(mon) = self.monitors.get(idx) {
                        snap_window_half(fg.hwnd_raw, mon.work_area, left);
                    }
                }
            }
            SmartCommand::TakeScreenshot => open_snipping_tool(),
            SmartCommand::PickScreenColor => {
                if crate::platform::powertoys::is_powertoys_installed() {
                    crate::platform::powertoys::trigger_color_picker();
                } else if let Some((hex, r, g, b)) = sample_cursor_pixel_hex() {
                    let label = format!("Copied {hex} ({r},{g},{b})");
                    for isl in &mut self.islands {
                        isl.show_osd(&label, 1.0);
                    }
                    if let Some(ref mut lk) = self.lockkeys_flyout {
                        lk.show_notice(&self.monitors, &label);
                    }
                }
            }
            SmartCommand::OpenPowerToys => {
                crate::platform::powertoys::open_powertoys_settings();
            }
            SmartCommand::PowerToysFancyZones => {
                crate::platform::powertoys::trigger_fancy_zones_editor();
            }
            SmartCommand::PowerToysTextExtractor => {
                crate::platform::powertoys::trigger_text_extractor();
            }
            SmartCommand::PowerToysScreenRuler => {
                crate::platform::powertoys::trigger_screen_ruler();
            }
        }
    }

    fn activate_dock_slot(&self, slot_idx: usize) {
        let running = project_running_apps(&self.tracked_windows, &self.settings, None);
        // Follow the order the dock shows (it honours drag & drop ordering).
        let order = self
            .docks
            .first()
            .map(|d| d.app_exe_order())
            .unwrap_or_default();
        if !order.is_empty() {
            if let Some(exe) = order.get(slot_idx) {
                let hwnd = running
                    .iter()
                    .find(|r| r.exe_path.eq_ignore_ascii_case(exe))
                    .and_then(|r| r.windows.first().map(|w| w.hwnd_raw));
                match hwnd {
                    Some(h) => activate_or_toggle_window(h, true),
                    None => launch_app(exe),
                }
            }
            return;
        }
        let mut seen = std::collections::HashSet::new();
        let mut targets: Vec<(String, Option<usize>)> = Vec::new();
        for pin in &self.settings.pin_order {
            let low = pin.to_ascii_lowercase();
            seen.insert(low);
            let hwnd = running
                .iter()
                .find(|r| r.exe_path.eq_ignore_ascii_case(pin))
                .and_then(|r| r.windows.first().map(|w| w.hwnd_raw));
            targets.push((pin.clone(), hwnd));
        }
        for r in &running {
            let low = r.exe_path.to_ascii_lowercase();
            if seen.insert(low) {
                targets.push((r.exe_path.clone(), r.windows.first().map(|w| w.hwnd_raw)));
            }
        }
        if let Some((exe, hwnd_opt)) = targets.get(slot_idx) {
            if let Some(hwnd_raw) = hwnd_opt {
                activate_or_toggle_window(*hwnd_raw, true);
            } else {
                launch_app(exe);
            }
        }
    }

    fn has_active_widget<F: Fn(&str) -> bool>(&self, pred: F) -> bool {
        self.settings.widgets.iter().any(|w| pred(w))
            || (self.settings.top_bar.enabled
                && self.settings.top_bar.widgets.iter().any(|w| pred(w)))
    }

    fn refresh_all(&mut self, tick_1hz: bool) {
        let prof = tick_1hz && std::env::var_os("BETTERTASKBAR_FRAME_STATS").is_some();
        let t_start = std::time::Instant::now();
        let fg_app_name = self
            .tracked_windows
            .iter()
            .find(|w| w.is_foreground)
            .map(|w| w.exe_name.trim_end_matches(".exe").to_string())
            .unwrap_or_default();
        let fg_title = self
            .tracked_windows
            .iter()
            .find(|w| w.is_foreground)
            .map(|w| w.title.clone())
            .unwrap_or_default();

        if self.color_pick_due.is_some_and(|t| Instant::now() >= t) {
            self.color_pick_due = None;
            if let Some((hex, r, g, b)) = sample_cursor_pixel_hex() {
                self.clipboard_preview = hex.clone();
                self.color_history.retain(|(h, _, _, _)| h != &hex);
                self.color_history.insert(0, (hex.clone(), r, g, b));
                self.color_history.truncate(6);
                let content = self.popover_content("ColorPicker");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("ColorPicker") {
                        p.update(c);
                    }
                }
                let label = format!("Copied {hex} ({r},{g},{b})");
                for isl in &mut self.islands {
                    isl.show_osd(&label, 1.0);
                }
                if let Some(ref mut lk) = self.lockkeys_flyout {
                    lk.show_notice(&self.monitors, &label);
                }
            }
        }

        if tick_1hz {
            self.heartbeat_tick = self.heartbeat_tick.wrapping_add(1);
            if self.heartbeat_tick % 2 == 1 {
                write_heartbeat();
            }
            if self.settings.replace_native_taskbar {
                TaskbarReplacementSession::enforce_hidden();
            }
            self.focus_state.tick_one_second();
            if self.focus_state.running {
                let f_content = self.popover_content("Focus");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, f_content) {
                    if p.open_widget() == Some("Focus") {
                        p.update(c);
                    }
                }
            }
            self.stopwatch.tick_one_second();
            let cd_was_running = self.countdown.running;
            self.countdown.tick_one_second();
            if cd_was_running && !self.countdown.running && self.countdown.remaining_sec == 0 {
                self.countdown_done_at = Some(Instant::now());
                // Windows' alarm sound (works even with the "No sounds" scheme, unlike
                // MessageBeep); fall back to the beep if the file is missing.
                unsafe {
                    use windows::Win32::Media::Audio::{
                        PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT,
                    };
                    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
                    let wav = HSTRING::from(format!("{root}\\Media\\Alarm01.wav"));
                    let ok = PlaySoundW(
                        &wav,
                        windows::Win32::Foundation::HMODULE::default(),
                        SND_FILENAME | SND_ASYNC | SND_NODEFAULT,
                    )
                    .as_bool();
                    if !ok {
                        let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(
                            windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK,
                        );
                    }
                }
                let label = format!("Timer finished · {} min", self.countdown.total_sec / 60);
                if let Some(ref mut lk) = self.lockkeys_flyout {
                    lk.show_notice(&self.monitors, &label);
                }
            }
            self.screen_time.record_tick(&fg_app_name, 1);

            self.hw_snap = self
                .hw_reader
                .sample(self.has_active_widget(|w| w == "Storage"));

            let mult = AutomationEngine::poll_multiplier(
                &self.settings.automations,
                self.hw_snap.energy_saver_active,
            );

            if self.last_proc_poll.elapsed() >= Duration::from_secs(3 * mult)
                && self.has_active_widget(|w| w == "TopCpu" || w == "TopRam")
            {
                self.last_proc_poll = Instant::now();
                self.top_procs = self.proc_sampler.sample();
            }

            if self.last_usb_poll.elapsed() >= Duration::from_secs(5 * mult)
                && self.has_active_widget(|w| w == "UsbEject")
            {
                self.last_usb_poll = Instant::now();
                self.usb_drives = list_removable_usb_drives();
            }

            if self.last_recent_poll.elapsed() >= Duration::from_secs(30 * mult)
                && self.has_active_widget(|w| w == "RecentFiles")
            {
                self.last_recent_poll = Instant::now();
                self.recent_files_cache = crate::platform::shell::list_recent_files(8);
            }

            if self.last_clip_poll.elapsed() >= Duration::from_secs(2 * mult)
                && self.has_active_widget(|w| w == "ClipboardQuick")
            {
                self.last_clip_poll = Instant::now();
                self.clipboard_preview = read_clipboard_preview(24);
            }

            // While the headphones card or audio flyout is open, follow the device every 5 s.
            let bt_open = self
                .widget_popover
                .as_ref()
                .and_then(|p| p.open_widget())
                .is_some_and(|w| w == "BluetoothBattery");
            let vf_open = self.volume_flyout.as_ref().is_some_and(|v| v.is_visible());
            let wireless_every = if bt_open || vf_open {
                Duration::from_secs(5)
            } else {
                Duration::from_secs(self.settings.wireless_battery_poll_seconds as u64 * mult)
            };
            if self.last_wireless_poll.elapsed() >= wireless_every
                && (self.has_active_widget(|w| {
                    w == "BluetoothBattery" || w == "QuickSettings" || w == "Audio"
                }) || self.settings.show_quick_settings_button
                    || (self.settings.top_bar.enabled && self.settings.top_bar.show_quick_settings)
                    || vf_open)
            {
                self.refresh_wireless();
                if bt_open {
                    let c = self.popover_content("BluetoothBattery");
                    if let (Some(c), Some(p)) = (c, self.widget_popover.as_mut()) {
                        p.update(c);
                    }
                }
                if vf_open {
                    if let Some(ref mut vf) = self.volume_flyout {
                        vf.update_wireless(&self.wireless);
                    }
                }
            }

            // Poll multi-instance ScriptMode::Poll custom widgets according to each widget's interval
            for cw in self.settings.custom_widgets.clone() {
                if cw.mode == crate::config::ScriptMode::Poll
                    && !cw.command.trim().is_empty()
                    && self
                        .settings
                        .widgets
                        .iter()
                        .chain(self.settings.top_bar.widgets.iter())
                        .any(|w| w == &cw.id)
                {
                    let due = self.last_custom_polls.get(&cw.id).is_none_or(|t| {
                        t.elapsed() >= Duration::from_secs(cw.interval_secs.max(2) as u64 * mult)
                    });
                    if due {
                        self.last_custom_polls.insert(cw.id.clone(), Instant::now());
                        let out = crate::widgets::run_custom_widget_command(&cw);
                        self.custom_widget_outputs.insert(cw.id.clone(), out);
                    }
                }
            }

            if self.last_ai_poll.elapsed() >= Duration::from_secs(60 * mult)
                && !self.ai_poll_in_flight
                && self.has_active_widget(|w| w.starts_with("Ai"))
            {
                self.trigger_ai_quota_poll();
            }

            if self.has_active_widget(|w| w == "CustomScript")
                && !self.settings.custom_script_command.trim().is_empty()
                && !self.script_poll_in_flight
                && self.last_script_poll.elapsed()
                    >= Duration::from_secs(
                        self.settings.custom_script_interval_secs.max(5) as u64 * mult,
                    )
            {
                self.trigger_custom_script_poll();
            }

            if self.settings.auto_check_updates && !self.upd_check_in_flight {
                let now_epoch = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                if now_epoch.saturating_sub(self.settings.last_update_check_epoch) >= 86_400 {
                    self.upd_check_in_flight = true;
                    self.upd_check_silent = true;
                    let tx = self.upd_tx.clone();
                    let wake = Arc::clone(&self.wake_cb);
                    std::thread::Builder::new()
                        .name("bt-auto-update-check".into())
                        .spawn(move || {
                            let res = crate::platform::updater::check_latest_release();
                            let _ = tx.send(res);
                            wake();
                        })
                        .ok();
                }
            }

            if self.last_tray_poll.elapsed() >= Duration::from_secs(3 * mult) {
                self.last_tray_poll = Instant::now();
                if self.settings.pinned_tray_icons.is_empty() {
                    self.pinned_tray_items.clear();
                } else {
                    self.sync_pinned_tray_items();
                }
            }

            if self.has_active_widget(|w| w == "VirtualDesktops") {
                let (idx, cnt) = query_virtual_desktop_state();
                self.virtual_desktop_index = idx;
                self.virtual_desktop_count = cnt;
            }

            let city_changed = self.settings.weather_city != self.last_weather_city;
            if (city_changed
                || self.last_weather_poll.elapsed() >= Duration::from_secs(1800 * mult))
                && self.has_active_widget(|w| w == "Weather")
            {
                self.last_weather_poll = Instant::now();
                self.last_weather_city = self.settings.weather_city.clone();
                if city_changed {
                    self.weather = None; // show the placeholder instead of the old city
                }
                let city = self.settings.weather_city.clone();
                let tx = self.wx_tx.clone();
                let wake = Arc::clone(&self.wake_cb);
                std::thread::Builder::new()
                    .name("bt-weather".into())
                    .spawn(move || {
                        let _ = tx.send(WeatherService::fetch_weather(&city));
                        wake();
                    })
                    .ok();
            }

            if self.last_market_poll.elapsed() >= Duration::from_secs(60 * mult)
                && self.has_active_widget(|w| {
                    w == "Crypto" || w == "Currency" || w == "GitHubActivity"
                })
            {
                self.trigger_market_poll();
            }

            if self.last_cal_poll.elapsed() >= Duration::from_secs(300 * mult)
                && !self.settings.ical_urls.is_empty()
                && self.has_active_widget(|w| w == "Calendar")
            {
                self.last_cal_poll = Instant::now();
                let urls = self.settings.ical_urls.clone();
                let tx = self.cal_tx.clone();
                let wake = Arc::clone(&self.wake_cb);
                let now_epoch = Utc::now().timestamp();
                std::thread::Builder::new()
                    .name("bt-ical".into())
                    .spawn(move || {
                        let evs = sync_ical_feeds(&urls, now_epoch);
                        let _ = tx.send(evs);
                        wake();
                    })
                    .ok();
            }

            let now_epoch = Utc::now().timestamp();
            let next_ev = next_upcoming_event(&self.calendar_events, now_epoch).cloned();
            let triggers = self.automations.evaluate(
                &self.settings.automations,
                self.settings.focus_mode_enabled,
                self.focus_state.running,
                self.focus_state.phase,
                next_ev.as_ref(),
                now_epoch,
            );
            for trig in triggers {
                match trig {
                    AutomationTrigger::PauseMedia => {
                        if self
                            .smtc
                            .snapshot()
                            .active()
                            .is_some_and(|m| m.status == MediaPlaybackState::Playing)
                        {
                            self.smtc.send(MediaCommand::PlayPause);
                        }
                    }
                    AutomationTrigger::SetFocusMode(on) => {
                        self.settings.focus_mode_enabled = on;
                    }
                }
            }
        }

        let mut media_snap = self.smtc.snapshot();
        media_snap
            .sessions
            .retain(|s| filter_session_id(&s.id, &self.settings));
        if media_snap.active_index >= media_snap.sessions.len() {
            media_snap.active_index = 0;
        }

        // Trigger NextUp flyout when track title changes
        if let Some(active) = media_snap.active() {
            if !active.title.is_empty() && active.title != self.last_track_title {
                let is_change = !self.last_track_title.is_empty();
                self.last_track_title = active.title.clone();
                if is_change
                    && active.status == MediaPlaybackState::Playing
                    && (!self.settings.disable_if_fullscreen
                        || !is_fullscreen_app_running(std::process::id()))
                {
                    if let Some(ref mut nu) = self.nextup_flyout {
                        nu.update_theme(&self.settings, &self.tokens, self.loc.get("UpNext"));
                        nu.show_track(active, &self.monitors);
                    }
                }
            }
        }

        let t_tick = t_start.elapsed();
        if self.color_pick_due.is_some_and(|t| Instant::now() >= t) {
            self.color_pick_due = None;
            if let Some((hex, r, g, b)) = sample_cursor_pixel_hex() {
                self.clipboard_preview = hex.clone();
                self.color_history.retain(|(h, _, _, _)| h != &hex);
                self.color_history.insert(0, (hex.clone(), r, g, b));
                self.color_history.truncate(6);
                let content = self.popover_content("ColorPicker");
                if let (Some(ref mut p), Some(c)) = (&mut self.widget_popover, content) {
                    if p.open_widget() == Some("ColorPicker") {
                        p.update(c);
                    }
                }
                let label = format!("Copied {hex} ({r},{g},{b})");
                for isl in &mut self.islands {
                    isl.show_osd(&label, 1.0);
                }
                if let Some(ref mut lk) = self.lockkeys_flyout {
                    lk.show_notice(&self.monitors, &label);
                }
            }
        }

        if tick_1hz {
            let open = self
                .widget_popover
                .as_ref()
                .and_then(|p| p.open_widget().map(|s| s.to_string()));
            if let Some(id) = open {
                if matches!(
                    id.as_str(),
                    "SystemStats"
                        | "TopCpu"
                        | "TopRam"
                        | "Brightness"
                        | "NetSpeed"
                        | "Battery"
                        | "UsbEject"
                        | "VirtualDesktops"
                        | "Clock"
                        | "QuickSettings"
                        | "SunriseSunset"
                        | "DayProgress"
                        | "Stopwatch"
                        | "Countdown"
                ) {
                    if let Some(c) = self.popover_content(&id) {
                        if let Some(ref mut p) = self.widget_popover {
                            p.update(c);
                        }
                    }
                }
            }
        }
        if tick_1hz && self.volume_flyout.as_ref().is_some_and(|v| v.is_visible()) {
            // Keep the audio engine in its fast-poll mode while the mixer is on screen.
            self.audio.send(AudioCommand::Refresh);
        }
        let audio_snap = self.audio.snapshot();
        if (self.last_volume - audio_snap.master_volume).abs() > 0.01 && self.last_volume >= 0.0 {
            if let Some(ref mut vf) = self.volume_flyout {
                vf.update_audio(&audio_snap, &self.settings, &self.tokens);
            }
        }
        self.last_volume = audio_snap.master_volume;

        if let Some(ref mut mf) = self.media_flyout {
            mf.update_data(&media_snap, &self.settings, &self.tokens);
        }
        if let Some(ref mut vf) = self.volume_flyout {
            vf.update_wireless(&self.wireless);
            vf.update_audio(&audio_snap, &self.settings, &self.tokens);
        }
        if let Some(ref mut pv) = self.preview {
            pv.update_theme(&self.settings, &self.tokens);
        }
        if let Some(ref mut sw) = self.settings_win {
            sw.sync_external(&self.settings, &self.tokens);
        }

        let media_in_widgets = self.has_active_widget(|w| w == "Media");
        let viz_needed = self.settings.taskbar_visualizer_enabled
            && self.settings.taskbar_widget_enabled
            && media_in_widgets
            && media_snap
                .active()
                .is_some_and(|a| a.status == MediaPlaybackState::Playing);
        self.visualizer.set_active(viz_needed);
        let viz_snap = self.visualizer.snapshot();
        let fs_active = is_fullscreen_app_running(std::process::id());
        let global_dyn = crate::platform::windows::evaluate_dynamic_surface_state_ex(
            &self.tracked_windows,
            0,
            self.hw_snap.energy_saver_active,
            fs_active,
            &fg_app_name,
        );
        self.autohide.force_hide = self
            .tokens
            .resolve_dock_surface_full(&self.settings, global_dyn, &fg_app_name, &fg_title)
            .force_hide;
        let autohide_hidden = self.update_autohide_inputs(fs_active);
        let top_bar_hidden = self.update_top_bar_fullscreen_hidden(fs_active);

        let t_pre = t_start.elapsed();
        let data_ctx = WidgetDataContext {
            settings: &self.settings,
            hw: &self.hw_snap,
            top_procs: &self.top_procs,
            brightness_pct: self.brightness_pct,
            usb_drives: &self.usb_drives,
            media: &media_snap,
            visualizer: &viz_snap,
            weather: self.weather.as_ref(),
            wireless: &self.wireless,
            ai_quotas: &self.ai_quotas,
            market: &self.market,
            master_volume: audio_snap.master_volume,
            master_muted: audio_snap.master_muted,
            mic_muted: audio_snap.mic_muted,
            night_light_on: QuickSettingsService::read_state().night_light_on,
            focus: &self.focus_state,
            stopwatch: &self.stopwatch,
            countdown: &self.countdown,
            screen_time: &self.screen_time,
            todos: self.todos.items(),
            notes: self.notes.notes(),
            calendar_events: &self.calendar_events,
            active_window_title: &fg_title,
            active_window_app: &fg_app_name,
            virtual_desktop_index: self.virtual_desktop_index,
            virtual_desktop_count: self.virtual_desktop_count,
            clipboard_preview: &self.clipboard_preview,
            recent_files: &self.recent_files_cache,
            audio_sessions: &audio_snap.app_sessions,
            custom_script: &self.custom_script_output,
            custom_widget_outputs: &self.custom_widget_outputs,
        };

        let desktop_fg = unsafe {
            let fg = GetForegroundWindow();
            let mut cls = [0u16; 32];
            let len = windows::Win32::UI::WindowsAndMessaging::GetClassNameW(fg, &mut cls);
            let cname = String::from_utf16_lossy(&cls[..len.max(0) as usize]);
            cname == "Progman" || cname == "WorkerW" || fg.0.is_null()
        };
        if desktop_fg {
            self.last_fg_window = None;
        } else if let Some(fg) = self
            .tracked_windows
            .iter()
            .find(|w| w.is_foreground && w.pid != std::process::id())
        {
            self.last_fg_window = Some(TopBarActiveApp {
                hwnd_raw: fg.hwnd_raw,
                pid: fg.pid,
                exe_path: fg.exe_path.clone(),
                app_name: fg.exe_name.clone(),
                title: fg.title.clone(),
            });
        }

        // A timer started from the launcher shows up in the dock even when its widget is
        // not added, until it has finished (plus a short moment to see "00:00").
        let cd = &self.countdown;
        let cd_active = cd.running
            || (cd.remaining_sec > 0 && cd.remaining_sec < cd.total_sec)
            || self
                .countdown_done_at
                .is_some_and(|t| t.elapsed() < Duration::from_secs(20));
        let mut extra: Vec<&str> = Vec::new();
        if cd_active && !self.settings.widgets.iter().any(|w| w == "Countdown") {
            extra.push("Countdown");
        }
        if self.focus_state.running && !self.settings.widgets.iter().any(|w| w == "Focus") {
            extra.push("Focus");
        }
        let dock_settings_owned;
        let dock_settings: &AppSettings = if extra.is_empty() {
            &self.settings
        } else {
            let mut s = self.settings.clone();
            s.widgets.extend(extra.iter().map(|e| e.to_string()));
            dock_settings_owned = s;
            &dock_settings_owned
        };

        let t_ctx = t_start.elapsed();
        for (i, dock) in self.docks.iter_mut().enumerate() {
            if let Some(mon) = self.monitors.get(i) {
                let mon_filter = if i == 0 || self.settings.mirror_main_dock {
                    None
                } else {
                    Some(i)
                };
                let running =
                    project_running_apps(&self.tracked_windows, &self.settings, mon_filter);
                let mon_handle = unsafe {
                    use windows::Win32::Foundation::POINT;
                    use windows::Win32::Graphics::Gdi::{
                        MonitorFromPoint, MONITOR_DEFAULTTONEAREST,
                    };
                    MonitorFromPoint(
                        POINT {
                            x: (mon.bounds.x + 8.0) as i32,
                            y: (mon.bounds.y + 8.0) as i32,
                        },
                        MONITOR_DEFAULTTONEAREST,
                    )
                    .0 as usize
                };
                let dyn_state = crate::platform::windows::evaluate_dynamic_surface_state_ex(
                    &self.tracked_windows,
                    mon_handle,
                    self.hw_snap.energy_saver_active,
                    fs_active,
                    &fg_app_name,
                );
                dock.set_pinned_tray_items(self.pinned_tray_items.clone());
                if dock_settings.dock_surface.background
                    == crate::config::SurfaceBackground::LiquidGlass
                {
                    let occluded = crate::platform::windows::does_any_window_cover_rect(
                        &self.tracked_windows,
                        dock.bar_screen_rect(),
                    );
                    dock.set_backdrop_occluded(occluded);
                }
                dock.update_state(
                    mon.clone(),
                    dock_settings,
                    &self.tokens,
                    &running,
                    &data_ctx,
                    autohide_hidden,
                    dyn_state,
                );
            }
        }
        if prof {
            crate::log::info(format!(
                "REFRESH_PROFILE 1hz_block={:.2}ms flyouts+snapshots={:.2}ms ctx={:.2}ms docks={:.2}ms",
                t_tick.as_secs_f64() * 1000.0,
                (t_pre - t_tick).as_secs_f64() * 1000.0,
                (t_ctx - t_pre).as_secs_f64() * 1000.0,
                (t_start.elapsed() - t_ctx).as_secs_f64() * 1000.0,
            ));
        }
        // Keep the reserved work area in step with the bar (layout / height / edge
        // changes from Settings), like the native taskbar.
        let reserve = self.settings.auto_hide == crate::config::AutoHideMode::Disabled;
        for (ab, d) in self._appbars.iter().zip(self.docks.iter()) {
            ab.update(
                self.settings.edge,
                d.bar_screen_rect(),
                d.monitor_bounds(),
                reserve,
            );
        }
        for (i, tb) in self.top_bars.iter_mut().enumerate() {
            if let Some(mon) = self.monitors.get(i) {
                let dyn_state = crate::platform::windows::evaluate_dynamic_surface_state_ex(
                    &self.tracked_windows,
                    0,
                    self.hw_snap.energy_saver_active,
                    fs_active,
                    &fg_app_name,
                );
                tb.set_pinned_tray_items(self.pinned_tray_items.clone());
                tb.set_active_app(self.last_fg_window.clone());
                if self.settings.top_bar.surface.background
                    == crate::config::SurfaceBackground::LiquidGlass
                {
                    let occluded = crate::platform::windows::does_any_window_cover_rect(
                        &self.tracked_windows,
                        tb.bar_screen_rect(),
                    );
                    tb.set_backdrop_occluded(occluded);
                }
                tb.update_state(
                    mon.clone(),
                    &self.settings,
                    &self.tokens,
                    &[],
                    &data_ctx,
                    top_bar_hidden,
                    dyn_state,
                );
            }
        }
        for (ab, tb) in self.top_appbars.iter().zip(self.top_bars.iter()) {
            ab.update(
                crate::config::DockEdge::Top,
                tb.bar_screen_rect(),
                tb.monitor_bounds(),
                !fs_active,
            );
        }
        self.media_anchor = self
            .docks
            .iter()
            .chain(self.top_bars.iter())
            .find_map(|d| d.slot_anchor("widget:Media"));
        self.audio_anchor = self
            .docks
            .iter()
            .chain(self.top_bars.iter())
            .find_map(|d| d.slot_anchor("widget:Audio"))
            .or_else(|| self.osd_center_anchor());
        for (i, isl) in self.islands.iter_mut().enumerate() {
            if let Some(mon) = self.monitors.get(i) {
                isl.update(mon, &data_ctx, &self.tokens, fs_active, desktop_fg);
            }
        }
    }
}

unsafe extern "system" fn ctrl_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppController;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let app = &mut *ptr;

    match msg {
        WM_APP_STATE_UPDATED => {
            crate::ui::window_base::WAKE_PENDING.store(false, std::sync::atomic::Ordering::Release);
            app.drain_events();
            app.refresh_all(false);
            LRESULT(0)
        }
        crate::ui::window_base::WM_APP_OPEN_SETTINGS => {
            let mon_opt = app
                .monitors
                .iter()
                .find(|m| m.is_primary)
                .or_else(|| app.monitors.first())
                .cloned();
            if let (Some(ref mut sw), Some(mon)) = (&mut app.settings_win, mon_opt) {
                sw.open(&mon, &app.settings, &app.tokens);
            }
            LRESULT(0)
        }
        crate::ui::window_base::WM_APP_VIZ_FRAME => {
            app.viz_pending
                .store(false, std::sync::atomic::Ordering::Release);
            let snap = app.visualizer.snapshot();
            if snap.has_content != app.last_viz_has_content {
                // Spectrum appeared/disappeared: the media tile changes width.
                app.last_viz_has_content = snap.has_content;
                app.refresh_all(false);
            } else {
                for dock in app.docks.iter_mut() {
                    dock.set_visualizer_bars(&snap.bars);
                }
                for tb in app.top_bars.iter_mut() {
                    tb.set_visualizer_bars(&snap.bars);
                }
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_1HZ => {
            app.drain_events();
            app.refresh_all(true);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_AUTOHIDE => {
            let prev = app.last_autohide_hidden;
            let prev_tb = app.last_top_bar_hidden;
            let fs = is_fullscreen_app_running(std::process::id());
            let next = app.update_autohide_inputs(fs);
            let next_tb = app.update_top_bar_fullscreen_hidden(fs);
            if next != prev || next_tb != prev_tb {
                app.refresh_all(false);
            }
            LRESULT(0)
        }
        WM_APP_TRAY_CALLBACK => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP || ev == WM_RBUTTONUP {
                let mon_opt = app
                    .monitors
                    .iter()
                    .find(|m| m.is_primary)
                    .or_else(|| app.monitors.first());
                if let (Some(ref mut sw), Some(mon)) = (&mut app.settings_win, mon_opt) {
                    sw.open(mon, &app.settings, &app.tokens);
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                show_native_volume_osd();
                mark_clean_exit();
                TaskbarReplacementSession::end();
                unsafe { PostQuitMessage(0) };
            }
            LRESULT(0)
        }
                windows::Win32::UI::WindowsAndMessaging::WM_COPYDATA => {
            // `bettertaskbar.exe --click-slot <key> [--right]`: automation hook that posts a
            // real mouse click to the slot, so flyouts open through the normal code path.
            let cds = &*(lparam.0 as *const windows::Win32::System::DataExchange::COPYDATASTRUCT);
            if cds.dwData == SLOT_CLICK_LEFT || cds.dwData == SLOT_CLICK_RIGHT {
                let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                let key = String::from_utf8_lossy(bytes).to_string();
                let target = app
                    .docks
                    .iter()
                    .chain(app.top_bars.iter())
                    .find_map(|d| d.slot_click_target(&key));
                match target {
                    Some((h, x, y)) => {
                        let lp = LPARAM(((y as u32 as isize) << 16) | (x as u32 as isize & 0xFFFF));
                        let (down, up) = if cds.dwData == SLOT_CLICK_RIGHT {
                            (
                                windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONDOWN,
                                WM_RBUTTONUP,
                            )
                        } else {
                            (windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN, WM_LBUTTONUP)
                        };
                        let _ = PostMessageW(h, windows::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE, WPARAM(0), lp);
                        let _ = PostMessageW(h, down, WPARAM(1), lp);
                        let _ = PostMessageW(h, up, WPARAM(0), lp);
                        return LRESULT(1);
                    }
                    None => {
                        let keys: Vec<String> = app
                            .docks
                            .iter()
                            .chain(app.top_bars.iter())
                            .flat_map(|d| d.slot_keys())
                            .collect();
                        log::info(format!("--click-slot: no slot '{key}'. Available: {}", keys.join(", ")));
                        return LRESULT(0);
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DISPLAYCHANGE => {
            app.monitors = enumerate_monitors();
            app.sync_monitors_and_docks();
            app.configure_hot_corners();
            if app.settings.replace_native_taskbar {
                TaskbarReplacementSession::enforce_hidden();
            }
            app.refresh_all(false);
            LRESULT(0)
        }
        0x001A /* WM_SETTINGCHANGE */ => {
            if app.settings.accent_source == crate::config::AccentColorSource::WallpaperDominant {
                let tx = app.accent_tx.clone();
                let wake = Arc::clone(&app.wake_cb);
                std::thread::Builder::new()
                    .name("bt-wallpaper-accent".into())
                    .spawn(move || {
                        let _ = tx.send(crate::theme::wallpaper::sample_wallpaper_accent());
                        wake();
                    })
                    .ok();
            }
            LRESULT(0)
        }
        other if other != 0 && other == SHELL_HOOK_MSG.load(Ordering::SeqCst) => {
            let code = wparam.0;
            let target_hwnd = lparam.0 as usize;
            // HSHELL_FLASH = 0x8006, HSHELL_WINDOWDESTROYED = 2,
            // HSHELL_WINDOWACTIVATED = 4, HSHELL_RUDEAPPACTIVATED = 0x8004
            if code == 0x8006 && target_hwnd != 0 {
                if app.flashing_hwnds.insert(target_hwnd) {
                    app.apply_flashing_state();
                    app.refresh_all(false);
                }
            } else if matches!(code, 2 | 4 | 0x8004) && app.flashing_hwnds.remove(&target_hwnd) {
                app.apply_flashing_state();
                app.refresh_all(false);
            }
            LRESULT(0)
        }
        other if other != 0 && other == TASKBAR_CREATED_MSG.load(Ordering::SeqCst) => {
            app.monitors = enumerate_monitors();
            app.own_tray = Some(OwnTrayIcon::new(
                hwnd,
                WM_APP_TRAY_CALLBACK,
                app.settings.tray_icon_hide,
            ));
            if app.settings.replace_native_taskbar {
                TaskbarReplacementSession::enforce_hidden();
            }
            app.refresh_all(false);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
