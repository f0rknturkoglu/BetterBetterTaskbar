use std::collections::VecDeque;
use std::ffi::c_void;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, WPARAM};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::MediaConnectStateConnected;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDriveStringsW};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, PostMessageW, WM_INPUTLANGCHANGEREQUEST,
};

#[derive(Debug, Clone, Default)]
pub struct StorageDriveInfo {
    pub letter: String,
    pub free_gb: f64,
    pub total_gb: f64,
    pub used_percent: f32,
    /// Volume label ("Windows", "DATA"); filled by `sample_drives_detailed`.
    pub label: String,
    /// "NVMe SSD", "SATA SSD", "HDD", "USB flash drive", "Network drive", ...
    pub kind: String,
    /// Device model ("Samsung SSD 980 PRO 1TB").
    pub model: String,
    /// File system ("NTFS", "exFAT").
    pub fs: String,
}

/// Drives with label, file system, model and type (bus + SSD/HDD). Opens each volume
/// with zero access rights (no admin needed); only used when the Storage card opens.
pub fn sample_drives_detailed() -> Vec<StorageDriveInfo> {
    let mut drives = sample_drives();
    for d in drives.iter_mut() {
        fill_drive_details(d);
    }
    drives
}

fn fill_drive_details(d: &mut StorageDriveInfo) {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetDriveTypeW, GetVolumeInformationW, FILE_FLAGS_AND_ATTRIBUTES,
        FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    let root: Vec<u16> = format!("{}\\", d.letter)
        .encode_utf16()
        .chain([0])
        .collect();
    unsafe {
        let mut name = [0u16; 128];
        let mut fsn = [0u16; 32];
        if GetVolumeInformationW(
            PCWSTR(root.as_ptr()),
            Some(&mut name),
            None,
            None,
            None,
            Some(&mut fsn),
        )
        .is_ok()
        {
            let z = |b: &[u16]| {
                String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())])
            };
            d.label = z(&name);
            d.fs = z(&fsn);
        }
        let dtype = GetDriveTypeW(PCWSTR(root.as_ptr()));
        match dtype {
            4 => {
                d.kind = "Network drive".into();
                return;
            }
            5 => {
                d.kind = "Optical drive".into();
                return;
            }
            6 => {
                d.kind = "RAM disk".into();
                return;
            }
            _ => {}
        }
        let dev: Vec<u16> = format!("\\\\.\\{}", d.letter)
            .encode_utf16()
            .chain([0])
            .collect();
        let Ok(h) = CreateFileW(
            PCWSTR(dev.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            HANDLE::default(),
        ) else {
            d.kind = if dtype == 2 {
                "Removable drive".into()
            } else {
                "Local disk".into()
            };
            return;
        };
        // STORAGE_PROPERTY_QUERY { PropertyId, QueryType, AdditionalParameters[1] }
        let query = |prop: u32, out: &mut [u8]| -> bool {
            let q: [u32; 3] = [prop, 0, 0];
            let mut got = 0u32;
            DeviceIoControl(
                h,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some(q.as_ptr() as *const core::ffi::c_void),
                12,
                Some(out.as_mut_ptr() as *mut core::ffi::c_void),
                out.len() as u32,
                Some(&mut got),
                None,
            )
            .is_ok()
                && got >= 8
        };
        let mut desc = [0u8; 1024];
        let mut bus = 0u32;
        let mut removable = false;
        if query(0, &mut desc) {
            let u32_at =
                |o: usize| u32::from_le_bytes([desc[o], desc[o + 1], desc[o + 2], desc[o + 3]]);
            let cstr = |o: u32| -> String {
                let o = o as usize;
                if o == 0 || o >= desc.len() {
                    return String::new();
                }
                let end = desc[o..]
                    .iter()
                    .position(|&c| c == 0)
                    .map(|e| o + e)
                    .unwrap_or(desc.len());
                String::from_utf8_lossy(&desc[o..end]).trim().to_string()
            };
            removable = desc[10] != 0;
            let vendor = cstr(u32_at(12));
            let product = cstr(u32_at(16));
            bus = u32_at(28);
            d.model = if vendor.is_empty()
                || product.to_lowercase().starts_with(&vendor.to_lowercase())
                || vendor.eq_ignore_ascii_case("nvme")
            {
                product
            } else {
                format!("{vendor} {product}")
            };
        }
        // DEVICE_SEEK_PENALTY_DESCRIPTOR: spinning disks incur a seek penalty.
        let mut seek = [0u8; 16];
        let ssd = if query(7, &mut seek) {
            Some(seek[8] == 0)
        } else {
            None
        };
        let _ = CloseHandle(h);
        let media = match ssd {
            Some(true) => "SSD",
            Some(false) => "HDD",
            None => "",
        };
        d.kind = match bus {
            17 => "NVMe SSD".into(),
            7 if removable => "USB flash drive".into(),
            7 if !media.is_empty() => format!("USB {media}"),
            7 => "USB drive".into(),
            12 | 13 => "SD card".into(),
            14 | 15 => "Virtual disk".into(),
            11 | 3 if !media.is_empty() => format!("SATA {media}"),
            _ if !media.is_empty() => media.into(),
            _ if dtype == 2 => "Removable drive".into(),
            _ => "Local disk".into(),
        };
    }
}

