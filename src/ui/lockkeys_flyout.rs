use crate::config::{AppSettings, LockKeysMonitorPref, SurfaceKind};
use crate::layout::RectF;
use crate::platform::backdrop::{apply_window_backdrop, BackdropKind, CornerKind};
use crate::platform::monitors::{
    monitor_with_cursor, monitor_with_focused_window, MonitorInfoData,
};
use crate::render::animation::TweenScalar;
use crate::render::engine::{
    d2d_color, d2d_rect, RenderContext, TextAlign, TextWeight, WindowTarget,
};
use crate::render::primitives::{draw_flyout_surface, draw_glyph, GlyphKind};
use crate::theme::ThemeTokens;
use crate::ui::window_base::{compute_flyout_rect, create_popup_window, draw_text, register_class};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ValidateRect, PAINTSTRUCT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CAPITAL, VK_INSERT, VK_NUMLOCK, VK_SCROLL};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetWindowLongPtrW, KillTimer, SetTimer, SetWindowLongPtrW, CREATESTRUCTW,
    GWLP_USERDATA, WM_NCCREATE, WM_PAINT, WM_TIMER,
};

const LOCK_CLASS: &str = "BBTaskbar_LockKeys";
const TIMER_TICK: usize = 1;

struct LockKeysState {
    label: String,
    is_on: bool,
    indicator_anim: TweenScalar,
    tokens: ThemeTokens,
    settings: AppSettings,
    target: Option<WindowTarget>,
    ctx: RenderContext,
    hide_at: Option<Instant>,
    last_tick: Instant,
    /// Showing a general notice (timer finished, ...) instead of a lock key.
    notice: bool,
}

pub struct LockKeysFlyoutWindow {
    hwnd: HWND,
    state: Box<LockKeysState>,
}

impl LockKeysFlyoutWindow {
    pub fn new(settings: &AppSettings, tokens: &ThemeTokens) -> Option<Self> {
        register_class(LOCK_CLASS, Some(wnd_proc));
        let ctx = RenderContext::new().ok()?;
        let mut state = Box::new(LockKeysState {
            label: "Caps Lock".into(),
            is_on: false,
            indicator_anim: TweenScalar::new(0.0),
            tokens: tokens.clone(),
            settings: settings.clone(),
            target: None,
            ctx,
            hide_at: None,
            last_tick: Instant::now(),
            notice: false,
        });
        let ptr = (&mut *state as *mut LockKeysState) as isize;
        let hwnd = create_popup_window(
            LOCK_CLASS,
            "BBTaskbar Lock Keys",
            RectF::new(-4000.0, -4000.0, 180.0, 56.0),
            true,
            false,
            ptr,
        )?;
        state.target = state.ctx.create_hwnd_target(hwnd, 180, 56);
        Some(Self { hwnd, state })
    }

    pub fn update_theme(&mut self, settings: &AppSettings, tokens: &ThemeTokens) {
        self.state.settings = settings.clone();
        self.state.tokens = tokens.clone();
    }

    pub fn show_key(&mut self, vk: u16, is_on: bool, monitors: &[MonitorInfoData], label: &str) {
        if !self.state.settings.lock_keys_enabled {
            return;
        }
        let allowed = match vk {
            x if x == VK_CAPITAL.0 => self.state.settings.lock_keys_caps_enabled,
            x if x == VK_NUMLOCK.0 => self.state.settings.lock_keys_num_enabled,
            x if x == VK_SCROLL.0 => self.state.settings.lock_keys_scroll_enabled,
            x if x == VK_INSERT.0 => self.state.settings.lock_keys_insert_enabled,
            _ => false,
        };
        if !allowed {
            return;
        }
        self.state.notice = false;
        self.present(
            is_on,
            monitors,
            label,
            self.state.settings.lock_keys_duration_ms as u64,
        );
    }

    /// A short notice in the same pill (used when a timer finishes).
    pub fn show_notice(&mut self, monitors: &[MonitorInfoData], label: &str) {
        self.state.notice = true;
        self.present(true, monitors, label, 6000);
    }

