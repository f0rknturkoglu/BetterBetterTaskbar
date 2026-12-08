use crate::config::{AppSettings, SurfaceKind};
use crate::layout::RectF;
use crate::media::{MediaCommand, MediaPlaybackState, MediaSessionInfo, MediaSnapshot};
use crate::platform::backdrop::{apply_window_backdrop, BackdropKind, CornerKind};
use crate::platform::monitors::MonitorInfoData;
use crate::render::engine::{
    d2d_color, d2d_rect, rgba_to_premul_bgra, RenderContext, TextAlign, TextWeight, WindowTarget,
};
use crate::render::primitives::{
    draw_button_bg, draw_flyout_surface, draw_glyph, draw_slider, lighten, slider_thumb_color,
    GlyphKind,
};
use crate::theme::{ColorRgba, ThemeTokens};
use crate::ui::window_base::{
    anchor_flyout_rect, compute_flyout_rect, create_popup_window, draw_text, is_cursor_over_hwnd,
    register_class,
};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_BRUSH_PROPERTIES, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_EXTEND_MODE_CLAMP,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ValidateRect, PAINTSTRUCT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DefWindowProcW, DestroyMenu, GetCursorPos, GetWindowLongPtrW,
    KillTimer, SetTimer, SetWindowLongPtrW, TrackPopupMenuEx, CREATESTRUCTW, GWLP_USERDATA,
    MF_CHECKED, MF_SEPARATOR, MF_STRING, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE, WM_PAINT, WM_TIMER,
};

const MEDIA_FLYOUT_CLASS: &str = "BBTaskbar_MediaFlyout";
const TIMER_HIDE: usize = 1;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

#[derive(Debug, Clone)]
pub enum MediaFlyoutAction {
    Media(MediaCommand),
    PinSession(String),
    /// Click on the card (not a control): bring the player app to the front.
    OpenApp,
}

struct MediaFlyoutState {
    snapshot: MediaSnapshot,
    tokens: ThemeTokens,
    settings: AppSettings,
    target: Option<WindowTarget>,
    ctx: RenderContext,
    hide_at: Option<Instant>,
    last_rect: RectF,
    last_anchor: Option<RectF>,
    visible: bool,
    action_tx: Sender<MediaFlyoutAction>,
    btn_prev: RectF,
    btn_play: RectF,
    btn_next: RectF,
    btn_shuffle: RectF,
    btn_repeat: RectF,
    btn_session_next: RectF,
    btn_pin: RectF,
    seek_rect: RectF,
    last_art_key: String,
    hover: Option<(f32, f32)>,
    /// Slide distance of the open / close transition (physical px, signed).
    slide: f32,
    /// Detected source brand for the active session: (session key, brand).
    brand_cache: (String, Option<crate::render::primitives::BrandMark>),
}

pub struct MediaFlyoutWindow {
    pub hwnd: HWND,
    state: Box<MediaFlyoutState>,
}

impl MediaFlyoutWindow {
    pub fn new(
        settings: &AppSettings,
        tokens: &ThemeTokens,
        action_tx: Sender<MediaFlyoutAction>,
    ) -> Option<Self> {
        register_class(MEDIA_FLYOUT_CLASS, Some(wnd_proc));
        let ctx = RenderContext::new().ok()?;
        let mut state = Box::new(MediaFlyoutState {
            snapshot: MediaSnapshot::default(),
            tokens: tokens.clone(),
            settings: settings.clone(),
            target: None,
            ctx,
            hide_at: None,
            last_rect: RectF::new(-4000.0, -4000.0, 380.0, 152.0),
            last_anchor: None,
            visible: false,
            action_tx,
            btn_prev: RectF::default(),
            btn_play: RectF::default(),
            btn_next: RectF::default(),
            btn_shuffle: RectF::default(),
            btn_repeat: RectF::default(),
            btn_session_next: RectF::default(),
            btn_pin: RectF::default(),
            seek_rect: RectF::default(),
            last_art_key: String::new(),
            hover: None,
            slide: 10.0,
            brand_cache: (String::new(), None),
        });
        let ptr = (&mut *state as *mut MediaFlyoutState) as isize;
        let hwnd = create_popup_window(
            MEDIA_FLYOUT_CLASS,
            "BBTaskbar Media Flyout",
            state.last_rect,
            true,
            false,
            ptr,
        )?;
        state.target = state.ctx.create_hwnd_target(hwnd, 360, 128);
        Some(Self { hwnd, state })
    }

