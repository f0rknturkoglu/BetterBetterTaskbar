use crate::theme::packs::ThemeManager;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};

#[derive(Debug, Clone)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub is_input: bool,
}

#[derive(Debug, Clone)]
pub struct AudioSessionInfo {
    pub pid: u32,
    pub display_name: String,
    pub exe_path: String,
    pub volume: f32,
    pub muted: bool,
    pub peak: f32,
    pub is_active: bool,
}

#[derive(Debug, Clone, Default)]
pub struct AudioSnapshot {
    pub master_volume: f32,
    pub master_muted: bool,
    pub mic_muted: bool,
    pub mic_volume: f32,
    pub default_output_name: String,
    pub default_input_name: String,
    pub output_devices: Vec<AudioDeviceInfo>,
    pub input_devices: Vec<AudioDeviceInfo>,
    pub app_sessions: Vec<AudioSessionInfo>,
}

pub enum AudioCommand {
    SetMasterVolume(f32),
    ToggleMasterMute,
    SetMicVolume(f32),
    ToggleMicMute,
    SetSessionVolume {
        pid: u32,
        volume: f32,
    },
    ToggleSessionMute {
        pid: u32,
    },
    SetDefaultDevice(String),
    Refresh,
    /// Relative master change in "notches" (wheel detents / key presses), applied in
    /// decibels so every step sounds equally loud, like pro audio apps.
    NudgeMasterVolume(f32),
    /// Relative per-app change in notches, on a perceptual (dB) curve.
    NudgeSessionVolume {
        pid: u32,
        notches: f32,
    },
}

/// Loudness change per notch.
const STEP_DB: f32 = 1.5;
/// Perceptual range used for per-app volumes (0 dB .. -60 dB).
const SESSION_RANGE_DB: f32 = 60.0;

fn session_to_perceptual(v: f32) -> f32 {
    if v <= 0.0 {
        0.0
    } else {
        (1.0 + 20.0 * v.log10() / SESSION_RANGE_DB).clamp(0.0, 1.0)
    }
}

fn perceptual_to_session(p: f32) -> f32 {
    if p <= 0.0 {
        0.0
    } else {
        10f32.powf((p.clamp(0.0, 1.0) - 1.0) * SESSION_RANGE_DB / 20.0)
    }
}

pub struct AudioEngine {
    snapshot: Arc<RwLock<AudioSnapshot>>,
    cmd_tx: Sender<AudioCommand>,
}

impl AudioEngine {
    pub fn start(on_update: Arc<dyn Fn() + Send + Sync>) -> Self {
        let _ = ThemeManager::list_themes;
        let snapshot = Arc::new(RwLock::new(AudioSnapshot::default()));
        let (cmd_tx, cmd_rx) = mpsc::channel::<AudioCommand>();
        let snap_clone = Arc::clone(&snapshot);

        thread::Builder::new()
            .name("bt-audio".into())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let enumerator: IMMDeviceEnumerator =
                    match CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) {
                        Ok(e) => e,
                        Err(_) => return,
                    };

                poll_audio_snapshot(&enumerator, &snap_clone);
                on_update();

                // Re-enumerating endpoints + sessions is a dozen COM calls plus a process
                // lookup per session. Poll fast (250ms) only for a few seconds after
                // something audio-related happened (a command, a volume key, the mixer
                // being open); otherwise a slow 2s poll is plenty for the dock widget.
                let mut fast_until = std::time::Instant::now() + Duration::from_secs(4);
                loop {
                    let interval = if std::time::Instant::now() < fast_until {
                        Duration::from_millis(250)
                    } else {
                        Duration::from_millis(2000)
                    };
                    let dirty = match cmd_rx.recv_timeout(interval) {
                        Ok(cmd) => {
                            fast_until = std::time::Instant::now() + Duration::from_secs(4);
                            let refresh_only = matches!(cmd, AudioCommand::Refresh);
                            handle_audio_cmd(&enumerator, cmd);
                            while let Ok(more) = cmd_rx.try_recv() {
                                handle_audio_cmd(&enumerator, more);
                            }
                            // Re-read immediately so the mixer / OSD show the new level now
                            // instead of on the next 250 ms poll.
                            let changed = poll_audio_snapshot(&enumerator, &snap_clone);
                            changed || !refresh_only
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            // Lightweight master/session refresh
                            poll_audio_snapshot(&enumerator, &snap_clone)
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    if dirty {
                        on_update();
                    }
                }
            })
            .ok();