    fn present(&mut self, is_on: bool, monitors: &[MonitorInfoData], label: &str, dur_ms: u64) {
        let mon_idx = match self.state.settings.lock_keys_monitor_pref {
            LockKeysMonitorPref::FocusedWindow => monitor_with_focused_window(monitors),
            LockKeysMonitorPref::Cursor => monitor_with_cursor(monitors),
            LockKeysMonitorPref::Default => self.state.settings.flyout_selected_monitor,
        };
        let mon = monitors
            .get(mon_idx)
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

        // One fixed size for every key and state: sizing from the label length made
        // "Caps Lock: ON" and "Caps Lock: OFF" (and every other key) different boxes.
        let w = 248.0;
        let h = 58.0;
        let rect = compute_flyout_rect(self.state.settings.flyout_position, &mon, w, h, 16.0, None);

        self.state.label = label.to_string();
        self.state.is_on = is_on;
        let target_val = if is_on { 1.0 } else { 0.0 };
        if self.state.settings.lock_keys_animated {
            self.state.indicator_anim.start(
                target_val,
                180,
                self.state.settings.flyout_animation_easing,
            );
        } else {
            self.state.indicator_anim.current = target_val;
            self.state.indicator_anim.active = false;
        }
        self.state.hide_at = Some(Instant::now() + Duration::from_millis(dur_ms));
        self.state.last_tick = Instant::now();

        if let Some(ref mut t) = self.state.target {
            t.resize(w as u32, h as u32);
        }
        let backdrop = if self.state.settings.lock_keys_acrylic_enabled {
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
            let _ = InvalidateRect(self.hwnd, None, false);
            SetTimer(self.hwnd, TIMER_TICK, 16, None);
        }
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LockKeysState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_TIMER if wparam.0 == TIMER_TICK => {
            let now = Instant::now();
            let dt = (now - st.last_tick).as_secs_f32() * 1000.0;
            st.last_tick = now;

            if st.indicator_anim.step(dt) {
                let _ = InvalidateRect(hwnd, None, false);
            }
            if let Some(deadline) = st.hide_at {
                if now >= deadline {
                    let _ = KillTimer(hwnd, TIMER_TICK);
                    crate::ui::window_base::hide_window_animated(hwnd);
                    st.hide_at = None;
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint_lockkeys(st);
            let _ = EndPaint(hwnd, &ps);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_lockkeys(st: &mut LockKeysState) {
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

    let glyph = if st.notice {
        GlyphKind::Timer
    } else if st.is_on {
        GlyphKind::LockClosed
    } else {
        GlyphKind::LockOpen
    };
    let icon_color = if st.is_on {
        st.tokens.accent
    } else {
        st.tokens.text_secondary
    };
    draw_glyph(
        &st.ctx.d2d_factory,
        &rt,
        RectF::new(14.0, 12.0, 26.0, 26.0),
        glyph,
        icon_color,
    );

    let font = st.tokens.interface_font.clone();
    let weight = if st.settings.lock_keys_bold_ui {
        TextWeight::Bold
    } else {
        TextWeight::SemiBold
    };
    draw_text(
        &mut st.ctx,
        &rt,
        &st.label,
        RectF::new(48.0, 10.0, sz.width - 60.0, 26.0),
        &font,
        13.5,
        weight,
        TextAlign::Leading,
        st.tokens.text_primary,
    );

    // Animated bottom indicator pill
    let bar_max_w = sz.width - 36.0;
    let bar_w = 24.0 + (bar_max_w - 24.0) * st.indicator_anim.current;
    let bar_col = if st.indicator_anim.current > 0.3 {
        st.tokens.accent
    } else {
        st.tokens.text_secondary.with_alpha(0.45)
    };
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bar_col), None) {
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(18.0, sz.height - 11.0, bar_w, 4.0),
            radiusX: 2.0,
            radiusY: 2.0,
        };
        rt.FillRoundedRectangle(&rr, &br);
    }

    if rt.EndDraw(None, None).is_err() {
        if let Some(t) = st.target.as_mut() {
            t.release();
        }
    }
}
