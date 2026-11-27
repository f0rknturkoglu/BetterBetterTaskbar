use crate::layout::RectF;

#[derive(Debug, Clone)]
pub struct MonitorInfoData {
    pub index: usize,
    pub device_name: String,
    pub is_primary: bool,
    pub bounds: RectF,
    pub work_area: RectF,
    pub dpi: u32,
}

/// Optional DPI override for documentation screenshots: `BBTASKBAR_SCALE_OVERRIDE=1.4`
/// makes every BBTaskbar surface render as if the monitors ran at 140% scaling, so a
/// 100% display can produce genuinely high-resolution captures. Unset = real DPI.
pub fn dpi_override() -> Option<u32> {
    static OVERRIDE: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *OVERRIDE.get_or_init(|| {
        let v: f32 = std::env::var("BBTASKBAR_SCALE_OVERRIDE")
            .ok()?
            .trim()
            .parse()
            .ok()?;
        (1.0..=3.0).contains(&v).then(|| (v * 96.0).round() as u32)
    })
}

impl MonitorInfoData {
    pub fn scale_factor(&self) -> f32 {
        (self.dpi as f32 / 96.0).max(1.0)
    }

    pub fn dip_bounds(&self) -> RectF {
        let s = self.scale_factor();
        RectF::new(
            self.bounds.x / s,
            self.bounds.y / s,
            self.bounds.width / s,
            self.bounds.height / s,
        )
    }
}

pub fn enumerate_monitors() -> Vec<MonitorInfoData> {
    let mut list = Vec::new();
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
        use windows::Win32::Graphics::Gdi::{
            EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
        };
        use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

        unsafe extern "system" fn enum_proc(
            hmon: HMONITOR,
            _: HDC,
            _: *mut RECT,
            lparam: LPARAM,
        ) -> BOOL {
            let out = &mut *(lparam.0 as *mut Vec<MonitorInfoData>);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(hmon, &mut info as *mut MONITORINFOEXW as *mut _).as_bool() {
                let rc = info.monitorInfo.rcMonitor;
                let wk = info.monitorInfo.rcWork;
                let mut dpi_x = 96u32;
                let mut dpi_y = 96u32;
                let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
                if let Some(d) = dpi_override() {
                    dpi_x = d;
                }
                let name_end = info
                    .szDevice
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.szDevice.len());
                let device_name = String::from_utf16_lossy(&info.szDevice[..name_end]);
                let is_primary = (info.monitorInfo.dwFlags & 1) != 0; // MONITORINFOF_PRIMARY
                out.push(MonitorInfoData {
                    index: out.len(),
                    device_name,
                    is_primary,
                    bounds: RectF::new(
                        rc.left as f32,
                        rc.top as f32,
                        (rc.right - rc.left) as f32,
                        (rc.bottom - rc.top) as f32,
                    ),
                    work_area: RectF::new(
                        wk.left as f32,
                        wk.top as f32,
                        (wk.right - wk.left) as f32,
                        (wk.bottom - wk.top) as f32,
                    ),
                    dpi: dpi_x.max(96),
                });
            }
            BOOL(1)
        }

        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_proc),
            LPARAM(&mut list as *mut Vec<MonitorInfoData> as isize),
        );
    }

    if list.is_empty() {
        list.push(MonitorInfoData {
            index: 0,
            device_name: "\\\\.\\DISPLAY1".to_string(),
            is_primary: true,
            bounds: RectF::new(0.0, 0.0, 1920.0, 1080.0),
            work_area: RectF::new(0.0, 0.0, 1920.0, 1032.0),
            dpi: 96,
        });
    }
    list
}

pub fn monitor_with_cursor(monitors: &[MonitorInfoData]) -> usize {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            for (i, m) in monitors.iter().enumerate() {
                if m.bounds.contains(pt.x as f32, pt.y as f32) {
                    return i;
                }
            }
        }
    }
    0
}

pub fn monitor_with_focused_window(monitors: &[MonitorInfoData]) -> usize {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect};
        let fg = GetForegroundWindow();
        if !fg.0.is_null() {
            let mut rc = RECT::default();
            if GetWindowRect(fg, &mut rc).is_ok() {
                let cx = ((rc.left + rc.right) / 2) as f32;
                let cy = ((rc.top + rc.bottom) / 2) as f32;
                for (i, m) in monitors.iter().enumerate() {
                    if m.bounds.contains(cx, cy) {
                        return i;
                    }
                }
            }
        }
    }
    0
}

/// Detects exclusive DirectX or borderless fullscreen apps, ignoring desktop/shell/our own windows.
pub fn is_fullscreen_app_running(own_pid: u32) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        };
        use windows::Win32::UI::Shell::{
            SHQueryUserNotificationState, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            GetClassNameW, GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowRect,
            GetWindowThreadProcessId,
        };

        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_BUSY {
                return true;
            }
        }

        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == GetShellWindow() || fg == GetDesktopWindow() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == own_pid {
            return false;
        }
        let mut cls = [0u16; 64];
        let len = GetClassNameW(fg, &mut cls);
        if len > 0 {
            let cname = String::from_utf16_lossy(&cls[..len as usize]);
            if matches!(
                cname.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return false;
            }
        }

        let mut win_rc = RECT::default();
        if GetWindowRect(fg, &mut win_rc).is_err() {
            return false;
        }
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let mr = mi.rcMonitor;
            return win_rc.left <= mr.left
                && win_rc.top <= mr.top
                && win_rc.right >= mr.right
                && win_rc.bottom >= mr.bottom;
        }
    }
    #[cfg(not(windows))]
    let _ = own_pid;
    false
}
