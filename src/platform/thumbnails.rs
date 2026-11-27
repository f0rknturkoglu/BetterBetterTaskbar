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

/// Optional Muelle/MyDockFinder-style 200ms Genie minimize animation using a live
/// click-through DWM thumbnail overlay that shrinks from the window rect into the dock slot.
pub fn animate_genie_minimize(source_hwnd_raw: usize, target_slot_screen_rect: RectF) {
    if source_hwnd_raw == 0 || target_slot_screen_rect.width < 4.0 {
        return;
    }
    #[cfg(windows)]
    std::thread::Builder::new()
        .name("bt-genie-anim".into())
        .spawn(move || unsafe {
            use windows::core::w;
            use windows::Win32::System::LibraryLoader::GetModuleHandleW;
            use windows::Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, GetWindowRect, RegisterClassW, ShowWindow,
                CS_HREDRAW, CS_VREDRAW, SW_MINIMIZE, SW_SHOWNOACTIVATE, WNDCLASSW, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            };

            let src = HWND(source_hwnd_raw as *mut core::ffi::c_void);
            let mut src_rc = RECT::default();
            if GetWindowRect(src, &mut src_rc).is_err() {
                let _ = ShowWindow(src, SW_MINIMIZE);
                return;
            }
            let start_rect = RectF::new(
                src_rc.left as f32,
                src_rc.top as f32,
                (src_rc.right - src_rc.left).max(40) as f32,
                (src_rc.bottom - src_rc.top).max(40) as f32,
            );

            unsafe extern "system" fn genie_overlay_wndproc(
                hwnd: windows::Win32::Foundation::HWND,
                msg: u32,
                wparam: windows::Win32::Foundation::WPARAM,
                lparam: windows::Win32::Foundation::LPARAM,
            ) -> windows::Win32::Foundation::LRESULT {
                unsafe {
                    windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(
                        hwnd, msg, wparam, lparam,
                    )
                }
            }

            let cls_name = w!("BBTaskbar_GenieOverlay");
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(genie_overlay_wndproc),
                hInstance: hinst.into(),
                lpszClassName: cls_name,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let min_x = start_rect.x.min(target_slot_screen_rect.x);
            let min_y = start_rect.y.min(target_slot_screen_rect.y);
            let max_r = start_rect.right().max(target_slot_screen_rect.right());
            let max_b = start_rect.bottom().max(target_slot_screen_rect.bottom());
            let ok = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE,
                cls_name,
                w!(""),
                WS_POPUP,
                min_x as i32,
                min_y as i32,
                (max_r - min_x).max(64.0) as i32,
                (max_b - min_y).max(64.0) as i32,
                None,
                None,
                hinst,
                None,
            );
            let Ok(overlay) = ok else {
                let _ = ShowWindow(src, SW_MINIMIZE);
                return;
            };
            let _ = ShowWindow(overlay, SW_SHOWNOACTIVATE);
            let thumb = LiveThumbnail::register(overlay, src);
            let _ = ShowWindow(src, SW_MINIMIZE);

            if let Some(t) = thumb {
                let steps = 12u32;
                for s in 0..=steps {
                    let frac = s as f32 / steps as f32;
                    let ease = 1.0 - (1.0 - frac).powi(3);
                    let cur = RectF::new(
                        (start_rect.x - min_x) * (1.0 - ease)
                            + (target_slot_screen_rect.x - min_x) * ease,
                        (start_rect.y - min_y) * (1.0 - ease)
                            + (target_slot_screen_rect.y - min_y) * ease,
                        start_rect.width * (1.0 - ease) + target_slot_screen_rect.width * ease,
                        start_rect.height * (1.0 - ease) + target_slot_screen_rect.height * ease,
                    );
                    let op = ((1.0 - frac * 0.72) * 255.0).round() as u8;
                    t.update(cur, op, true);
                    std::thread::sleep(std::time::Duration::from_millis(14));
                }
            }
            let _ = DestroyWindow(overlay);
        })
        .ok();
}
