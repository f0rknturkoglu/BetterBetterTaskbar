use crate::config::{AppSettings, DynamicIslandVisibilityMode, EasingStyle, Localization};
use crate::layout::RectF;
use crate::media::{MediaCommand, MediaPlaybackState};
use crate::platform::backdrop::{apply_window_backdrop, BackdropKind, CornerKind};
use crate::platform::monitors::MonitorInfoData;
use crate::render::animation::TweenScalar;
use crate::render::engine::{
    d2d_color, d2d_rect, rgba_to_premul_bgra, RenderContext, TextAlign, TextWeight, WindowTarget,
};
use crate::render::primitives::{
    draw_button_bg, draw_glass_surface, draw_glyph, draw_ring_meter, draw_visualizer_bars,
    GlyphKind,
};
use crate::theme::{ColorRgba, ThemeTokens};
use crate::ui::dock_window::DockAction;
use crate::ui::window_base::{
    create_popup_window, draw_text, hide_window, register_class, show_window_topmost, window_scale,
};
use crate::widgets::{format_widget_tile, WidgetDataContext};
use std::sync::mpsc::Sender;
use std::time::Instant;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_BRUSH_PROPERTIES,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_EXTEND_MODE_CLAMP, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ValidateRect, PAINTSTRUCT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetWindowLongPtrW, KillTimer, SetTimer, SetWindowLongPtrW,
    CREATESTRUCTW, GWLP_USERDATA, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT, WM_TIMER,
};

const ISLAND_CLASS: &str = "BetterTaskbar_DynamicIsland";
const TIMER_ANIM: usize = 3;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

struct IslandState {
    hwnd: HWND,
    display_name: String,
    assigned_widgets: Vec<String>,
    page_index: usize,
    primary_text: String,
    secondary_text: String,
    tokens: ThemeTokens,
    settings: AppSettings,
    loc: Localization,
    action_tx: Sender<DockAction>,
    target: Option<WindowTarget>,
    ctx: RenderContext,
    mon_bounds: RectF,
    scale: f32,
    visible: bool,
    hovered: bool,
    expanded: bool,
    expand_anim: TweenScalar,
    last_tick: Instant,
    timer_on: bool,
    // Interactive & live media / focus state
    media_active: bool,
    media_playing: bool,
    media_title: String,
    media_artist: String,
    media_art_key: String,
    media_thumb_rgba: Option<(u32, u32, Vec<u8>)>,
    visualizer_bars: Vec<f32>,
    focus_active: bool,
    focus_running: bool,
    focus_label: String,
    focus_progress: f32,
    // Transient OSD overlay (label, fraction 0..1, started_at)
    osd_notice: Option<(String, f32, Instant)>,
    // Hit rects
    prev_rect: RectF,
    next_rect: RectF,
    btn_prev: RectF,
    btn_play: RectF,
    btn_next: RectF,
    btn_focus: RectF,
}

pub struct DynamicIslandWindow {
    pub hwnd: HWND,
    state: Box<IslandState>,
}

impl DynamicIslandWindow {
    pub fn new(
        display_name: &str,
        settings: &AppSettings,
        tokens: &ThemeTokens,
        action_tx: Sender<DockAction>,
    ) -> Option<Self> {
        register_class(ISLAND_CLASS, Some(wnd_proc));
        let ctx = RenderContext::new().ok()?;
        let mut state = Box::new(IslandState {
            hwnd: HWND::default(),
            display_name: display_name.to_string(),
            assigned_widgets: Vec::new(),
            page_index: 0,
            primary_text: "BBTaskbar".into(),
            secondary_text: String::new(),
            tokens: tokens.clone(),
            settings: settings.clone(),
            loc: Localization::new(&settings.language),
            action_tx,
            target: None,
            ctx,
            mon_bounds: RectF::new(0.0, 0.0, 1920.0, 1080.0),
            scale: 1.0,
            visible: false,
            hovered: false,
            expanded: false,
            expand_anim: TweenScalar::new(0.0),
            last_tick: Instant::now(),
            timer_on: false,
            media_active: false,
            media_playing: false,
            media_title: String::new(),
            media_artist: String::new(),
            media_art_key: String::new(),
            media_thumb_rgba: None,
            visualizer_bars: Vec::new(),
            focus_active: false,
            focus_running: false,
            focus_label: String::new(),
            focus_progress: 0.0,
            osd_notice: None,
            prev_rect: RectF::default(),
            next_rect: RectF::default(),
            btn_prev: RectF::default(),
            btn_play: RectF::default(),
            btn_next: RectF::default(),
            btn_focus: RectF::default(),
        });
        let ptr = (&mut *state as *mut IslandState) as isize;
        let hwnd = create_popup_window(
            ISLAND_CLASS,
            "BBTaskbar Dynamic Island",
            RectF::new(-4000.0, -4000.0, 240.0, 38.0),
            true,
            false,
            ptr,
        )?;
        state.hwnd = hwnd;
        state.target = state.ctx.create_hwnd_target(hwnd, 240, 38);
        apply_window_backdrop(hwnd, BackdropKind::None, true, CornerKind::Square);
        crate::platform::backdrop::strip_dwm_frame(hwnd);
        Some(Self { hwnd, state })
    }

