use crate::config::{AppSettings, SurfaceKind};
use crate::layout::RectF;
use crate::media::MediaSessionInfo;
use crate::platform::backdrop::{apply_window_backdrop, BackdropKind, CornerKind};
use crate::platform::monitors::MonitorInfoData;
use crate::render::engine::{
    d2d_color, d2d_rect, rgba_to_premul_bgra, RenderContext, TextAlign, TextWeight, WindowTarget,
};
use crate::render::primitives::draw_flyout_surface;
use crate::theme::ThemeTokens;
use crate::ui::window_base::{
    compute_flyout_rect, create_popup_window, draw_text, hide_window, register_class,
};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, ValidateRect, PAINTSTRUCT};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetWindowLongPtrW, KillTimer, SetTimer, SetWindowLongPtrW, CREATESTRUCTW,
    GWLP_USERDATA, WM_NCCREATE, WM_PAINT, WM_TIMER,
};

const NEXTUP_CLASS: &str = "BBTaskbar_NextUp";
const TIMER_HIDE: usize = 1;

struct NextUpState {
    track: Option<MediaSessionInfo>,
    tokens: ThemeTokens,
    settings: AppSettings,
    target: Option<WindowTarget>,
    ctx: RenderContext,
    header_label: String,
    hide_at: Option<Instant>,
}

pub struct NextUpFlyoutWindow {
    hwnd: HWND,
    state: Box<NextUpState>,
}

impl NextUpFlyoutWindow {
    pub fn new(settings: &AppSettings, tokens: &ThemeTokens, header_label: &str) -> Option<Self> {
        register_class(NEXTUP_CLASS, Some(wnd_proc));
        let ctx = RenderContext::new().ok()?;
        let mut state = Box::new(NextUpState {
            track: None,
            tokens: tokens.clone(),
            settings: settings.clone(),
            target: None,
            ctx,
            header_label: header_label.to_string(),
            hide_at: None,
        });
        let ptr = (&mut *state as *mut NextUpState) as isize;
        let hwnd = create_popup_window(
            NEXTUP_CLASS,
            "BBTaskbar Next Up",
            RectF::new(-4000.0, -4000.0, 320.0, 74.0),
            true,
            false,
            ptr,
        )?;
        state.target = state.ctx.create_hwnd_target(hwnd, 320, 74);
        Some(Self { hwnd, state })
    }

    pub fn update_theme(
        &mut self,
        settings: &AppSettings,
        tokens: &ThemeTokens,
        header_label: &str,
    ) {
        self.state.settings = settings.clone();
        self.state.tokens = tokens.clone();
        self.state.header_label = header_label.to_string();
    }

    pub fn show_track(&mut self, track: &MediaSessionInfo, monitors: &[MonitorInfoData]) {
        if !self.state.settings.next_up_enabled || track.title.is_empty() {
            return;
        }
        let mon = monitors
            .get(self.state.settings.flyout_selected_monitor)
            .or_else(|| monitors.first())
            .cloned()
            .unwrap_or(MonitorInfoData {
                index: 0,
                device_name: String::new(),
                is_primary: true,
                bounds: RectF::new(0.0, 0.0, 1920.0, 1080.0),
                work_area: RectF::new(0.0, 0.0, 1920.0, 1032.0),
                dpi: 96,
            });

        let w = 340.0f32;
        let h = 76.0f32;
        let rect = compute_flyout_rect(self.state.settings.flyout_position, &mon, w, h, 16.0, None);
        self.state.track = Some(track.clone());
        self.state.hide_at = Some(
            Instant::now() + Duration::from_millis(self.state.settings.next_up_duration_ms as u64),
        );
        if let Some(ref mut t) = self.state.target {
            t.invalidate_bitmap("nextup_art");
            t.resize(w as u32, h as u32);
        }
        let backdrop = if self.state.settings.next_up_acrylic_enabled {
            BackdropKind::Acrylic
        } else {
            BackdropKind::Mica
        };
        apply_window_backdrop(
            self.hwnd,
            backdrop,
            self.state.tokens.is_dark,
            CornerKind::Round,
        );
        crate::ui::window_base::show_window_animated(self.hwnd, rect, false);
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(self.hwnd, None, false);
            SetTimer(self.hwnd, TIMER_HIDE, 150, None);
        }
    }

    pub fn hide(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_HIDE);
        }
        hide_window(self.hwnd);
    }
}

unsafe extern "system" fn wnd_proc(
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NextUpState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_TIMER if wparam.0 == TIMER_HIDE => {
            if let Some(deadline) = st.hide_at {
                if Instant::now() >= deadline {
                    let _ = KillTimer(hwnd, TIMER_HIDE);
                    crate::ui::window_base::hide_window_animated(hwnd);
                    st.hide_at = None;
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint_nextup(st);
            let _ = EndPaint(hwnd, &ps);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_nextup(st: &mut NextUpState) {
    let Some(ref mut target) = st.target else {
        return;
    };
    let Some(rt) = target.rt() else {
        return;
    };
    let sz = rt.GetSize();
    rt.BeginDraw();
    rt.Clear(Some(&d2d_color(crate::theme::ColorRgba::new(
        0.0, 0.0, 0.0, 0.0,
    ))));

    let (top, bot, border, bt, vis) = st
        .tokens
        .resolve_surface_colors(&st.settings, SurfaceKind::Menu);
    if vis {
        draw_flyout_surface(
            &rt,
            sz.width,
            sz.height,
            top,
            bot,
            border,
            bt,
            Some(st.tokens.sheen_color),
        );
    }

    if let Some(ref tr) = st.track {
        let art_rect = RectF::new(12.0, 12.0, 52.0, 52.0);
        if let Some((w, h, ref rgba)) = tr.thumbnail_rgba {
            let bgra = rgba_to_premul_bgra(rgba);
            if let Some(bmp) = target.upload_bgra_bitmap("nextup_art", w, h, &bgra) {
                rt.DrawBitmap(
                    &bmp,
                    Some(&d2d_rect(
                        art_rect.x,
                        art_rect.y,
                        art_rect.width,
                        art_rect.height,
                    )),
                    1.0,
                    windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        } else if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(st.tokens.widget_card), None) {
            let rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(art_rect.x, art_rect.y, art_rect.width, art_rect.height),
                radiusX: 8.0,
                radiusY: 8.0,
            };
            rt.FillRoundedRectangle(&rr, &br);
        }

        let font = st.tokens.interface_font.clone();
        draw_text(
            &mut st.ctx,
            &rt,
            &st.header_label,
            RectF::new(74.0, 10.0, sz.width - 86.0, 16.0),
            &font,
            10.5,
            TextWeight::Bold,
            TextAlign::Leading,
            st.tokens.accent,
        );
        draw_text(
            &mut st.ctx,
            &rt,
            &tr.title,
            RectF::new(74.0, 26.0, sz.width - 86.0, 22.0),
            &font,
            13.5,
            TextWeight::SemiBold,
            TextAlign::Leading,
            st.tokens.text_primary,
        );
        draw_text(
            &mut st.ctx,
            &rt,
            &tr.artist,
            RectF::new(74.0, 48.0, sz.width - 86.0, 18.0),
            &font,
            11.5,
            TextWeight::Normal,
            TextAlign::Leading,
            st.tokens.text_secondary,
        );
    }

    if rt.EndDraw(None, None).is_err() {
        if let Some(t) = st.target.as_mut() {
            t.release();
        }
    }
}
