use crate::log;
use chrono::Utc;
use std::fs;
use std::path::{Path, PathBuf};

pub const ABS_AUTOHIDE: u32 = 0x0000_0001;
pub const ABS_ALWAYSONTOP: u32 = 0x0000_0002;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlyoutPosEntry {
    pub hwnd_raw: usize,
    pub pid: u32,
    pub left: i32,
    pub top: i32,
}

pub fn taskbar_journal_path() -> PathBuf {
    log::app_data_dir().join("taskbar-state.txt")
}

pub fn flyout_journal_path() -> PathBuf {
    log::app_data_dir().join("flyout-positions.txt")
}

pub fn clean_exit_marker_path() -> PathBuf {
    log::app_data_dir().join("clean-exit.marker")
}

pub fn heartbeat_path() -> PathBuf {
    log::app_data_dir().join("heartbeat.txt")
}

pub fn crash_history_path() -> PathBuf {
    log::app_data_dir().join("crash-history.txt")
}

pub fn write_heartbeat() {
    let _ = write_heartbeat_at(&heartbeat_path(), Utc::now().timestamp());
}

pub fn write_heartbeat_at(path: &Path, now_epoch: i64) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("txt.tmp");
    fs::write(&tmp, format!("{now_epoch}\n"))?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(tmp, path)
}

pub fn heartbeat_age_secs_at(path: &Path, now_epoch: i64) -> Option<u64> {
    let raw = fs::read_to_string(path).ok()?;
    let ts = raw.trim().parse::<i64>().ok()?;
    Some((now_epoch - ts).max(0) as u64)
}

/// Records a crash timestamp and returns true if recent crashes stay within the circuit-breaker budget.
pub fn record_crash_and_allow_restart_at(
    path: &Path,
    now_epoch: i64,
    max_crashes: usize,
    window_secs: i64,
) -> bool {
    let mut recent: Vec<i64> = fs::read_to_string(path)
        .ok()
        .map(|txt| {
            txt.lines()
                .filter_map(|l| l.trim().parse::<i64>().ok())
                .filter(|&ts| now_epoch - ts <= window_secs && ts <= now_epoch + 5)
                .collect()
        })
        .unwrap_or_default();
    recent.push(now_epoch);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let body: String = recent.iter().map(|ts| format!("{ts}\n")).collect();
    let tmp = path.with_extension("txt.tmp");
    if fs::write(&tmp, body).is_ok() {
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        let _ = fs::rename(tmp, path);
    }
    recent.len() <= max_crashes
}

pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        log::error(format!("Panic caught by self-healing hook: {info}"));
        restore_native_taskbars();
    }));
}

pub fn write_taskbar_journal_to(path: &Path, state: u32) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("txt.tmp");
    fs::write(
        &tmp,
        format!("{}\n", state & (ABS_AUTOHIDE | ABS_ALWAYSONTOP)),
    )?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(tmp, path)
}

pub fn read_taskbar_journal_from(path: &Path) -> Option<u32> {
    let text = fs::read_to_string(path).ok()?;
    let val = text.trim().parse::<u32>().ok()?;
    Some(val & (ABS_AUTOHIDE | ABS_ALWAYSONTOP))
}

pub fn write_flyout_journal_to(path: &Path, entries: &[FlyoutPosEntry]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut content = String::new();
    for e in entries {
        content.push_str(&format!("{} {} {} {}\n", e.hwnd_raw, e.pid, e.left, e.top));
    }
    let tmp = path.with_extension("txt.tmp");
    fs::write(&tmp, content)?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(tmp, path)
}

pub fn parse_flyout_journal(text: &str) -> Vec<FlyoutPosEntry> {
    text.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() != 4 {
                return None;
            }
            Some(FlyoutPosEntry {
                hwnd_raw: parts[0].parse().ok()?,
                pid: parts[1].parse().ok()?,
                left: parts[2].parse().ok()?,
                top: parts[3].parse().ok()?,
            })
        })
        .collect()
}

pub fn mark_clean_exit() {
    let _ = fs::write(clean_exit_marker_path(), b"ok");
}

pub fn clear_clean_exit_marker() {
    let _ = fs::remove_file(clean_exit_marker_path());
}

/// Repairs any leftover taskbar/flyout journals on startup before touching the desktop.
pub fn heal_pending_journals_on_startup() {
    if taskbar_journal_path().exists() || flyout_journal_path().exists() {
        log::info(
            "Found pending taskbar recovery journal on startup; restoring native taskbar first",
        );
        restore_native_taskbars();
    }
    clear_clean_exit_marker();
}