    pub fn show_osd(&mut self, label: &str, frac: f32) {
        if !self.state.settings.dynamic_island_enabled {
            return;
        }
        self.state.osd_notice = Some((label.to_string(), frac.clamp(0.0, 1.0), Instant::now()));
        ensure_anim_timer(&mut self.state);
        if self.state.visible {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn update(
        &mut self,
        mon: &MonitorInfoData,
        data: &WidgetDataContext<'_>,
        tokens: &ThemeTokens,
        fullscreen_active: bool,
        desktop_is_foreground: bool,
    ) {
        if self.state.settings.language != data.settings.language {
            self.state.loc.set_language(&data.settings.language);
        }
        self.state.settings = data.settings.clone();
        self.state.tokens = tokens.clone();
        self.state.mon_bounds = mon.bounds;
        self.state.scale = mon.scale_factor();

        if !data.settings.dynamic_island_enabled
            || (data.settings.dynamic_island_hide_in_fullscreen && fullscreen_active)
            || (data.settings.dynamic_island_visibility == DynamicIslandVisibilityMode::DesktopOnly
                && !desktop_is_foreground)
        {
            self.state.visible = false;
            stop_anim_timer(&mut self.state);
            hide_window(self.hwnd);
            return;
        }

        // Track active media
        if let Some(m) = data.media.active() {
            self.state.media_active = true;
            self.state.media_playing = m.status == MediaPlaybackState::Playing;
            self.state.media_title = m.title.clone();
            self.state.media_artist = m.artist.clone();
            let art_key = format!("di:{}|{}", m.id, m.title);
            if art_key != self.state.media_art_key {
                self.state.media_art_key = art_key;
                self.state.media_thumb_rgba = m.thumbnail_rgba.clone();
            }
            self.state.visualizer_bars.clone_from(&data.visualizer.bars);
        } else {
            self.state.media_active = false;
            self.state.media_playing = false;
            self.state.visualizer_bars.clear();
        }

        // Track focus/countdown sprint
        if data.focus.running || data.countdown.running {
            self.state.focus_active = true;
            if data.countdown.running {
                self.state.focus_running = true;
                self.state.focus_label = data.countdown.formatted();
                self.state.focus_progress = data.countdown.progress();
            } else {
                self.state.focus_running = data.focus.running;
                self.state.focus_label =
                    format!("{} · {}", data.focus.formatted(), data.focus.phase_label());
                self.state.focus_progress = data.focus.progress();
            }
        } else {
            self.state.focus_active = false;
            self.state.focus_running = false;
        }

        // Assigned display widgets
        let mut assigned: Vec<String> = data
            .settings
            .dynamic_island_placements
            .iter()
            .filter(|(_, disp)| {
                *disp == AppSettings::DYNAMIC_ISLAND_ALL_DISPLAYS
                    || *disp == &self.state.display_name
            })
            .map(|(wid, _)| wid.clone())
            .collect();
        assigned.sort();
        self.state.assigned_widgets = assigned;

        if self.state.assigned_widgets.is_empty() {
            if self.state.media_active {
                self.state.primary_text = self.state.media_title.clone();
                self.state.secondary_text = self.state.media_artist.clone();
            } else if self.state.focus_active {
                self.state.primary_text = self.state.focus_label.clone();
                self.state.secondary_text.clear();
            } else {
                self.state.primary_text = "Dynamic Island".into();
                self.state.secondary_text = self.state.loc.get_or("Ready", "Ready").into();
            }
        } else {
            let idx = self.state.page_index % self.state.assigned_widgets.len();
            self.state.page_index = idx;
            let wid = &self.state.assigned_widgets[idx];
            let rendered = format_widget_tile(wid, data);
            self.state.primary_text = rendered.primary;
            self.state.secondary_text = rendered.secondary;
        }

        if let Some((_, _, started)) = &self.state.osd_notice {
            if started.elapsed().as_secs_f32() >= 2.0 {
                self.state.osd_notice = None;
            }
        }

        self.state.visible = true;
        reposition_island(&mut self.state);
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn hide(&mut self) {
        self.state.visible = false;
        stop_anim_timer(&mut self.state);
        hide_window(self.hwnd);
    }
}

impl Drop for DynamicIslandWindow {
    fn drop(&mut self) {
        stop_anim_timer(&mut self.state);
        if !self.hwnd.0.is_null() {
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn ensure_anim_timer(st: &mut IslandState) {
    if !st.timer_on && !st.hwnd.0.is_null() {
        st.timer_on = true;
        st.last_tick = Instant::now();
        unsafe {
            let _ = SetTimer(st.hwnd, TIMER_ANIM, 16, None);
        }
    }
}

fn stop_anim_timer(st: &mut IslandState) {
    if st.timer_on && !st.hwnd.0.is_null() {
        st.timer_on = false;
        unsafe {
            let _ = KillTimer(st.hwnd, TIMER_ANIM);
        }
    }
}

fn is_notch_merged(settings: &AppSettings) -> bool {
    settings.top_bar.enabled
        && settings.top_bar.notch_merge_island
        && settings.edge != crate::config::DockEdge::Top
}

fn island_size(st: &IslandState) -> (f32, f32) {
    let t = st.expand_anim.current.clamp(0.0, 1.0);
    let merged = is_notch_merged(&st.settings);
    let compact_w = if st.osd_notice.is_some() {
        if merged {
            230.0
        } else {
            260.0
        }
    } else if merged {
        (158.0 + (st.primary_text.chars().count() as f32) * 6.0).clamp(190.0, 276.0)
    } else {
        (170.0 + (st.primary_text.chars().count() as f32) * 6.8).clamp(210.0, 320.0)
    };
    let expanded_w = 356.0;
    let compact_h = if merged {
        (st.settings.top_bar.height_px + 4.0).clamp(32.0, 44.0)
    } else {
        38.0
    };
    let expanded_h = if st.media_active || st.focus_active {
        112.0
    } else {
        76.0
    };
    (
        compact_w + (expanded_w - compact_w) * t,
        compact_h + (expanded_h - compact_h) * t,
    )
}

fn reposition_island(st: &mut IslandState) {
    let (w, h) = island_size(st);
    let sc = st.scale.max(1.0);
    let merged = is_notch_merged(&st.settings);
    let y_px = if merged {
        st.mon_bounds.y
    } else {
        let top_bar_offset =
            if st.settings.top_bar.enabled && st.settings.edge != crate::config::DockEdge::Top {
                st.settings.top_bar.height_px + 6.0
            } else {
                0.0
            };
        st.mon_bounds.y + (6.0 + top_bar_offset) * sc
    };
    let rect = RectF::new(
        (st.mon_bounds.x + (st.mon_bounds.width - w * sc) * 0.5).round(),
        y_px,
        (w * sc).round(),
        (h * sc).round(),
    );
    if let Some(ref mut target) = st.target {
        target.resize(w.round().max(40.0) as u32, h.round().max(24.0) as u32);
    }
    show_window_topmost(st.hwnd, rect, false);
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut IslandState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_TIMER if wparam.0 == TIMER_ANIM => {
            let now = Instant::now();
            let dt_ms = (now - st.last_tick).as_secs_f32() * 1000.0;
            st.last_tick = now;

            if let Some((_, _, started)) = &st.osd_notice {
                if started.elapsed().as_secs_f32() >= 2.0 {
                    st.osd_notice = None;
                }
            }
            let anim = st.expand_anim.step(dt_ms.clamp(1.0, 50.0));
            reposition_island(st);
            let _ = InvalidateRect(hwnd, None, false);
            if !anim && st.osd_notice.is_none() {
                stop_anim_timer(st);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !st.hovered {
                st.hovered = true;
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            st.hovered = false;
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let sc = window_scale(hwnd);
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;

            if st.expanded {
                if st.btn_prev.contains(px, py) {
                    let _ = st.action_tx.send(DockAction::Media(MediaCommand::Previous));
                    return LRESULT(0);
                }
                if st.btn_play.contains(px, py) {
                    let _ = st
                        .action_tx
                        .send(DockAction::Media(MediaCommand::PlayPause));
                    return LRESULT(0);
                }
                if st.btn_next.contains(px, py) {
                    let _ = st.action_tx.send(DockAction::Media(MediaCommand::Next));
                    return LRESULT(0);
                }
                if st.btn_focus.contains(px, py) {
                    let _ = st
                        .action_tx
                        .send(DockAction::ToggleWidgetInteraction("Focus".into()));
                    return LRESULT(0);
                }
            }
            if !st.assigned_widgets.is_empty() && st.prev_rect.contains(px, py) {
                st.page_index =
                    (st.page_index + st.assigned_widgets.len() - 1) % st.assigned_widgets.len();
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
            if !st.assigned_widgets.is_empty() && st.next_rect.contains(px, py) {
                st.page_index = (st.page_index + 1) % st.assigned_widgets.len();
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
            st.expanded = !st.expanded;
            st.expand_anim.start(
                if st.expanded { 1.0 } else { 0.0 },
                180,
                EasingStyle::CubicOut,
            );
            ensure_anim_timer(st);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_MOUSEWHEEL => {
            if st.media_active {
                let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
                if delta.abs() > 0.01 {
                    let _ = st
                        .action_tx
                        .send(DockAction::Media(MediaCommand::CycleSession(delta < 0.0)));
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint_island(st);
            let _ = EndPaint(hwnd, &ps);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_island(st: &mut IslandState) {
    let Some(ref mut target) = st.target else {
        return;
    };
    let Some(rt) = target.rt() else {
        return;
    };
    let sz = rt.GetSize();
    rt.BeginDraw();
    rt.Clear(Some(&d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.0))));

    let mut bg = st
        .settings
        .dynamic_island_background_color
        .as_deref()
        .and_then(ColorRgba::from_hex)
        .unwrap_or(st.tokens.dynamic_island_material)
        .with_alpha(st.settings.dynamic_island_opacity as f32);
    if crate::theme::ThemeTokens::is_transparent_mode(&st.settings) {
        bg.a = (bg.a * 0.36).min(0.28);
    }
    let rim = if st.hovered {
        st.tokens.accent.with_alpha(0.65)
    } else {
        st.tokens.border_rim
    };
    if is_notch_merged(&st.settings) {
        let rad = 15.0;
        rt.PushAxisAlignedClip(
            &d2d_rect(0.0, 0.0, sz.width, sz.height),
            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
        draw_glass_surface(
            &rt,
            RectF::new(1.0, -rad, sz.width - 2.0, sz.height + rad - 1.0),
            rad,
            bg,
            bg,
            rim,
            1.0,
            None,
        );
        rt.PopAxisAlignedClip();
    } else {
        let rad = (sz.height * 0.5).min(24.0);
        draw_glass_surface(
            &rt,
            RectF::new(1.0, 1.0, sz.width - 2.0, sz.height - 2.0),
            rad,
            bg,
            bg,
            rim,
            1.0,
            None,
        );
    }

    let font = st.tokens.interface_font.clone();
    let fg = ColorRgba::new(0.96, 0.98, 1.0, 1.0);
    let fg2 = ColorRgba::new(0.75, 0.80, 0.90, 0.85);
    let accent = st.tokens.accent;

    st.btn_prev = RectF::default();
    st.btn_play = RectF::default();
    st.btn_next = RectF::default();
    st.btn_focus = RectF::default();

    // Transient OSD overlay takes priority
    if let Some((ref label, frac, _)) = st.osd_notice {
        draw_text(
            &mut st.ctx,
            &rt,
            label,
            RectF::new(14.0, 4.0, sz.width * 0.52, sz.height - 8.0),
            &font,
            12.0,
            TextWeight::SemiBold,
            TextAlign::Leading,
            fg,
        );
        let bar_w = (sz.width * 0.36).max(40.0);
        let bar_x = sz.width - bar_w - 14.0;
        let bar_y = (sz.height - 6.0) * 0.5;
        draw_button_bg(
            &rt,
            RectF::new(bar_x, bar_y, bar_w, 6.0),
            fg2.with_alpha(0.25),
            true,
        );
        draw_button_bg(
            &rt,
            RectF::new(bar_x, bar_y, (bar_w * frac).max(6.0), 6.0),
            accent,
            true,
        );
        if rt.EndDraw(None, None).is_err() {
            if let Some(t) = st.target.as_mut() {
                t.release();
            }
        }
        return;
    }

    let is_expanded_layout = st.expand_anim.current > 0.45 && sz.height > 64.0;
    if is_expanded_layout {
        let pad = 12.0;
        let mut content_x = pad;

        if st.media_active {
            let art_sz = 48.0;
            let art_r = RectF::new(pad, pad, art_sz, art_sz);
            let art_rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(art_r.x, art_r.y, art_r.width, art_r.height),
                radiusX: 10.0,
                radiusY: 10.0,
            };
            let mut art_drawn = false;
            if let Some((w, h, ref rgba)) = st.media_thumb_rgba {
                let premul = rgba_to_premul_bgra(rgba);
                let key = st.media_art_key.clone();
                if let Some(bmp) = target.upload_bgra_bitmap(&key, w, h, &premul) {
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
                            M31: art_r.x + (art_sz - w as f32 * scale) * 0.5,
                            M32: art_r.y + (art_sz - h as f32 * scale) * 0.5,
                        });
                        rt.FillRoundedRectangle(&art_rr, &bb);
                        art_drawn = true;
                    }
                }
            }
            if !art_drawn {
                if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(accent.with_alpha(0.22)), None)
                {
                    rt.FillRoundedRectangle(&art_rr, &br);
                }
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(art_r.x + 13.0, art_r.y + 13.0, 22.0, 22.0),
                    GlyphKind::Music,
                    accent,
                );
            }
            content_x += art_sz + 10.0;
            let tw = sz.width - content_x - pad - 44.0;
            let title = if st.media_title.is_empty() {
                "Media"
            } else {
                &st.media_title
            };
            draw_text(
                &mut st.ctx,
                &rt,
                title,
                RectF::new(content_x, pad + 2.0, tw.max(40.0), 22.0),
                &font,
                13.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg,
            );
            if !st.media_artist.is_empty() {
                draw_text(
                    &mut st.ctx,
                    &rt,
                    &st.media_artist,
                    RectF::new(content_x, pad + 24.0, tw.max(40.0), 18.0),
                    &font,
                    11.0,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2,
                );
            }
            if !st.visualizer_bars.is_empty() {
                draw_visualizer_bars(
                    &rt,
                    RectF::new(sz.width - pad - 38.0, pad + 12.0, 36.0, 22.0),
                    &st.visualizer_bars[..st.visualizer_bars.len().min(6)],
                    accent,
                    false,
                );
            }
            // Bottom media transport bar
            let by = sz.height - 40.0;
            let bsz = 28.0;
            let cx = sz.width * 0.5;
            st.btn_prev = RectF::new(cx - 50.0, by, bsz, bsz);
            st.btn_play = RectF::new(cx - 14.0, by, bsz, bsz);
            st.btn_next = RectF::new(cx + 22.0, by, bsz, bsz);
            for (r, gk, filled) in [
                (st.btn_prev, GlyphKind::Previous, false),
                (
                    st.btn_play,
                    if st.media_playing {
                        GlyphKind::Pause
                    } else {
                        GlyphKind::Play
                    },
                    true,
                ),
                (st.btn_next, GlyphKind::Next, false),
            ] {
                if filled {
                    draw_button_bg(&rt, r, accent.with_alpha(0.85), true);
                } else {
                    draw_button_bg(&rt, r, fg.with_alpha(0.10), true);
                }
                draw_glyph(
                    &st.ctx.d2d_factory,
                    &rt,
                    RectF::new(r.x + 6.0, r.y + 6.0, 16.0, 16.0),
                    gk,
                    fg,
                );
            }
        } else if st.focus_active {
            draw_ring_meter(
                &st.ctx.d2d_factory,
                &rt,
                34.0,
                sz.height * 0.5,
                16.0,
                3.0,
                st.focus_progress,
                fg2.with_alpha(0.24),
                accent,
            );
            draw_text(
                &mut st.ctx,
                &rt,
                &st.focus_label,
                RectF::new(62.0, 14.0, sz.width - 144.0, 28.0),
                &font,
                14.0,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg,
            );
            let fbtn = RectF::new(sz.width - 74.0, 18.0, 62.0, 28.0);
            st.btn_focus = fbtn;
            draw_button_bg(&rt, fbtn, accent.with_alpha(0.82), true);
            draw_text(
                &mut st.ctx,
                &rt,
                if st.focus_running { "Pause" } else { "Start" },
                fbtn,
                &font,
                11.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
        } else {
            draw_text(
                &mut st.ctx,
                &rt,
                &st.primary_text,
                RectF::new(20.0, 14.0, sz.width - 40.0, 24.0),
                &font,
                14.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            if !st.secondary_text.is_empty() {
                draw_text(
                    &mut st.ctx,
                    &rt,
                    &st.secondary_text,
                    RectF::new(20.0, 40.0, sz.width - 40.0, 20.0),
                    &font,
                    12.0,
                    TextWeight::Normal,
                    TextAlign::Center,
                    fg2,
                );
            }
        }
    } else {
        // Compact Dynamic Island pill
        let has_pages = st.assigned_widgets.len() > 1;
        st.prev_rect = if has_pages {
            RectF::new(8.0, 6.0, 20.0, sz.height - 12.0)
        } else {
            RectF::default()
        };
        st.next_rect = if has_pages {
            RectF::new(sz.width - 28.0, 6.0, 20.0, sz.height - 12.0)
        } else {
            RectF::default()
        };

        if st.media_playing {
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(12.0, (sz.height - 14.0) * 0.5, 14.0, 14.0),
                GlyphKind::Music,
                accent,
            );
            if !st.visualizer_bars.is_empty() {
                draw_visualizer_bars(
                    &rt,
                    RectF::new(sz.width - 36.0, (sz.height - 14.0) * 0.5, 22.0, 14.0),
                    &st.visualizer_bars[..st.visualizer_bars.len().min(4)],
                    accent,
                    false,
                );
            }
        } else if st.focus_active {
            draw_ring_meter(
                &st.ctx.d2d_factory,
                &rt,
                18.0,
                sz.height * 0.5,
                6.5,
                2.0,
                st.focus_progress,
                fg2.with_alpha(0.24),
                accent,
            );
        } else if has_pages {
            draw_text(
                &mut st.ctx,
                &rt,
                "‹",
                st.prev_rect,
                &font,
                14.0,
                TextWeight::Bold,
                TextAlign::Center,
                fg2,
            );
            draw_text(
                &mut st.ctx,
                &rt,
                "›",
                st.next_rect,
                &font,
                14.0,
                TextWeight::Bold,
                TextAlign::Center,
                fg2,
            );
        }

        let text = if st.secondary_text.is_empty() {
            st.primary_text.clone()
        } else {
            format!("{} · {}", st.primary_text, st.secondary_text)
        };
        draw_text(
            &mut st.ctx,
            &rt,
            &text,
            RectF::new(32.0, 4.0, sz.width - 64.0, sz.height - 8.0),
            &font,
            12.0,
            TextWeight::SemiBold,
            TextAlign::Center,
            fg,
        );
    }

    if rt.EndDraw(None, None).is_err() {
        if let Some(t) = st.target.as_mut() {
            t.release();
        }
    }
}
