use crate::platform::shell::{open_url, send_key_combo};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{w, HSTRING};
use windows::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_LWIN, VK_OEM_3, VK_SHIFT};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;

static ALWAYS_AWAKE_ON: AtomicBool = AtomicBool::new(false);

pub fn is_always_awake_enabled() -> bool {
    ALWAYS_AWAKE_ON.load(Ordering::Relaxed)
}

pub fn set_always_awake(enabled: bool) -> bool {
    ALWAYS_AWAKE_ON.store(enabled, Ordering::Relaxed);
    unsafe {
        if enabled {
            let _ =
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        } else {
            let _ = SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
    enabled
}

pub fn toggle_always_awake() -> bool {
    set_always_awake(!is_always_awake_enabled())
}

/// Checks common install locations for Microsoft PowerToys.
pub fn detect_powertoys_exe() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("PowerToys").join("PowerToys.exe"));
    }
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join("PowerToys").join("PowerToys.exe"));
    }
    candidates.push(PathBuf::from(r"C:\Program Files\PowerToys\PowerToys.exe"));
    candidates.into_iter().find(|p| p.is_file())
}

pub fn is_powertoys_installed() -> bool {
    detect_powertoys_exe().is_some()
}

pub fn open_powertoys_settings() {
    if let Some(exe) = detect_powertoys_exe() {
        let target = HSTRING::from(exe.to_string_lossy().as_ref());
        unsafe {
            let _ = ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOW);
        }
    } else {
        open_url("https://aka.ms/installpowertoys");
    }
}

/// Triggers Microsoft PowerToys Color Picker (`Win + Shift + C`).
pub fn trigger_color_picker() {
    send_key_combo(&[VK_LWIN.0, VK_SHIFT.0, b'C' as u16]);
}

/// Triggers Microsoft PowerToys FancyZones Layout Editor (`Win + Shift + ` `).
pub fn trigger_fancy_zones_editor() {
    send_key_combo(&[VK_LWIN.0, VK_SHIFT.0, VK_OEM_3.0]);
}

/// Triggers Microsoft PowerToys Text Extractor OCR (`Win + Shift + T`).
pub fn trigger_text_extractor() {
    send_key_combo(&[VK_LWIN.0, VK_SHIFT.0, b'T' as u16]);
}

/// Triggers Microsoft PowerToys Screen Ruler (`Win + Shift + M`).
pub fn trigger_screen_ruler() {
    send_key_combo(&[VK_LWIN.0, VK_SHIFT.0, b'M' as u16]);
}

/// Triggers Microsoft PowerToys Workspaces (`Win + Ctrl + ` `).
pub fn trigger_workspaces() {
    send_key_combo(&[VK_LWIN.0, VK_CONTROL.0, VK_OEM_3.0]);
}

/// Triggers Microsoft PowerToys Always on Top (`Win + Ctrl + T`).
pub fn trigger_always_on_top_shortcut() {
    send_key_combo(&[VK_LWIN.0, VK_CONTROL.0, b'T' as u16]);
}