        Self { snapshot, cmd_tx }
    }

    pub fn snapshot(&self) -> AudioSnapshot {
        self.snapshot.read().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn send(&self, cmd: AudioCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn sender(&self) -> Sender<AudioCommand> {
        self.cmd_tx.clone()
    }
}

unsafe fn current_session_volume(enumerator: &IMMDeviceEnumerator, pid: u32) -> Option<f32> {
    let dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
    let mgr = dev
        .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
        .ok()?;
    let list = mgr.GetSessionEnumerator().ok()?;
    for i in 0..list.GetCount().unwrap_or(0) {
        let Ok(ctrl) = list.GetSession(i) else {
            continue;
        };
        let Ok(c2) = windows::core::Interface::cast::<IAudioSessionControl2>(&ctrl) else {
            continue;
        };
        if c2.GetProcessId().unwrap_or(0) == pid {
            let sav = windows::core::Interface::cast::<ISimpleAudioVolume>(&ctrl).ok()?;
            return sav.GetMasterVolume().ok();
        }
    }
    None
}

unsafe fn handle_audio_cmd(enumerator: &IMMDeviceEnumerator, cmd: AudioCommand) {
    match cmd {
        AudioCommand::SetMasterVolume(v) => {
            if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                if let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let _ = ep.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), &GUID::zeroed());
                }
            }
        }
        AudioCommand::ToggleMasterMute => {
            if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                if let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let cur = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    let _ = ep.SetMute(!cur, &GUID::zeroed());
                }
            }
        }
        AudioCommand::SetMicVolume(v) => {
            if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) {
                if let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let _ = ep.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), &GUID::zeroed());
                }
            }
        }
        AudioCommand::ToggleMicMute => {
            if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) {
                if let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let cur = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    let _ = ep.SetMute(!cur, &GUID::zeroed());
                }
            }
        }
        AudioCommand::SetSessionVolume { pid, volume } => {
            mutate_session(enumerator, pid, |sav| {
                let _ = sav.SetMasterVolume(volume.clamp(0.0, 1.0), &GUID::zeroed());
            });
        }
        AudioCommand::ToggleSessionMute { pid } => {
            mutate_session(enumerator, pid, |sav| {
                let cur = sav.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                let _ = sav.SetMute(!cur, &GUID::zeroed());
            });
        }
        AudioCommand::SetDefaultDevice(id) => {
            let _ = set_default_audio_endpoint(&id);
        }
        AudioCommand::Refresh => {}
        AudioCommand::NudgeMasterVolume(notches) => {
            if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                if let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let (mut min_db, mut max_db, mut inc) = (0f32, 0f32, 0f32);
                    let _ = ep.GetVolumeRange(&mut min_db, &mut max_db, &mut inc);
                    let scalar = ep.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                    let cur_db = ep.GetMasterVolumeLevel().unwrap_or(min_db);
                    if notches > 0.0 && scalar < 0.005 {
                        // From silence, start at a quiet but audible level.
                        let _ = ep.SetMasterVolumeLevelScalar(0.02, &GUID::zeroed());
                    } else {
                        let target = (cur_db + notches * STEP_DB).clamp(min_db, max_db);
                        if notches < 0.0 && target <= min_db + 0.5 {
                            let _ = ep.SetMasterVolumeLevelScalar(0.0, &GUID::zeroed());
                        } else {
                            let _ = ep.SetMasterVolumeLevel(target, &GUID::zeroed());
                        }
                    }
                    if notches > 0.0 && ep.GetMute().map(|b| b.as_bool()).unwrap_or(false) {
                        let _ = ep.SetMute(false, &GUID::zeroed());
                    }
                }
            }
        }
        AudioCommand::NudgeSessionVolume { pid, notches } => {
            if let Some(v) = current_session_volume(enumerator, pid) {
                let p = session_to_perceptual(v) + notches * 0.025;
                let nv = if p <= 0.0 {
                    0.0
                } else {
                    perceptual_to_session(p)
                };
                handle_audio_cmd(
                    enumerator,
                    AudioCommand::SetSessionVolume { pid, volume: nv },
                );
            }
        }
    }
}