/// Restores native primary & secondary Windows taskbars and flyout positions.
pub fn restore_native_taskbars() {
    #[cfg(windows)]
    unsafe {
        use std::thread;
        use std::time::Duration;
        use windows::core::w;
        use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
        use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_SETSTATE, APPBARDATA};
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, FindWindowW, GetClassNameW, GetWindowThreadProcessId, IsWindow,
            IsWindowVisible, RegisterWindowMessageW, SendNotifyMessageW, SetWindowPos, ShowWindow,
            HWND_BROADCAST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
            SWP_SHOWWINDOW, SW_SHOW,
        };

        // 1. Restore any anchored shell flyouts (PID-checked so recycled HWNDs are never moved)
        let fpath = flyout_journal_path();
        if let Ok(raw) = fs::read_to_string(&fpath) {
            let entries = parse_flyout_journal(&raw);
            let mut owned_by_other = false;
            for entry in entries {
                let hwnd = HWND(entry.hwnd_raw as *mut core::ffi::c_void);
                if !IsWindow(hwnd).as_bool() {
                    continue;
                }
                let mut actual_pid: u32 = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut actual_pid));
                if actual_pid != entry.pid {
                    owned_by_other = true;
                    continue;
                }
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    entry.left,
                    entry.top,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            if !owned_by_other {
                let _ = fs::remove_file(&fpath);
            }
        }

        // 2. Read saved taskbar state
        let jpath = taskbar_journal_path();
        let has_journal = jpath.exists();
        let state = read_taskbar_journal_from(&jpath).unwrap_or(ABS_ALWAYSONTOP);

        // 3. Re-assert primary & secondary taskbars up to 3 times
        let primary = FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default();
        if !primary.0.is_null() {
            for attempt in 0..3 {
                let mut abd = APPBARDATA {
                    cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                    hWnd: primary,
                    lParam: LPARAM(state as isize),
                    ..Default::default()
                };
                SHAppBarMessage(ABM_SETSTATE, &mut abd);

                let _ = ShowWindow(primary, SW_SHOW);
                let _ = SetWindowPos(
                    primary,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE
                        | SWP_NOSIZE
                        | SWP_NOZORDER
                        | SWP_NOACTIVATE
                        | SWP_SHOWWINDOW
                        | SWP_FRAMECHANGED,
                );

                unsafe extern "system" fn enum_secondary(hwnd: HWND, _: LPARAM) -> BOOL {
                    let mut cls = [0u16; 64];
                    let len = GetClassNameW(hwnd, &mut cls);
                    if len > 0 {
                        let name = String::from_utf16_lossy(&cls[..len as usize]);
                        if name == "Shell_SecondaryTrayWnd" {
                            let _ = ShowWindow(hwnd, SW_SHOW);
                            let _ = SetWindowPos(
                                hwnd,
                                None,
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE
                                    | SWP_NOSIZE
                                    | SWP_NOZORDER
                                    | SWP_NOACTIVATE
                                    | SWP_SHOWWINDOW
                                    | SWP_FRAMECHANGED,
                            );
                        }
                    }
                    BOOL(1)
                }
                let _ = EnumWindows(Some(enum_secondary), LPARAM(0));

                if attempt < 2 {
                    thread::sleep(Duration::from_millis(80));
                }
            }

            if has_journal && IsWindowVisible(primary).as_bool() {
                let _ = fs::remove_file(&jpath);
            }
        }

        // 4. Broadcast TaskbarCreated so tray apps re-register with Explorer
        let msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        if msg != 0 {
            let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
        }
    }
}

/// Spawns a detached copy of ourselves with `--watchdog <pid>` (and `--auto-restart` when enabled)
/// to guarantee taskbar recovery and freeze/crash self-healing even on `taskkill /F`.
pub fn spawn_watchdog_process(auto_restart: bool) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let pid = std::process::id();
        if let Ok(exe) = std::env::current_exe() {
            let mut cmd = std::process::Command::new(exe);
            cmd.arg("--watchdog").arg(pid.to_string());
            if auto_restart {
                cmd.arg("--auto-restart");
            }
            let _ = cmd
                .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)
                .spawn();
        }
    }
}

/// Watchdog entry point: monitors parent exit and UI heartbeat stalls; restores taskbar and optionally restarts cleanly.
pub fn run_watchdog(parent_pid: u32, auto_restart: bool) {
    #[cfg(windows)]
    unsafe {
        use std::os::windows::process::CommandExt;
        use std::thread;
        use std::time::{Duration, Instant};
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows::Win32::System::Threading::{
            OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE,
        };

        let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid) else {
            return;
        };
        let started = Instant::now();
        let hb_path = heartbeat_path();
        let mut restart_needed = false;

        loop {
            let wait_res = WaitForSingleObject(handle, 2000);
            if wait_res == WAIT_OBJECT_0 {
                let marker = clean_exit_marker_path();
                if marker.exists() {
                    let _ = fs::remove_file(&marker);
                    let _ = fs::remove_file(&hb_path);
                    let _ = CloseHandle(handle);
                    return;
                }
                log::warn("Parent process exited unexpectedly; restoring native taskbar");
                restart_needed = auto_restart;
                break;
            } else if wait_res == WAIT_TIMEOUT {
                if started.elapsed().as_secs() >= 6 {
                    if let Some(age) = heartbeat_age_secs_at(&hb_path, Utc::now().timestamp()) {
                        if age > 12 {
                            log::error(format!(
                                "Parent UI heartbeat stalled for {age}s; terminating hung process"
                            ));
                            if let Ok(term_h) = OpenProcess(PROCESS_TERMINATE, false, parent_pid) {
                                let _ = TerminateProcess(term_h, 1);
                                let _ = CloseHandle(term_h);
                            }
                            restart_needed = auto_restart;
                            break;
                        }
                    }
                }
            } else {
                break;
            }
        }
        let _ = CloseHandle(handle);
        let _ = fs::remove_file(&hb_path);
        restore_native_taskbars();

        if restart_needed {
            let now = Utc::now().timestamp();
            if record_crash_and_allow_restart_at(&crash_history_path(), now, 3, 60) {
                log::info("Self-healing watchdog relaunching BetterTaskbar in 1.2s");
                thread::sleep(Duration::from_millis(1200));
                const DETACHED_PROCESS: u32 = 0x0000_0008;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe)
                        .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)
                        .spawn();
                }
            } else {
                log::error("Crash-loop circuit breaker tripped (>3 crashes in 60s); halting auto-restart with native taskbar restored");
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (parent_pid, auto_restart);
    }
}