#[derive(Debug, Clone, Default)]
pub struct HardwareSnapshot {
    pub cpu_percent: f32,
    pub ram_percent: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub gpu_percent: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    /// An NVIDIA GPU is present (NVML loaded), even if this particular sample failed.
    pub gpu_available: bool,
    pub net_down_bps: u64,
    pub net_up_bps: u64,
    pub net_down_history: Vec<f32>,
    pub net_up_history: Vec<f32>,
    pub net_session_rx: u64,
    pub net_session_tx: u64,
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
    pub battery_ac_online: bool,
    pub battery_life_secs: Option<u32>,
    pub energy_saver_active: bool,
    pub keyboard_layout: String,
    pub drives: Vec<StorageDriveInfo>,
    pub cpu_history: Vec<f32>,
    pub ram_history: Vec<f32>,
    pub gpu_history: Vec<f32>,
}

pub struct HardwareReader {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    prev_rx: u64,
    prev_tx: u64,
    session_rx: u64,
    session_tx: u64,
    prev_net_time: std::time::Instant,
    nvml: Option<NvmlReader>,
    pdh_gpu: Option<PdhGpuReader>,
    cpu_hist: VecDeque<f32>,
    ram_hist: VecDeque<f32>,
    gpu_hist: VecDeque<f32>,
    net_down_hist: VecDeque<f32>,
    net_up_hist: VecDeque<f32>,
    /// Last successful GPU reading; NVML queries fail intermittently (e.g. while an
    /// Optimus dGPU is power-gated), which made the GPU columns blink in and out.
    gpu_last: Option<(f32, f32, std::time::Instant)>,
}

impl Default for HardwareReader {
    fn default() -> Self {
        Self::new()
    }
}

impl HardwareReader {
    pub fn new() -> Self {
        let nvml = NvmlReader::try_load();
        let pdh_gpu = if nvml.is_none() {
            PdhGpuReader::try_load()
        } else {
            None
        };
        Self {
            prev_idle: 0,
            prev_kernel: 0,
            prev_user: 0,
            prev_rx: 0,
            prev_tx: 0,
            session_rx: 0,
            session_tx: 0,
            prev_net_time: std::time::Instant::now(),
            nvml,
            pdh_gpu,
            cpu_hist: VecDeque::with_capacity(32),
            ram_hist: VecDeque::with_capacity(32),
            gpu_hist: VecDeque::with_capacity(32),
            net_down_hist: VecDeque::with_capacity(32),
            net_up_hist: VecDeque::with_capacity(32),
            gpu_last: None,
        }
    }

