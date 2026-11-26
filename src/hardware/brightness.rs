use std::ffi::c_void;
use windows::core::{s, w};
use windows::Win32::Foundation::{BOOL, HANDLE, POINT};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, HMONITOR, MONITOR_DEFAULTTOPRIMARY};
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

pub struct BrightnessController {
    cached_percent: u32,
}

impl Default for BrightnessController {
    fn default() -> Self {
        Self::new()
    }
}

impl BrightnessController {
    pub fn new() -> Self {
        let initial = Self::read_ddc_brightness().unwrap_or(80);
        Self {
            cached_percent: initial,
        }
    }

    pub fn current(&self) -> u32 {
        self.cached_percent
    }

    pub fn set(&mut self, percent: u32) -> u32 {
        let clamped = percent.clamp(5, 100);
        self.cached_percent = clamped;
        let _ = Self::write_ddc_brightness(clamped);
        clamped
    }

    pub fn adjust(&mut self, delta: i32) -> u32 {
        let next = (self.cached_percent as i32 + delta).clamp(5, 100) as u32;
        self.set(next)
    }

    fn read_ddc_brightness() -> Option<u32> {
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

            let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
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
            let (mut min_b, mut cur_b, mut max_b) = (0u32, 0u32, 100u32);
            let ok = get_b(mons[0].handle, &mut min_b, &mut cur_b, &mut max_b).as_bool();
            let _ = destroy_phys(count, mons.as_ptr());
            if ok && max_b > min_b {
                Some(((cur_b.saturating_sub(min_b)) * 100) / (max_b - min_b))
            } else {
                None
            }
        }
    }

    fn write_ddc_brightness(percent: u32) -> Option<()> {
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

            let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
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
}