    pub fn update_data(
        &mut self,
        snap: &MediaSnapshot,
        settings: &AppSettings,
        tokens: &ThemeTokens,
    ) {
        let new_key = snap
            .active()
            .map(|a| format!("{}|{}|{}", a.id, a.title, a.thumbnail_rgba.is_some()))
            .unwrap_or_default();
        if new_key != self.state.last_art_key {
            self.state.last_art_key = new_key;
            if let Some(ref mut t) = self.state.target {
                t.invalidate_bitmap("media_art");
            }
        }
        self.state.snapshot = snap.clone();
        self.state.settings = settings.clone();
        self.state.tokens = tokens.clone();
        if self.state.visible {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn show(&mut self, monitors: &[MonitorInfoData], anchor: Option<RectF>) -> RectF {
        if !self.state.settings.media_flyout_enabled {
            return self.state.last_rect;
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

        let (w, h) = flyout_size(&self.state.settings);
        // Slide toward the screen edge the flyout lives on (down from a top bar, up from a bottom dock).
        let from_top = match anchor {
            Some(a) => {
                crate::ui::window_base::effective_anchor_edge(
                    a,
                    monitors,
                    self.state.settings.edge,
                ) == crate::config::DockEdge::Top
            }
            None => self.state.settings.flyout_position.is_top(),
        };
        self.state.slide = if from_top { -10.0 } else { 10.0 } * mon.scale_factor();
        self.state.last_anchor = anchor;
        let rect = match anchor {
            Some(a) => anchor_flyout_rect(a, monitors, self.state.settings.edge, w, h),
            None => {
                compute_flyout_rect(self.state.settings.flyout_position, &mon, w, h, 16.0, None)
            }
        };
        self.state.last_rect = rect;
        self.state.visible = true;
        self.state.hide_at = if self.state.settings.media_flyout_always_display {
            None
        } else {
            Some(
                Instant::now()
                    + Duration::from_millis(self.state.settings.media_flyout_duration_ms as u64),
            )
        };

        if let Some(ref mut t) = self.state.target {
            t.resize(w as u32, h as u32);
        }
        let backdrop = if self.state.settings.media_flyout_acrylic_enabled {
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
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
        // Quick fade + slide in (re-showing an open flyout just moves it).
        crate::ui::window_base::show_window_animated_dir(
            self.hwnd,
            rect,
            false,
            self.state.slide,
            150.0,
        );
        if !self.state.settings.media_flyout_always_display {
            crate::ui::window_base::light_dismiss_watch(self.hwnd, anchor);
        }
        unsafe {
            SetTimer(self.hwnd, TIMER_HIDE, 150, None);
        }
        rect
    }

    pub fn current_rect(&self) -> Option<RectF> {
        if self.state.visible {
            Some(self.state.last_rect)
        } else {
            None
        }
    }

    pub fn current_anchor(&self) -> Option<RectF> {
        self.state.last_anchor
    }

    pub fn hide(&mut self) {
        self.state.visible = false;
        crate::ui::window_base::light_dismiss_unwatch(self.hwnd);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_HIDE);
        }
        crate::ui::window_base::hide_window_animated_dir(self.hwnd, self.state.slide * 0.6);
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MediaFlyoutState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        m if m == crate::ui::window_base::WM_APP_LIGHT_DISMISS => {
            if !st.settings.media_flyout_always_display && st.visible {
                st.visible = false;
                let _ = KillTimer(hwnd, TIMER_HIDE);
                crate::ui::window_base::hide_window_animated_dir(hwnd, st.slide * 0.6);
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_HIDE => {
            if st.settings.media_flyout_always_display {
                return LRESULT(0);
            }
            if is_cursor_over_hwnd(hwnd) {
                st.hide_at = Some(
                    Instant::now()
                        + Duration::from_millis(st.settings.media_flyout_duration_ms as u64),
                );
                return LRESULT(0);
            }
            if let Some(deadline) = st.hide_at {
                if Instant::now() >= deadline {
                    let _ = KillTimer(hwnd, TIMER_HIDE);
                    st.visible = false;
                    crate::ui::window_base::hide_window_animated_dir(hwnd, st.slide * 0.6);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            st.hover = None;
            // Once the pointer has left, close soon instead of waiting the full time.
            if !st.settings.media_flyout_always_display {
                let soon = Instant::now() + Duration::from_millis(500);
                st.hide_at = Some(st.hide_at.map_or(soon, |h| h.min(soon)));
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / crate::ui::window_base::window_scale(hwnd);
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32
                / crate::ui::window_base::window_scale(hwnd);
            if st.hover.is_none() {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            st.hover = Some((px, py));
            let _ = InvalidateRect(hwnd, None, false);
            if !st.settings.media_flyout_always_display {
                st.hide_at = Some(
                    Instant::now()
                        + Duration::from_millis(st.settings.media_flyout_duration_ms as u64),
                );
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if st.snapshot.sessions.len() > 1 {
                let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
                if delta.abs() > 0.01 {
                    let _ =
                        st.action_tx
                            .send(MediaFlyoutAction::Media(MediaCommand::CycleSession(
                                delta < 0.0,
                            )));
                    st.hide_at = Some(
                        Instant::now()
                            + Duration::from_millis(st.settings.media_flyout_duration_ms as u64),
                    );
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / crate::ui::window_base::window_scale(hwnd);
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32
                / crate::ui::window_base::window_scale(hwnd);
            if st.btn_prev.contains(px, py) {
                let _ = st
                    .action_tx
                    .send(MediaFlyoutAction::Media(MediaCommand::Previous));
            } else if st.btn_play.contains(px, py) {
                let _ = st
                    .action_tx
                    .send(MediaFlyoutAction::Media(MediaCommand::PlayPause));
            } else if st.btn_next.contains(px, py) {
                let _ = st
                    .action_tx
                    .send(MediaFlyoutAction::Media(MediaCommand::Next));
            } else if st.settings.shuffle_enabled && st.btn_shuffle.contains(px, py) {
                let _ = st
                    .action_tx
                    .send(MediaFlyoutAction::Media(MediaCommand::ToggleShuffle));
            } else if st.settings.repeat_enabled && st.btn_repeat.contains(px, py) {
                let _ = st
                    .action_tx
                    .send(MediaFlyoutAction::Media(MediaCommand::CycleRepeat));
            } else if st.btn_session_next.contains(px, py) && st.snapshot.sessions.len() > 1 {
                unsafe {
                    if let Ok(hmenu) = CreatePopupMenu() {
                        for (idx, sess) in st.snapshot.sessions.iter().enumerate() {
                            let label = if sess.title.is_empty() {
                                sess.player_name.clone()
                            } else {
                                format!("{} — {}", sess.player_name, sess.title)
                            };
                            let wide: Vec<u16> =
                                label.encode_utf16().chain(std::iter::once(0)).collect();
                            let flags = if idx == st.snapshot.active_index {
                                MF_STRING | MF_CHECKED
                            } else {
                                MF_STRING
                            };
                            let _ = AppendMenuW(
                                hmenu,
                                flags,
                                100 + idx,
                                windows::core::PCWSTR(wide.as_ptr()),
                            );
                        }
                        if st.snapshot.pinned_session_id.is_some()
                            || !st.settings.pinned_session_id.is_empty()
                        {
                            let _ =
                                AppendMenuW(hmenu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
                            let loc = crate::config::Localization::new(&st.settings.language);
                            let clr: Vec<u16> = loc
                                .get_or("MediaUnpinSession", "Unpin Media Player")
                                .encode_utf16()
                                .chain(std::iter::once(0))
                                .collect();
                            let _ = AppendMenuW(
                                hmenu,
                                MF_STRING,
                                99,
                                windows::core::PCWSTR(clr.as_ptr()),
                            );
                        }
                        let mut pt = windows::Win32::Foundation::POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let cmd = TrackPopupMenuEx(
                            hmenu,
                            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                            pt.x,
                            pt.y,
                            hwnd,
                            None,
                        );
                        let _ = DestroyMenu(hmenu);
                        if st.hide_at.is_some() {
                            st.hide_at = Some(
                                Instant::now()
                                    + Duration::from_millis(
                                        st.settings.media_flyout_duration_ms as u64,
                                    ),
                            );
                        }
                        if cmd.0 == 99 {
                            let _ = st
                                .action_tx
                                .send(MediaFlyoutAction::Media(MediaCommand::ClearPinnedSession));
                            let _ = st
                                .action_tx
                                .send(MediaFlyoutAction::PinSession(String::new()));
                        } else if cmd.0 >= 100 {
                            let idx = (cmd.0 - 100) as usize;
                            if let Some(sess) = st.snapshot.sessions.get(idx) {
                                let _ = st.action_tx.send(MediaFlyoutAction::Media(
                                    MediaCommand::SelectSession(sess.id.clone()),
                                ));
                            }
                        }
                    }
                }
            } else if st.btn_pin.contains(px, py) {
                if let Some(a) = st.snapshot.active() {
                    let is_pinned = st.snapshot.pinned_session_id.as_deref() == Some(&a.id)
                        || (!st.settings.pinned_session_id.is_empty()
                            && st.settings.pinned_session_id == a.id);
                    if is_pinned {
                        let _ = st
                            .action_tx
                            .send(MediaFlyoutAction::Media(MediaCommand::ClearPinnedSession));
                        let _ = st
                            .action_tx
                            .send(MediaFlyoutAction::PinSession(String::new()));
                    } else {
                        let _ = st
                            .action_tx
                            .send(MediaFlyoutAction::PinSession(a.id.clone()));
                    }
                }
            } else if st.settings.seekbar_enabled && st.seek_rect.contains(px, py) {
                if let Some(a) = st.snapshot.active() {
                    if a.duration_sec > 1.0 {
                        let frac = ((px - st.seek_rect.x) / st.seek_rect.width).clamp(0.0, 1.0);
                        let _ =
                            st.action_tx
                                .send(MediaFlyoutAction::Media(MediaCommand::SeekSeconds(
                                    frac as f64 * a.duration_sec,
                                )));
                    }
                }
            } else {
                let _ = st.action_tx.send(MediaFlyoutAction::OpenApp);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint_media_flyout(st);
            let _ = EndPaint(hwnd, &ps);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Flyout dimensions for the current layout settings.
fn flyout_size(settings: &AppSettings) -> (f32, f32) {
    if settings.compact_layout {
        (340.0, 76.0)
    } else if settings.seekbar_enabled {
        (380.0, 152.0)
    } else {
        (380.0, 120.0)
    }
}

unsafe fn paint_media_flyout(st: &mut MediaFlyoutState) {
    let Some(ref mut target) = st.target else {
        return;
    };
    let Some(rt) = target.rt() else {
        return;
    };
    let sz = rt.GetSize();
    rt.BeginDraw();
    rt.Clear(Some(&d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.0))));

    let (mut top, mut bot, border, bt, vis) = st
        .tokens
        .resolve_surface_colors(&st.settings, SurfaceKind::Menu);

    let active: Option<MediaSessionInfo> = st.snapshot.active().cloned();
    let accent = active
        .as_ref()
        .and_then(|a| {
            if st.settings.use_album_art_as_accent_color {
                a.dominant_accent
            } else {
                None
            }
        })
        .unwrap_or(st.tokens.accent);

    if st.settings.use_album_art_as_accent_color && active.is_some() {
        let mix = |c: ColorRgba, t: f32| {
            ColorRgba::new(
                c.r * (1.0 - t) + accent.r * t,
                c.g * (1.0 - t) + accent.g * t,
                c.b * (1.0 - t) + accent.b * t,
                c.a,
            )
        };
        top = mix(top, 0.10);
        bot = mix(bot, 0.16);
    }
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

    let font = st.tokens.interface_font.clone();
    let compact = st.settings.compact_layout;
    let hover = st.hover;
    let is_hover = |r: RectF| hover.is_some_and(|(x, y)| r.contains(x, y));
    let hover_bg = st.tokens.widget_card_hover;
    let has_media = active.is_some();
    let fg = st.tokens.text_primary;
    let fg2 = st.tokens.text_secondary;
    let disabled = |c: ColorRgba| if has_media { c } else { c.with_alpha(0.35) };

    // ---- Cover art ---------------------------------------------------------------
    let pad = if compact { 12.0 } else { 14.0 };
    let art_sz = if compact { 52.0 } else { 88.0 };
    let art_rect = RectF::new(pad, pad, art_sz, art_sz);
    let art_r = if compact { 6.0 } else { 8.0 };
    let art_rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(art_rect.x, art_rect.y, art_sz, art_sz),
        radiusX: art_r,
        radiusY: art_r,
    };
    let mut art_drawn = false;
    if let Some((w, h, ref rgba)) = active.as_ref().and_then(|a| a.thumbnail_rgba.clone()) {
        let bmp = target.get_cached_bitmap("media_art").or_else(|| {
            let bgra = rgba_to_premul_bgra(rgba);
            target.upload_bgra_bitmap("media_art", w, h, &bgra)
        });
        if let Some(bmp) = bmp {
            let props = D2D1_BITMAP_BRUSH_PROPERTIES {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            };
            if let Ok(bb) = rt.CreateBitmapBrush(&bmp, Some(&props), None) {
                let scale = (art_sz / w.max(1) as f32).max(art_sz / h.max(1) as f32);
                bb.SetTransform(&Matrix3x2 {
                    M11: scale,
                    M12: 0.0,
                    M21: 0.0,
                    M22: scale,
                    M31: art_rect.x + (art_sz - w as f32 * scale) * 0.5,
                    M32: art_rect.y + (art_sz - h as f32 * scale) * 0.5,
                });
                rt.FillRoundedRectangle(&art_rr, &bb);
                art_drawn = true;
            }
        }
    }
    if !art_drawn {
        if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(accent.with_alpha(0.16)), None) {
            rt.FillRoundedRectangle(&art_rr, &br);
        }
        let gs = art_sz * 0.42;
        draw_glyph(
            &st.ctx.d2d_factory,
            &rt,
            RectF::new(
                art_rect.x + (art_sz - gs) * 0.5,
                art_rect.y + (art_sz - gs) * 0.5,
                gs,
                gs,
            ),
            GlyphKind::Music,
            accent,
        );
    }

    // ---- Text --------------------------------------------------------------------
    let text_x = art_rect.right() + if compact { 12.0 } else { 16.0 };
    let title = active
        .as_ref()
        .map(|a| {
            if a.title.is_empty() {
                a.player_name.clone()
            } else {
                a.title.clone()
            }
        })
        .unwrap_or_else(|| "Nothing playing".into());
    let artist = active
        .as_ref()
        .map(|a| a.artist.clone())
        .unwrap_or_else(|| "Start music in any app".into());
    let player = active
        .as_ref()
        .map(|a| a.player_name.clone())
        .unwrap_or_default();
    let align = if st.settings.center_title_artist {
        TextAlign::Center
    } else {
        TextAlign::Leading
    };
    let is_playing = active
        .as_ref()
        .is_some_and(|a| a.status == MediaPlaybackState::Playing);

    // Transport button geometry
    let play_d = if compact { 32.0 } else { 38.0 };
    let btn = if compact { 28.0 } else { 32.0 };
    let gap = if compact { 2.0 } else { 6.0 };
    let show_shuffle = st.settings.shuffle_enabled && !compact;
    let show_repeat = st.settings.repeat_enabled && !compact;

    if compact {
        let right = sz.width - 10.0;
        let cy = sz.height * 0.5;
        st.btn_next = RectF::new(right - btn, cy - btn * 0.5, btn, btn);
        st.btn_play = RectF::new(
            st.btn_next.x - gap - play_d,
            cy - play_d * 0.5,
            play_d,
            play_d,
        );
        st.btn_prev = RectF::new(st.btn_play.x - gap - btn, cy - btn * 0.5, btn, btn);
        st.btn_shuffle = RectF::default();
        st.btn_repeat = RectF::default();
        st.btn_session_next = RectF::default();
        st.btn_pin = RectF::default();
        let tw = (st.btn_prev.x - 8.0 - text_x).max(40.0);
        draw_text(
            &mut st.ctx,
            &rt,
            &title,
            RectF::new(text_x, 16.0, tw, 22.0),
            &font,
            13.5,
            TextWeight::SemiBold,
            align,
            fg,
        );
        draw_text(
            &mut st.ctx,
            &rt,
            &artist,
            RectF::new(text_x, 38.0, tw, 18.0),
            &font,
            11.5,
            TextWeight::Normal,
            align,
            fg2,
        );
    } else {
        let text_w = sz.width - text_x - pad;
        // Header: player chip (session switcher) + pin
        let pin_sz = 26.0;
        st.btn_pin = RectF::new(sz.width - pad - pin_sz + 4.0, pad - 4.0, pin_sz, pin_sz);
        if st.settings.player_info_enabled && has_media {
            let multi = st.snapshot.sessions.len() > 1;
            // Source badge (Spotify, YouTube, X, ...) instead of a bare app name. The
            // lookup reads browser window titles, so it is cached per track.
            let brand = active.as_ref().and_then(|a| {
                let key = format!("{}|{}", a.id, a.title);
                if st.brand_cache.0 != key {
                    st.brand_cache = (key, crate::media::brands::detect(&a.id, &a.title));
                }
                st.brand_cache.1
            });
            let label = brand
                .map(|b| b.label().to_string())
                .unwrap_or(player.clone());
            let badge = if brand.is_some() { 16.0 } else { 0.0 };
            let lead = if brand.is_some() { badge + 6.0 } else { 0.0 };
            let pw = st
                .ctx
                .measure_text(&label, &font, 10.5, TextWeight::SemiBold)
                .min(text_w - pin_sz - 30.0 - lead);
            let chip_w = lead + pw + if multi { 30.0 } else { 16.0 };
            st.btn_session_next = RectF::new(text_x - 6.0, pad - 3.0, chip_w, 20.0);
            let chip_bg = if multi && is_hover(st.btn_session_next) {
                hover_bg
            } else if brand.is_some() {
                st.tokens.widget_card
            } else {
                accent.with_alpha(0.14)
            };
            draw_button_bg(&rt, st.btn_session_next, chip_bg, true);
            if let Some(b) = brand {
                crate::render::primitives::draw_brand_badge(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(text_x - 4.0, pad - 1.0, badge, badge),
                    b,
                );
            }
            let label_col = if brand.is_some() { fg } else { accent };
            draw_text(
                &mut st.ctx,
                &rt,
                &label,
                RectF::new(text_x + 2.0 + lead - 2.0, pad - 3.0, pw + 2.0, 20.0),
                &font,
                10.5,
                TextWeight::SemiBold,
                TextAlign::Leading,
                label_col,
            );
            if multi {
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(text_x + lead + pw + 4.0, pad + 1.0, 12.0, 12.0),
                    GlyphKind::ChevronDown,
                    label_col,
                );
            }
            let pinned = active.as_ref().is_some_and(|a| {
                st.snapshot.pinned_session_id.as_deref() == Some(a.id.as_str())
                    || (!st.settings.pinned_session_id.is_empty()
                        && st.settings.pinned_session_id == a.id)
            });
            if is_hover(st.btn_pin) {
                draw_button_bg(&rt, st.btn_pin, hover_bg, true);
            }
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(st.btn_pin.x + 5.0, st.btn_pin.y + 5.0, 16.0, 16.0),
                if pinned {
                    GlyphKind::PinFilled
                } else {
                    GlyphKind::Pin
                },
                if pinned { accent } else { fg2 },
            );
        } else {
            st.btn_session_next = RectF::default();
            st.btn_pin = RectF::default();
        }

        let has_chip = st.settings.player_info_enabled && has_media;
        let title_y = if has_chip { pad + 18.0 } else { pad + 8.0 };
        draw_text(
            &mut st.ctx,
            &rt,
            &title,
            RectF::new(text_x, title_y, text_w, 22.0),
            &font,
            15.0,
            TextWeight::SemiBold,
            align,
            fg,
        );
        draw_text(
            &mut st.ctx,
            &rt,
            &artist,
            RectF::new(text_x, title_y + 20.0, text_w, 18.0),
            &font,
            12.0,
            TextWeight::Normal,
            align,
            fg2,
        );

        // Transport row centred under the text column, bottom-aligned with the art.
        // Directly below the artist line (which ends at title_y + 38).
        let cy = title_y + 40.0 + play_d * 0.5;
        let total = play_d
            + btn * 2.0
            + gap * 2.0
            + if show_shuffle { btn + gap } else { 0.0 }
            + if show_repeat { btn + gap } else { 0.0 };
        let mut x = text_x + (text_w - total) * 0.5;
        let mut place = |w: f32| {
            let r = RectF::new(x, cy - w * 0.5, w, w);
            x += w + gap;
            r
        };
        st.btn_shuffle = if show_shuffle {
            place(btn)
        } else {
            RectF::default()
        };
        st.btn_prev = place(btn);
        st.btn_play = place(play_d);
        st.btn_next = place(btn);
        st.btn_repeat = if show_repeat {
            place(btn)
        } else {
            RectF::default()
        };

        if show_shuffle {
            let on = active.as_ref().is_some_and(|a| a.is_shuffle);
            let b = st.btn_shuffle;
            if is_hover(b) && has_media {
                draw_button_bg(&rt, b, hover_bg, true);
            }
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(b.x + 8.0, b.y + 8.0, b.width - 16.0, b.height - 16.0),
                GlyphKind::Shuffle,
                disabled(if on { accent } else { fg2 }),
            );
            if on {
                draw_button_bg(
                    &rt,
                    RectF::new(b.x + b.width * 0.5 - 2.0, b.bottom() - 3.0, 4.0, 4.0),
                    accent,
                    true,
                );
            }
        }
        if show_repeat {
            let rep = active.as_ref().map(|a| a.repeat_mode).unwrap_or_default();
            let on = rep != crate::media::MediaRepeatMode::None;
            let b = st.btn_repeat;
            if is_hover(b) && has_media {
                draw_button_bg(&rt, b, hover_bg, true);
            }
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(b.x + 8.0, b.y + 8.0, b.width - 16.0, b.height - 16.0),
                GlyphKind::Repeat,
                disabled(if on { accent } else { fg2 }),
            );
            if rep == crate::media::MediaRepeatMode::Track {
                let badge = RectF::new(b.right() - 12.0, b.y + 2.0, 11.0, 11.0);
                draw_button_bg(&rt, badge, accent, true);
                draw_text(
                    &mut st.ctx,
                    &rt,
                    "1",
                    badge,
                    &font,
                    8.0,
                    TextWeight::Bold,
                    TextAlign::Center,
                    ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                );
            }
            if on {
                draw_button_bg(
                    &rt,
                    RectF::new(b.x + b.width * 0.5 - 2.0, b.bottom() - 3.0, 4.0, 4.0),
                    accent,
                    true,
                );
            }
        }
    }

    // Prev / Play / Next (shared by both layouts)
    for (b, g) in [
        (st.btn_prev, GlyphKind::Previous),
        (st.btn_next, GlyphKind::Next),
    ] {
        if is_hover(b) && has_media {
            draw_button_bg(&rt, b, hover_bg, true);
        }
        let gs = b.width * 0.44;
        draw_glyph(
            &st.ctx.d2d_factory,
            &rt,
            RectF::new(
                b.x + (b.width - gs) * 0.5,
                b.y + (b.height - gs) * 0.5,
                gs,
                gs,
            ),
            g,
            disabled(fg),
        );
    }
    {
        let b = st.btn_play;
        let fill = if !has_media {
            accent.with_alpha(0.35)
        } else if is_hover(b) {
            lighten(accent, 0.15)
        } else {
            accent
        };
        draw_button_bg(&rt, b, fill, true);
        let gs = b.width * 0.40;
        let nudge = if is_playing { 0.0 } else { 1.0 };
        draw_glyph(
            &st.ctx.d2d_factory,
            &rt,
            RectF::new(
                b.x + (b.width - gs) * 0.5 + nudge,
                b.y + (b.height - gs) * 0.5,
                gs,
                gs,
            ),
            if is_playing {
                GlyphKind::Pause
            } else {
                GlyphKind::Play
            },
            ColorRgba::new(1.0, 1.0, 1.0, 1.0),
        );
    }

    // ---- Seekbar -------------------------------------------------------------------
    if st.settings.seekbar_enabled && !compact {
        let pos = active.as_ref().map(|a| a.position_sec).unwrap_or(0.0);
        let dur = active.as_ref().map(|a| a.duration_sec).unwrap_or(0.0);
        let frac = if dur > 0.1 { (pos / dur) as f32 } else { 0.0 };
        let sy = sz.height - 34.0;
        let time_w = 40.0;
        draw_text(
            &mut st.ctx,
            &rt,
            &fmt_mmss(pos),
            RectF::new(pad, sy, time_w, 20.0),
            &font,
            10.5,
            TextWeight::Normal,
            TextAlign::Leading,
            fg2,
        );
        st.seek_rect = RectF::new(pad + time_w, sy, sz.width - (pad + time_w) * 2.0, 20.0);
        let hovered = is_hover(st.seek_rect) && dur > 0.1;
        draw_slider(
            &rt,
            if hovered {
                st.seek_rect
            } else {
                RectF::new(st.seek_rect.x, sy + 3.0, st.seek_rect.width, 14.0)
            },
            frac,
            fg2.with_alpha(0.28),
            disabled(accent),
            slider_thumb_color(st.tokens.is_dark),
        );
        draw_text(
            &mut st.ctx,
            &rt,
            &fmt_mmss(dur),
            RectF::new(sz.width - pad - time_w, sy, time_w, 20.0),
            &font,
            10.5,
            TextWeight::Normal,
            TextAlign::Trailing,
            fg2,
        );
    } else {
        st.seek_rect = RectF::default();
    }

    if rt.EndDraw(None, None).is_err() {
        if let Some(t) = st.target.as_mut() {
            t.release();
        }
    }
}

fn fmt_mmss(sec: f64) -> String {
    let total = sec.max(0.0).round() as u64;
    if total >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            total / 3600,
            (total / 60) % 60,
            total % 60
        )
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}