    pub fn sample(&mut self, include_drives: bool) -> HardwareSnapshot {
        let cpu = self.sample_cpu();
        let (ram_pct, ram_used, ram_total) = sample_memory();
        let fresh = self.nvml.as_ref().and_then(|n| n.sample()).or_else(|| {
            self.pdh_gpu
                .as_ref()
                .and_then(|p| p.sample())
                .map(|u| (u, 0.0))
        });
        let (gpu_pct, gpu_temp) = match (fresh, self.gpu_last) {
            (Some((u, t)), _) => {
                self.gpu_last = Some((u, t, std::time::Instant::now()));
                (Some(u), if t > 0.5 { Some(t) } else { None })
            }
            // Brief failure: keep showing the last reading.
            (None, Some((u, t, at))) if at.elapsed().as_secs() < 30 => {
                (Some(u), if t > 0.5 { Some(t) } else { None })
            }
            // Long failure on a GPU we have seen: it is idle/asleep — 0% load, no temp.
            (None, Some(_)) => (Some(0.0), None),
            (None, None) => (None, None),
        };
        let (net_down, net_up) = self.sample_net_speed();
        let (bat_pct, bat_chg, energy_saver, ac_online, bat_life) = sample_battery();
        let kbd = sample_keyboard_layout();
        let drives = if include_drives {
            sample_drives()
        } else {
            Vec::new()
        };

        push_hist(&mut self.cpu_hist, cpu);
        push_hist(&mut self.ram_hist, ram_pct);
        if let Some(g) = gpu_pct {
            push_hist(&mut self.gpu_hist, g);
        }
        push_hist(&mut self.net_down_hist, net_down as f32 / 1024.0);
        push_hist(&mut self.net_up_hist, net_up as f32 / 1024.0);

        HardwareSnapshot {
            cpu_percent: cpu,
            ram_percent: ram_pct,
            ram_used_gb: ram_used,
            ram_total_gb: ram_total,
            gpu_percent: gpu_pct,
            gpu_temp_c: gpu_temp,
            gpu_available: self.nvml.is_some() || self.pdh_gpu.is_some(),
            net_down_bps: net_down,
            net_up_bps: net_up,
            net_down_history: self.net_down_hist.iter().copied().collect(),
            net_up_history: self.net_up_hist.iter().copied().collect(),
            net_session_rx: self.session_rx,
            net_session_tx: self.session_tx,
            battery_percent: bat_pct,
            battery_charging: bat_chg,
            battery_ac_online: ac_online,
            battery_life_secs: bat_life,
            energy_saver_active: energy_saver,
            keyboard_layout: kbd,
            drives,
            cpu_history: self.cpu_hist.iter().copied().collect(),
            ram_history: self.ram_hist.iter().copied().collect(),
            gpu_history: self.gpu_hist.iter().copied().collect(),
        }
    }

    fn sample_cpu(&mut self) -> f32 {
        unsafe {
            let mut idle = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_err() {
                return 0.0;
            }
            let i = ft_to_u64(idle);
            let k = ft_to_u64(kernel);
            let u = ft_to_u64(user);

            let di = i.saturating_sub(self.prev_idle);
            let dk = k.saturating_sub(self.prev_kernel);
            let du = u.saturating_sub(self.prev_user);
            self.prev_idle = i;
            self.prev_kernel = k;
            self.prev_user = u;

            let total = dk + du;
            if total == 0 {
                return 0.0;
            }
            let busy = total.saturating_sub(di);
            ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
        }
    }

    fn sample_net_speed(&mut self) -> (u64, u64) {
        unsafe {
            let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut table_ptr).is_err() || table_ptr.is_null() {
                return (0, 0);
            }
            let num = (*table_ptr).NumEntries as usize;
            let rows: &[MIB_IF_ROW2] = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), num);
            let mut rx = 0u64;
            let mut tx = 0u64;
            for row in rows {
                // Skip software loopback (IfType == 24) and disconnected interfaces
                if row.Type != 24 && row.MediaConnectState == MediaConnectStateConnected {
                    rx = rx.saturating_add(row.InOctets);
                    tx = tx.saturating_add(row.OutOctets);
                }
            }
            FreeMibTable(table_ptr as *const c_void);

            let elapsed = self.prev_net_time.elapsed().as_secs_f64();
            self.prev_net_time = std::time::Instant::now();
            if self.prev_rx == 0 && self.prev_tx == 0 || elapsed <= 0.05 {
                self.prev_rx = rx;
                self.prev_tx = tx;
                return (0, 0);
            }
            let drx = rx.saturating_sub(self.prev_rx);
            let dtx = tx.saturating_sub(self.prev_tx);
            self.session_rx = self.session_rx.saturating_add(drx);
            self.session_tx = self.session_tx.saturating_add(dtx);
            let down = (drx as f64 / elapsed) as u64;
            let up = (dtx as f64 / elapsed) as u64;
            self.prev_rx = rx;
            self.prev_tx = tx;
            (down, up)
        }
    }
}

