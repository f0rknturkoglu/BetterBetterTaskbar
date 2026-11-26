use crate::layout::RectF;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};

pub struct LiveThumbnail {
    handle: isize,
}

impl LiveThumbnail {
    pub fn register(dest_hwnd: HWND, source_hwnd: HWND) -> Option<Self> {
        unsafe {
            match DwmRegisterThumbnail(dest_hwnd, source_hwnd) {
                Ok(h) if h != 0 => Some(Self { handle: h }),
                _ => None,
            }
        }
    }

    pub fn source_size(&self) -> Option<(i32, i32)> {
        unsafe {
            DwmQueryThumbnailSourceSize(self.handle)
                .ok()
                .map(|sz| (sz.cx, sz.cy))
        }
    }

    pub fn update(&self, dest: RectF, opacity: u8, visible: bool) {
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION
                | DWM_TNP_VISIBLE
                | DWM_TNP_OPACITY
                | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT {
                left: dest.x.round() as i32,
                top: dest.y.round() as i32,
                right: dest.right().round() as i32,
                bottom: dest.bottom().round() as i32,
            },
            opacity,
            fVisible: visible.into(),
            fSourceClientAreaOnly: false.into(),
            ..Default::default()
        };
        unsafe {
            let _ = DwmUpdateThumbnailProperties(self.handle, &props);
        }
    }
}

impl Drop for LiveThumbnail {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(self.handle);
            }
            self.handle = 0;
        }
    }
}