unsafe fn mutate_session(
    enumerator: &IMMDeviceEnumerator,
    target_pid: u32,
    f: impl FnOnce(&ISimpleAudioVolume),
) {
    let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
        return;
    };
    let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
        return;
    };
    let Ok(list) = mgr.GetSessionEnumerator() else {
        return;
    };
    let count = list.GetCount().unwrap_or(0);
    for i in 0..count {
        if let Ok(ctrl) = list.GetSession(i) {
            if let Ok(ctrl2) = windows::core::Interface::cast::<IAudioSessionControl2>(&ctrl) {
                if ctrl2.GetProcessId().unwrap_or(0) == target_pid {
                    if let Ok(sav) = windows::core::Interface::cast::<ISimpleAudioVolume>(&ctrl) {
                        f(&sav);
                        break;
                    }
                }
            }
        }
    }
}

unsafe fn poll_audio_snapshot(
    enumerator: &IMMDeviceEnumerator,
    snap_arc: &Arc<RwLock<AudioSnapshot>>,
) -> bool {
    let mut master_volume = 0.0f32;
    let mut master_muted = false;
    let mut default_output_name = String::from("Speakers");
    let mut app_sessions = Vec::new();

    if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
        default_output_name = read_device_name(&dev).unwrap_or(default_output_name);
        if let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
            master_volume = ep.GetMasterVolumeLevelScalar().unwrap_or(0.0);
            master_muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        }
        if let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
            if let Ok(list) = mgr.GetSessionEnumerator() {
                let count = list.GetCount().unwrap_or(0);
                for i in 0..count {
                    let Ok(ctrl) = list.GetSession(i) else {
                        continue;
                    };
                    let Ok(ctrl2) = windows::core::Interface::cast::<IAudioSessionControl2>(&ctrl)
                    else {
                        continue;
                    };
                    let pid = ctrl2.GetProcessId().unwrap_or(0);
                    if pid == 0 {
                        continue;
                    }
                    let exe_path =
                        crate::platform::windows::query_process_path(pid).unwrap_or_default();
                    let raw_name = ctrl
                        .GetDisplayName()
                        .ok()
                        .map(|p| {
                            let s = p.to_string().unwrap_or_default();
                            CoTaskMemFree(Some(p.0 as *const _));
                            s
                        })
                        .unwrap_or_default();
                    let display_name = if !raw_name.is_empty() && !raw_name.starts_with('@') {
                        raw_name
                    } else {
                        std::path::Path::new(&exe_path)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("App")
                            .to_string()
                    };

                    let (volume, muted) =
                        windows::core::Interface::cast::<ISimpleAudioVolume>(&ctrl)
                            .map(|sav| {
                                (
                                    sav.GetMasterVolume().unwrap_or(1.0),
                                    sav.GetMute().map(|b| b.as_bool()).unwrap_or(false),
                                )
                            })
                            .unwrap_or((1.0, false));

                    let peak = windows::core::Interface::cast::<IAudioMeterInformation>(&ctrl)
                        .and_then(|m| m.GetPeakValue())
                        .unwrap_or(0.0);

                    app_sessions.push(AudioSessionInfo {
                        pid,
                        display_name,
                        exe_path,
                        volume,
                        muted,
                        peak,
                        is_active: peak > 0.005 && !muted,
                    });
                }
            }
        }
    }

    let output_devices = list_devices(enumerator, false);
    let input_devices = list_devices(enumerator, true);
    let mut mic_muted = false;
    let mut mic_volume = 1.0f32;
    let mut default_input_name = String::from("Microphone");
    if let Ok(cap_dev) = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) {
        if let Some(name) = read_device_name(&cap_dev) {
            default_input_name = name;
        }
        if let Ok(ep) = cap_dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
            mic_muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            mic_volume = ep.GetMasterVolumeLevelScalar().unwrap_or(1.0);
        }
    }

    let changed = if let Ok(guard) = snap_arc.read() {
        (guard.master_volume - master_volume).abs() > 0.004
            || guard.master_muted != master_muted
            || guard.mic_muted != mic_muted
            || (guard.mic_volume - mic_volume).abs() > 0.01
            || guard.default_output_name != default_output_name
            || guard.default_input_name != default_input_name
            || guard.app_sessions.len() != app_sessions.len()
            || guard.output_devices.len() != output_devices.len()
            || app_sessions
                .iter()
                .zip(guard.app_sessions.iter())
                .any(|(a, b)| {
                    a.pid != b.pid
                        || (a.volume - b.volume).abs() > 0.01
                        || a.muted != b.muted
                        || a.is_active != b.is_active
                })
    } else {
        true
    };

    if let Ok(mut guard) = snap_arc.write() {
        guard.master_volume = master_volume;
        guard.master_muted = master_muted;
        guard.mic_muted = mic_muted;
        guard.mic_volume = mic_volume;
        guard.default_output_name = default_output_name;
        guard.default_input_name = default_input_name;
        guard.output_devices = output_devices;
        guard.input_devices = input_devices;
        guard.app_sessions = app_sessions;
    }
    changed
}