fn push_hist(q: &mut VecDeque<f32>, val: f32) {
    if q.len() >= 30 {
        q.pop_front();
    }
    q.push_back(val);
}

fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn sample_memory() -> (f32, f32, f32) {
    unsafe {
        let mut st = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut st).is_ok() {
            let total_gb = st.ullTotalPhys as f32 / (1024.0 * 1024.0 * 1024.0);
            let avail_gb = st.ullAvailPhys as f32 / (1024.0 * 1024.0 * 1024.0);
            return (
                st.dwMemoryLoad as f32,
                (total_gb - avail_gb).max(0.0),
                total_gb,
            );
        }
    }
    (0.0, 0.0, 0.0)
}

fn sample_battery() -> (Option<u8>, bool, bool, bool, Option<u32>) {
    unsafe {
        let mut st = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut st).is_ok() {
            let energy_saver = st.SystemStatusFlag == 1;
            let ac_online = st.ACLineStatus == 1;
            let life_secs = (st.BatteryLifeTime != u32::MAX && st.BatteryLifeTime > 0)
                .then_some(st.BatteryLifeTime);
            if st.BatteryFlag == 128 || st.BatteryLifePercent == 255 {
                return (None, false, energy_saver, ac_online, None);
            }
            return (
                Some(st.BatteryLifePercent.min(100)),
                (st.BatteryFlag & 8) != 0,
                energy_saver,
                ac_online,
                life_secs,
            );
        }
    }
    (None, false, false, false, None)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyboardLayoutEntry {
    pub hkl: isize,
    pub code: String,
    pub name: String,
    pub active: bool,
}

pub fn keyboard_layout_code_name(lang_id: u16) -> (&'static str, &'static str) {
    match lang_id & 0x3FF {
        0x09 => ("ENG", "English"),
        0x1F => ("TUR", "Türkçe"),
        0x07 => ("DEU", "Deutsch"),
        0x0A => ("ESP", "Español"),
        0x0C => ("FRA", "Français"),
        0x10 => ("ITA", "Italiano"),
        0x11 => ("JPN", "日本語"),
        0x12 => ("KOR", "한국어"),
        0x13 => ("NLD", "Nederlands"),
        0x15 => ("POL", "Polski"),
        0x16 => ("POR", "Português"),
        0x19 => ("RUS", "Русский"),
        0x22 => ("UKR", "Українська"),
        0x04 => ("ZHO", "中文"),
        0x01 => ("ARA", "العربية"),
        0x08 => ("ELL", "Ελληνικά"),
        0x0D => ("HEB", "עברית"),
        0x1D => ("SWE", "Svenska"),
        0x05 => ("CES", "Čeština"),
        0x0E => ("HUN", "Magyar"),
        0x18 => ("RON", "Română"),
        _ => ("KBD", "Keyboard"),
    }
}

pub fn keyboard_layout_name_for_code(code: &str) -> &'static str {
    match code {
        "ENG" => "English",
        "TUR" => "Türkçe",
        "DEU" => "Deutsch",
        "ESP" => "Español",
        "FRA" => "Français",
        "ITA" => "Italiano",
        "JPN" => "日本語",
        "KOR" => "한국어",
        "NLD" => "Nederlands",
        "POL" => "Polski",
        "POR" => "Português",
        "RUS" => "Русский",
        "UKR" => "Українська",
        "ZHO" => "中文",
        "ARA" => "العربية",
        "ELL" => "Ελληνικά",
        "HEB" => "עברית",
        "SWE" => "Svenska",
        "CES" => "Čeština",
        "HUN" => "Magyar",
        "RON" => "Română",
        _ => "Keyboard",
    }
}

unsafe fn active_foreground_hkl() -> HKL {
    let fg = GetForegroundWindow();
    let tid = if !fg.0.is_null() {
        GetWindowThreadProcessId(fg, None)
    } else {
        0
    };
    GetKeyboardLayout(tid)
}

pub fn sample_keyboard_layout() -> String {
    unsafe {
        let hkl = active_foreground_hkl();
        let lang_id = ((hkl.0 as usize) & 0xFFFF) as u16;
        keyboard_layout_code_name(lang_id).0.to_string()
    }
}

