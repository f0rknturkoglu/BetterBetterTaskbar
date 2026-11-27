use std::ffi::c_void;
use windows::core::{s, w};
use windows::Win32::Foundation::{BOOL, HANDLE, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, MonitorFromPoint, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

#[repr(C)]
#[derive(Clone, Copy)]
struct PhysicalMonitor {
    handle: HANDLE,
    description: [u16; 128],
}

type GetNumPhysFn = unsafe extern "system" fn(HMONITOR, *mut u32) -> BOOL;
type GetPhysFn = unsafe extern "system" fn(HMONITOR, u32, *mut PhysicalMonitor) -> BOOL;
type DestroyPhysFn = unsafe extern "system" fn(u32, *const PhysicalMonitor) -> BOOL;
type GetBrightFn = unsafe extern "system" fn(HANDLE, *mut u32, *mut u32, *mut u32) -> BOOL;
type SetBrightFn = unsafe extern "system" fn(HANDLE, u32) -> BOOL;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorBrightnessEntry {
    pub id: String,
    pub name: String,
    pub percent: u32,
    pub is_internal: bool,
    pub hmon_raw: usize,
}

pub struct BrightnessController {
    cached_percent: u32,
    monitors: Vec<MonitorBrightnessEntry>,
}

impl Default for BrightnessController {
    fn default() -> Self {
        Self::new()
    }
}

impl BrightnessController {
    pub fn new() -> Self {
        let mut monitors = Self::enumerate_ddc_monitors();
        let initial = monitors
            .first()
            .map(|m| m.percent)
            .or_else(Self::read_wmi_internal_brightness)
            .unwrap_or(80);
        if monitors.is_empty() {
            monitors.push(MonitorBrightnessEntry {
                id: "internal".into(),
                name: "Display".into(),
                percent: initial,
                is_internal: true,
                hmon_raw: 0,
            });
        }
        Self {
            cached_percent: initial,
            monitors,
        }
    }

    pub fn current(&self) -> u32 {
        self.cached_percent
    }

    pub fn monitors(&self) -> &[MonitorBrightnessEntry] {
        &self.monitors
    }

    pub fn set(&mut self, percent: u32) -> u32 {
        let clamped = percent.clamp(5, 100);
        self.cached_percent = clamped;
        for m in &mut self.monitors {
            m.percent = clamped;
        }
        let _ = Self::write_ddc_all_monitors(clamped);
        let _ = Self::write_wmi_internal_brightness(clamped);
        clamped
    }

    pub fn set_monitor(&mut self, id: &str, percent: u32) -> u32 {
        let clamped = percent.clamp(5, 100);
        if let Some(m) = self.monitors.iter_mut().find(|e| e.id == id) {
            m.percent = clamped;
            if m.hmon_raw != 0 {
                let hmon = HMONITOR(m.hmon_raw as *mut c_void);
                let _ = Self::write_ddc_hmonitor(hmon, clamped);
            } else {
                let _ = Self::write_wmi_internal_brightness(clamped);
            }
        }
        self.cached_percent = clamped;
        clamped
    }

    pub fn adjust(&mut self, delta: i32) -> u32 {
        let next = (self.cached_percent as i32 + delta).clamp(5, 100) as u32;
        self.set(next)
    }

    fn enumerate_ddc_monitors() -> Vec<MonitorBrightnessEntry> {
        let mut out = Vec::new();
        unsafe {
            let Ok(hmod) = LoadLibraryW(w!("dxva2.dll")) else {
                return out;
            };
            let (Some(p_num), Some(p_phys), Some(p_dest), Some(p_get)) = (
                GetProcAddress(hmod, s!("GetNumberOfPhysicalMonitorsFromHMONITOR")),
                GetProcAddress(hmod, s!("GetPhysicalMonitorsFromHMONITOR")),
                GetProcAddress(hmod, s!("DestroyPhysicalMonitors")),
                GetProcAddress(hmod, s!("GetMonitorBrightness")),
            ) else {
                return out;
            };
            let get_num: GetNumPhysFn = std::mem::transmute(p_num);
            let get_phys: GetPhysFn = std::mem::transmute(p_phys);
            let destroy_phys: DestroyPhysFn = std::mem::transmute(p_dest);
            let get_b: GetBrightFn = std::mem::transmute(p_get);

            let mut hmons: Vec<HMONITOR> = Vec::new();
            unsafe extern "system" fn enum_cb(
                hmon: HMONITOR,
                _hdc: HDC,
                _rc: *mut RECT,
                data: LPARAM,
            ) -> BOOL {
                let vec = &mut *(data.0 as *mut Vec<HMONITOR>);
                vec.push(hmon);
                BOOL(1)
            }
            let _ = EnumDisplayMonitors(
                None,
                None,
                Some(enum_cb),
                LPARAM(&mut hmons as *mut Vec<HMONITOR> as isize),
            );
            if hmons.is_empty() {
                hmons.push(MonitorFromPoint(
                    POINT { x: 0, y: 0 },
                    MONITOR_DEFAULTTOPRIMARY,
                ));
            }

            for (idx, &hmon) in hmons.iter().enumerate() {
                let mut count = 0u32;
                if !get_num(hmon, &mut count).as_bool() || count == 0 {
                    continue;
                }
                let mut mons = vec![
                    PhysicalMonitor {
                        handle: HANDLE::default(),
                        description: [0u16; 128],
                    };
                    count as usize
                ];
                if !get_phys(hmon, count, mons.as_mut_ptr()).as_bool() {
                    continue;
                }
                let (mut min_b, mut cur_b, mut max_b) = (0u32, 0u32, 100u32);
                if get_b(mons[0].handle, &mut min_b, &mut cur_b, &mut max_b).as_bool()
                    && max_b > min_b
                {
                    let len = mons[0]
                        .description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(128);
                    let desc = String::from_utf16_lossy(&mons[0].description[..len])
                        .trim()
                        .to_string();
                    let pct = ((cur_b.saturating_sub(min_b)) * 100) / (max_b - min_b);
                    out.push(MonitorBrightnessEntry {
                        id: format!("ddc:{idx}"),
                        name: if desc.is_empty() {
                            format!("Monitor {}", idx + 1)
                        } else {
                            desc
                        },
                        percent: pct.clamp(5, 100),
                        is_internal: false,
                        hmon_raw: hmon.0 as usize,
                    });
                }
                let _ = destroy_phys(count, mons.as_ptr());
            }
        }
        out
    }

    fn write_ddc_all_monitors(percent: u32) -> Option<()> {
        let hmons: Vec<HMONITOR> = unsafe {
            let mut v: Vec<HMONITOR> = Vec::new();
            unsafe extern "system" fn cb(
                hmon: HMONITOR,
                _hdc: HDC,
                _rc: *mut RECT,
                data: LPARAM,
            ) -> BOOL {
                let vec = &mut *(data.0 as *mut Vec<HMONITOR>);
                vec.push(hmon);
                BOOL(1)
            }
            let _ = EnumDisplayMonitors(
                None,
                None,
                Some(cb),
                LPARAM(&mut v as *mut Vec<HMONITOR> as isize),
            );
            v
        };
        if hmons.is_empty() {
            let primary =
                unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
            return Self::write_ddc_hmonitor(primary, percent);
        }
        let mut any = false;
        for hmon in hmons {
            if Self::write_ddc_hmonitor(hmon, percent).is_some() {
                any = true;
            }
        }
        any.then_some(())
    }

    fn write_ddc_hmonitor(hmon: HMONITOR, percent: u32) -> Option<()> {
        unsafe {
            let hmod = LoadLibraryW(w!("dxva2.dll")).ok()?;
            let get_num: GetNumPhysFn = std::mem::transmute(GetProcAddress(
                hmod,
                s!("GetNumberOfPhysicalMonitorsFromHMONITOR"),
            )?);
            let get_phys: GetPhysFn =
                std::mem::transmute(GetProcAddress(hmod, s!("GetPhysicalMonitorsFromHMONITOR"))?);
            let destroy_phys: DestroyPhysFn =
                std::mem::transmute(GetProcAddress(hmod, s!("DestroyPhysicalMonitors"))?);
            let get_b: GetBrightFn =
                std::mem::transmute(GetProcAddress(hmod, s!("GetMonitorBrightness"))?);
            let set_b: SetBrightFn =
                std::mem::transmute(GetProcAddress(hmod, s!("SetMonitorBrightness"))?);

            let mut count = 0u32;
            if !get_num(hmon, &mut count).as_bool() || count == 0 {
                return None;
            }
            let mut mons = vec![
                PhysicalMonitor {
                    handle: HANDLE::default(),
                    description: [0u16; 128],
                };
                count as usize
            ];
            if !get_phys(hmon, count, mons.as_mut_ptr()).as_bool() {
                return None;
            }
            for m in &mons {
                let (mut min_b, mut cur_b, mut max_b) = (0u32, 0u32, 100u32);
                if get_b(m.handle, &mut min_b, &mut cur_b, &mut max_b).as_bool() && max_b > min_b {
                    let target = min_b + ((max_b - min_b) * percent) / 100;
                    let _ = set_b(m.handle, target);
                }
            }
            let _ = destroy_phys(count, mons.as_ptr());
            let _ = std::ptr::null::<c_void>();
            Some(())
        }
    }

    fn read_wmi_internal_brightness() -> Option<u32> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use std::process::Command;
            let out = Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty CurrentBrightness)",
                ])
                .creation_flags(0x0800_0000)
                .output()
                .ok()?;
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            s.parse::<u32>().ok().map(|v| v.clamp(5, 100))
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    fn write_wmi_internal_brightness(percent: u32) -> Option<()> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use std::process::Command;
            let p = percent.clamp(5, 100);
            let cmd = format!(
                "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction SilentlyContinue | Select-Object -First 1) | Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{Timeout=0;Brightness={p}}} | Out-Null"
            );
            std::thread::Builder::new()
                .name("bt-wmi-bright".into())
                .spawn(move || {
                    let _ = Command::new("powershell")
                        .args([
                            "-NoProfile",
                            "-NonInteractive",
                            "-WindowStyle",
                            "Hidden",
                            "-Command",
                            &cmd,
                        ])
                        .creation_flags(0x0800_0000)
                        .output();
                })
                .ok();
            Some(())
        }
        #[cfg(not(windows))]
        {
            let _ = percent;
            None
        }
    }
}