unsafe fn list_devices(enumerator: &IMMDeviceEnumerator, is_input: bool) -> Vec<AudioDeviceInfo> {
    let flow = if is_input { eCapture } else { eRender };
    let default_id = enumerator
        .GetDefaultAudioEndpoint(flow, eConsole)
        .ok()
        .and_then(|d| read_device_id(&d))
        .unwrap_or_default();
    let Ok(coll) = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
        return Vec::new();
    };
    let count = coll.GetCount().unwrap_or(0);
    let mut out = Vec::new();
    for i in 0..count {
        if let Ok(dev) = coll.Item(i) {
            let id = read_device_id(&dev).unwrap_or_default();
            let name = read_device_name(&dev).unwrap_or_else(|| "Audio Device".into());
            out.push(AudioDeviceInfo {
                is_default: !default_id.is_empty() && id == default_id,
                id,
                name,
                is_input,
            });
        }
    }
    out
}

unsafe fn read_device_id(dev: &IMMDevice) -> Option<String> {
    let pw = dev.GetId().ok()?;
    let s = pw.to_string().ok();
    CoTaskMemFree(Some(pw.0 as *const _));
    s
}

unsafe fn read_device_name(dev: &IMMDevice) -> Option<String> {
    let store = dev.OpenPropertyStore(STGM_READ).ok()?;
    let pv = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
    let pw = PropVariantToStringAlloc(&pv).ok()?;
    let s = pw.to_string().ok();
    CoTaskMemFree(Some(pw.0 as *const _));
    s
}

/// Switches the Windows default audio endpoint using the undocumented-but-standard IPolicyConfig COM interface.
unsafe fn set_default_audio_endpoint(device_id: &str) -> bool {
    #[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    unsafe trait IPolicyConfig: windows_core::IUnknown {
        fn get_mix_format(&self) -> windows_core::HRESULT;
        fn get_device_format(&self) -> windows_core::HRESULT;
        fn reset_device_format(&self) -> windows_core::HRESULT;
        fn set_device_format(&self) -> windows_core::HRESULT;
        fn get_processing_period(&self) -> windows_core::HRESULT;
        fn set_processing_period(&self) -> windows_core::HRESULT;
        fn get_share_mode(&self) -> windows_core::HRESULT;
        fn set_share_mode(&self) -> windows_core::HRESULT;
        fn get_property_value(&self) -> windows_core::HRESULT;
        fn set_property_value(&self) -> windows_core::HRESULT;
        fn set_default_endpoint(&self, device_id: PCWSTR, role: i32) -> windows_core::HRESULT;
        fn set_endpoint_visibility(&self) -> windows_core::HRESULT;
    }

    const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    let Ok(policy) = CoCreateInstance::<_, IPolicyConfig>(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL)
    else {
        return false;
    };
    let wide: Vec<u16> = device_id.encode_utf16().chain(Some(0)).collect();
    let pw = PCWSTR(wide.as_ptr());
    let _ = policy.set_default_endpoint(pw, 0); // eConsole
    let _ = policy.set_default_endpoint(pw, 1); // eMultimedia
    let _ = policy.set_default_endpoint(pw, 2); // eCommunications
    true
}