pub fn list_keyboard_layouts() -> Vec<KeyboardLayoutEntry> {
    unsafe {
        let active_hkl = active_foreground_hkl().0 as isize;
        let mut buf = [HKL::default(); 16];
        let count = (GetKeyboardLayoutList(Some(&mut buf)) as usize).min(buf.len());
        let mut out = Vec::new();
        for h in buf.into_iter().take(count) {
            let raw = h.0 as isize;
            if raw == 0 || out.iter().any(|e: &KeyboardLayoutEntry| e.hkl == raw) {
                continue;
            }
            let lang_id = ((raw as usize) & 0xFFFF) as u16;
            let (code, name) = keyboard_layout_code_name(lang_id);
            out.push(KeyboardLayoutEntry {
                hkl: raw,
                code: code.to_string(),
                name: name.to_string(),
                active: raw == active_hkl,
            });
        }
        if !out.is_empty() && !out.iter().any(|e| e.active) {
            out[0].active = true;
        }
        out
    }
}

pub fn switch_keyboard_layout(target_hwnd: Option<usize>, target_hkl: Option<isize>, next: bool) {
    let layouts = list_keyboard_layouts();
    if layouts.is_empty() {
        return;
    }
    let chosen_hkl = if let Some(h) = target_hkl {
        h
    } else {
        let cur_idx = layouts.iter().position(|e| e.active).unwrap_or(0);
        let len = layouts.len();
        let next_idx = if next {
            (cur_idx + 1) % len
        } else {
            (cur_idx + len - 1) % len
        };
        layouts[next_idx].hkl
    };
    unsafe {
        let hwnd = match target_hwnd {
            Some(raw) if raw != 0 => HWND(raw as *mut c_void),
            _ => GetForegroundWindow(),
        };
        if !hwnd.0.is_null() {
            let _ = PostMessageW(
                hwnd,
                WM_INPUTLANGCHANGEREQUEST,
                WPARAM(0),
                LPARAM(chosen_hkl),
            );
        }
    }
}

pub fn sample_drives() -> Vec<StorageDriveInfo> {
    let mut drives = Vec::new();
    unsafe {
        let mut buf = [0u16; 256];
        let len = GetLogicalDriveStringsW(Some(&mut buf)) as usize;
        let mut i = 0;
        while i < len {
            let end = buf[i..len].iter().position(|&c| c == 0).unwrap_or(0);
            if end == 0 {
                break;
            }
            let root = &buf[i..i + end + 1];
            let letter = String::from_utf16_lossy(&buf[i..i + end])
                .trim_end_matches('\\')
                .to_string();
            let mut free_avail = 0u64;
            let mut total = 0u64;
            let mut free_total = 0u64;
            if GetDiskFreeSpaceExW(
                PCWSTR(root.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total),
                Some(&mut free_total),
            )
            .is_ok()
                && total > 0
            {
                let gb = 1024.0 * 1024.0 * 1024.0;
                let total_gb = total as f64 / gb;
                let free_gb = free_avail as f64 / gb;
                let used_pct = (((total - free_avail) as f64 / total as f64) * 100.0) as f32;
                drives.push(StorageDriveInfo {
                    letter,
                    free_gb,
                    total_gb,
                    used_percent: used_pct,
                    ..Default::default()
                });
            }
            i += end + 1;
        }
    }
    drives
}

pub fn format_net_speed(bps: u64) -> String {
    if bps >= 1024 * 1024 * 1024 {
        format!("{:.1} GB/s", bps as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bps >= 1024 * 1024 {
        format!("{:.1} MB/s", bps as f64 / (1024.0 * 1024.0))
    } else if bps >= 1024 {
        format!("{:.0} KB/s", bps as f64 / 1024.0)
    } else {
        format!("{bps} B/s")
    }
}

pub fn format_net_speed_compact(bps: u64) -> String {
    if bps >= 1024 * 1024 * 1024 {
        format!("{:.1}G", bps as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bps >= 10 * 1024 * 1024 {
        format!("{:.0}M", bps as f64 / (1024.0 * 1024.0))
    } else if bps >= 1024 * 1024 {
        format!("{:.1}M", bps as f64 / (1024.0 * 1024.0))
    } else if bps >= 1024 {
        format!("{:.0}K", bps as f64 / 1024.0)
    } else {
        "0K".into()
    }
}

pub fn format_bytes_total(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

type NvmlInitFn = unsafe extern "C" fn() -> i32;
type NvmlShutdownFn = unsafe extern "C" fn() -> i32;
type NvmlGetHandleFn = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type NvmlGetUtilFn = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;
type NvmlGetTempFn = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;

struct NvmlReader {
    device: *mut c_void,
    get_util: NvmlGetUtilFn,
    get_temp: NvmlGetTempFn,
    shutdown: NvmlShutdownFn,
}

unsafe impl Send for NvmlReader {}

impl NvmlReader {
    fn try_load() -> Option<Self> {
        unsafe {
            let hmod = LoadLibraryW(w!("nvml.dll")).ok()?;
            let init: NvmlInitFn =
                std::mem::transmute(GetProcAddress(hmod, windows::core::s!("nvmlInit_v2"))?);
            let shutdown: NvmlShutdownFn =
                std::mem::transmute(GetProcAddress(hmod, windows::core::s!("nvmlShutdown"))?);
            let get_handle: NvmlGetHandleFn = std::mem::transmute(GetProcAddress(
                hmod,
                windows::core::s!("nvmlDeviceGetHandleByIndex_v2"),
            )?);
            let get_util: NvmlGetUtilFn = std::mem::transmute(GetProcAddress(
                hmod,
                windows::core::s!("nvmlDeviceGetUtilizationRates"),
            )?);
            let get_temp: NvmlGetTempFn = std::mem::transmute(GetProcAddress(
                hmod,
                windows::core::s!("nvmlDeviceGetTemperature"),
            )?);
            if init() != 0 {
                return None;
            }
            let mut dev = std::ptr::null_mut();
            if get_handle(0, &mut dev) != 0 || dev.is_null() {
                let _ = shutdown();
                return None;
            }
            Some(Self {
                device: dev,
                get_util,
                get_temp,
                shutdown,
            })
        }
    }

    fn sample(&self) -> Option<(f32, f32)> {
        unsafe {
            let mut util = NvmlUtilization { gpu: 0, memory: 0 };
            if (self.get_util)(self.device, &mut util) != 0 {
                return None;
            }
            let mut temp = 0u32;
            let _ = (self.get_temp)(self.device, 0, &mut temp);
            Some((util.gpu as f32, temp as f32))
        }
    }
}

impl Drop for NvmlReader {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.shutdown)();
        }
    }
}

struct PdhGpuReader {
    query: isize,
    counter: isize,
}

unsafe impl Send for PdhGpuReader {}

impl PdhGpuReader {
    fn try_load() -> Option<Self> {
        use windows::Win32::System::Performance::{
            PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhOpenQueryW,
        };
        unsafe {
            let mut query = Default::default();
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            let mut counter = Default::default();
            if PdhAddEnglishCounterW(
                query,
                w!(r"\GPU Engine(*engtype_3D)\Utilization Percentage"),
                0,
                &mut counter,
            ) != 0
            {
                let _ = PdhCloseQuery(query);
                return None;
            }
            let _ = PdhCollectQueryData(query);
            Some(Self { query, counter })
        }
    }

    fn sample(&self) -> Option<f32> {
        use windows::Win32::System::Performance::{
            PdhCollectQueryData, PdhGetFormattedCounterArrayW, PDH_FMT_COUNTERVALUE_ITEM_W,
            PDH_FMT_DOUBLE, PDH_MORE_DATA,
        };
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let mut buf_sz = 0u32;
            let mut count = 0u32;
            let st = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_sz,
                &mut count,
                None,
            );
            if st != PDH_MORE_DATA || buf_sz == 0 || count == 0 {
                return Some(0.0);
            }
            let elem_sz = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let cap = (buf_sz as usize / elem_sz) + 1;
            let mut items = Vec::<PDH_FMT_COUNTERVALUE_ITEM_W>::with_capacity(cap);
            let st2 = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_sz,
                &mut count,
                Some(items.as_mut_ptr()),
            );
            if st2 != 0 {
                return None;
            }
            items.set_len(count as usize);
            let mut total = 0.0f64;
            for item in &items {
                if item.FmtValue.CStatus == 0 {
                    total += item.FmtValue.Anonymous.doubleValue.max(0.0);
                }
            }
            Some((total as f32).clamp(0.0, 100.0))
        }
    }
}

impl Drop for PdhGpuReader {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Performance::PdhCloseQuery(self.query);
        }
    }
}
