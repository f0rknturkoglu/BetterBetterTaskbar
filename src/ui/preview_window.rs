use crate::config::{AppSettings, DockEdge, Localization, SurfaceKind};
use crate::layout::{FisheyeLayout, RectF};
use crate::platform::backdrop::{apply_window_backdrop, BackdropKind, CornerKind};
use crate::platform::monitors::MonitorInfoData;
use crate::platform::thumbnails::LiveThumbnail;
use crate::platform::windows::{
    activate_or_toggle_window, close_window, is_window_topmost, snap_window_half,
    toggle_maximize_window, toggle_window_always_on_top, TrackedWindow,
};
use crate::render::engine::{
    d2d_color, d2d_rect, RenderContext, TextAlign, TextWeight, WindowTarget,
};
use crate::render::primitives::{draw_flyout_surface, draw_glyph, GlyphKind};
use crate::theme::ThemeTokens;
use crate::ui::window_base::{
    create_popup_window, draw_text, force_foreground, hide_window, is_cursor_over_hwnd,
    register_class, show_window_topmost,
};
use windows::core::HSTRING;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ValidateRect, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_F4};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetCursorPos, GetWindowLongPtrW, GetWindowRect, IsIconic, KillTimer,
    SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TrackPopupMenuEx, CREATESTRUCTW, GWLP_USERDATA, HWND_TOPMOST, LWA_ALPHA, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_MINIMIZE,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_KEYDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCCREATE, WM_PAINT, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_TIMER, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const PREVIEW_CLASS: &str = "BBTaskbar_Preview";
const PEEK_CLASS: &str = "BBTaskbar_AeroPeek";
const AERO_PEEK_DELAY_MS: u128 = 350;

struct PreviewCard {
    win: TrackedWindow,
    _thumb: Option<LiveThumbnail>,
    card_rect: RectF,
    close_rect: RectF,
}

struct PreviewState {
    hwnd: HWND,
    all_windows: Vec<TrackedWindow>,
    scroll_offset: usize,
    scale_factor: f32,
    cards: Vec<PreviewCard>,
    hover_idx: Option<usize>,
    hover_close_idx: Option<usize>,
    tokens: ThemeTokens,
    settings: AppSettings,
    loc: Localization,
    target: Option<WindowTarget>,
    ctx: RenderContext,
    visible: bool,
    /// Dock slot the preview belongs to and the preview itself (physical pixels).
    anchor: RectF,
    win_rect: RectF,
    mon_work_area: RectF,
    /// When the cursor left the icon/preview corridor.
    outside_since: Option<std::time::Instant>,
    /// True while a card context menu is open (suppresses hover auto-hide).
    menu_open: bool,
    /// Timestamp when the current card hover began (for Aero Peek delay).
    hover_started: Option<std::time::Instant>,
    peek_hwnd: HWND,
    peek_thumb: Option<LiveThumbnail>,
    peek_target_hwnd: Option<usize>,
}

/// Delay before the preview closes after the cursor leaves icon + preview.
const HIDE_GRACE_MS: u128 = 250;
const TIMER_TRACK: usize = 7;

unsafe extern "system" fn peek_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn create_peek_window() -> HWND {
    unsafe {
        register_class(PEEK_CLASS, Some(peek_wnd_proc));
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let cls = HSTRING::from(PEEK_CLASS);
        let title = HSTRING::from("BBTaskbar Aero Peek");
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            &cls,
            &title,
            WS_POPUP,
            -4000,
            -4000,
            1,
            1,
            None,
            None,
            hinst,
            None,
        )
        .unwrap_or_default();
        if !hwnd.0.is_null() {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        }
        hwnd
    }
}

pub struct PreviewWindow {
    pub hwnd: HWND,
    state: Box<PreviewState>,
}

impl Drop for PreviewWindow {
    fn drop(&mut self) {
        self.state.peek_thumb = None;
        if !self.state.peek_hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.state.peek_hwnd);
            }
            self.state.peek_hwnd = HWND::default();
        }
    }
}

impl PreviewWindow {
    pub fn new(settings: &AppSettings, tokens: &ThemeTokens) -> Option<Self> {
        register_class(PREVIEW_CLASS, Some(wnd_proc));
        let ctx = RenderContext::new().ok()?;
        let mut state = Box::new(PreviewState {
            hwnd: HWND::default(),
            all_windows: Vec::new(),
            scroll_offset: 0,
            scale_factor: 1.0,
            cards: Vec::new(),
            hover_idx: None,
            hover_close_idx: None,
            tokens: tokens.clone(),
            settings: settings.clone(),
            loc: Localization::new(&settings.language),
            target: None,
            ctx,
            visible: false,
            anchor: RectF::default(),
            win_rect: RectF::default(),
            mon_work_area: RectF::default(),
            outside_since: None,
            menu_open: false,
            hover_started: None,
            peek_hwnd: create_peek_window(),
            peek_thumb: None,
            peek_target_hwnd: None,
        });
        let ptr = (&mut *state as *mut PreviewState) as isize;
        let hwnd = create_popup_window(
            PREVIEW_CLASS,
            "BBTaskbar Preview",
            RectF::new(-4000.0, -4000.0, 240.0, 160.0),
            true,
            false,
            ptr,
        )?;
        state.hwnd = hwnd;
        state.target = state.ctx.create_hwnd_target(hwnd, 240, 160);
        Some(Self { hwnd, state })
    }

    pub fn update_theme(&mut self, settings: &AppSettings, tokens: &ThemeTokens) {
        self.state.settings = settings.clone();
        self.state.tokens = tokens.clone();
        self.state.loc.set_language(&settings.language);
    }

    pub fn show_for_windows(
        &mut self,
        windows: &[TrackedWindow],
        anchor_rect: RectF,
        mon: &MonitorInfoData,
        icon_size: f32,
    ) {
        if !self.state.settings.previews_enabled || windows.is_empty() {
            self.hide();
            return;
        }

        self.state.all_windows = windows.to_vec();
        self.state.scroll_offset = 0;
        self.state.scale_factor = mon.scale_factor();
        self.state.mon_work_area = mon.work_area;
        self.state.hover_idx = None;
        self.state.hover_close_idx = None;
        self.state.hover_started = None;
        hide_peek(&mut self.state);
        self.state.cards.clear();
        let count = windows.len().min(6);
        let card_w = 210.0f32;
        let card_h = 148.0f32;
        let gap = 10.0f32;
        let pad = 10.0f32;
        let total_w = pad * 2.0 + count as f32 * card_w + (count.saturating_sub(1)) as f32 * gap;
        let total_h = pad * 2.0 + card_h;

        // Work in DIPs on the target monitor; convert to pixels only for the OS.
        let sc = mon.scale_factor();
        self.state.anchor = anchor_rect;
        self.state.outside_since = None;
        let anchor_rect = anchor_rect.scaled(1.0 / sc);
        let dip_bounds = mon.dip_bounds();
        let clearance = if self.state.settings.magnification_enabled {
            FisheyeLayout::compute_preview_clearance(icon_size as f64, 1.38) as f32 + 12.0
        } else {
            12.0
        };

        let (x, y) = match self.state.settings.edge {
            DockEdge::Bottom => (
                (anchor_rect.x + anchor_rect.width * 0.5 - total_w * 0.5).clamp(
                    dip_bounds.x + 8.0,
                    (dip_bounds.right() - total_w - 8.0).max(8.0),
                ),
                (anchor_rect.y - clearance - total_h).max(dip_bounds.y + 8.0),
            ),
            DockEdge::Top => (
                (anchor_rect.x + anchor_rect.width * 0.5 - total_w * 0.5).clamp(
                    dip_bounds.x + 8.0,
                    (dip_bounds.right() - total_w - 8.0).max(8.0),
                ),
                (anchor_rect.bottom() + clearance).min(dip_bounds.bottom() - total_h - 8.0),
            ),
            DockEdge::Left => (
                anchor_rect.right() + clearance,
                (anchor_rect.y + anchor_rect.height * 0.5 - total_h * 0.5).clamp(
                    dip_bounds.y + 8.0,
                    (dip_bounds.bottom() - total_h - 8.0).max(8.0),
                ),
            ),
            DockEdge::Right => (
                (anchor_rect.x - clearance - total_w).max(dip_bounds.x + 8.0),
                (anchor_rect.y + anchor_rect.height * 0.5 - total_h * 0.5).clamp(
                    dip_bounds.y + 8.0,
                    (dip_bounds.bottom() - total_h - 8.0).max(8.0),
                ),
            ),
        };

        let win_rect = RectF::new(x.round(), y.round(), total_w.round(), total_h.round());
        if let Some(ref mut t) = self.state.target {
            t.resize(win_rect.width as u32, win_rect.height as u32);
        }
        apply_window_backdrop(
            self.hwnd,
            BackdropKind::Acrylic,
            self.state.tokens.is_dark,
            CornerKind::Round,
        );
        self.state.win_rect = win_rect.scaled(sc);
        show_window_topmost(self.hwnd, win_rect.scaled(sc), false);
        unsafe {
            SetTimer(self.hwnd, TIMER_TRACK, 50, None);
        }

        for (i, w) in windows.iter().take(count).enumerate() {
            let cx = pad + i as f32 * (card_w + gap);
            let cy = pad;
            let card_rect = RectF::new(cx, cy, card_w, card_h);
            let close_rect = RectF::new(cx + card_w - 24.0, cy + 4.0, 20.0, 20.0);
            let thumb_rect = RectF::new(cx + 6.0, cy + 28.0, card_w - 12.0, card_h - 34.0);
            let src_hwnd = HWND(w.hwnd_raw as *mut core::ffi::c_void);
            let thumb = LiveThumbnail::register(self.hwnd, src_hwnd);
            if let Some(ref th) = thumb {
                th.update(thumb_rect.scaled(sc), 255, true);
            }
            self.state.cards.push(PreviewCard {
                win: w.clone(),
                _thumb: thumb,
                card_rect,
                close_rect,
            });
        }
        self.state.visible = true;
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn hide(&mut self) {
        close_preview(&mut self.state);
    }

    pub fn is_cursor_over(&self) -> bool {
        self.state.visible && is_cursor_over_hwnd(self.hwnd)
    }
}

fn hide_peek(st: &mut PreviewState) {
    st.peek_thumb = None;
    st.peek_target_hwnd = None;
    if !st.peek_hwnd.0.is_null() {
        hide_window(st.peek_hwnd);
    }
}

fn show_peek(st: &mut PreviewState, win: &TrackedWindow) {
    if st.peek_hwnd.0.is_null() {
        return;
    }
    let src = HWND(win.hwnd_raw as *mut core::ffi::c_void);
    let mut rc = RECT::default();
    let iconic = unsafe { IsIconic(src).as_bool() };
    let got_rect = !iconic && unsafe { GetWindowRect(src, &mut rc).is_ok() };
    let (px, py, pw, ph) = if got_rect && (rc.right - rc.left) > 40 && (rc.bottom - rc.top) > 40 {
        (rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top)
    } else {
        let wa = st.mon_work_area;
        (
            wa.x.round() as i32,
            wa.y.round() as i32,
            wa.width.round().max(320.0) as i32,
            wa.height.round().max(240.0) as i32,
        )
    };
    st.peek_thumb = None;
    let thumb = LiveThumbnail::register(st.peek_hwnd, src);
    if let Some(ref th) = thumb {
        unsafe {
            let _ = SetWindowPos(
                st.peek_hwnd,
                HWND_TOPMOST,
                px,
                py,
                pw,
                ph,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            // Keep the preview popup above the Aero Peek overlay.
            let _ = SetWindowPos(
                st.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        th.update(RectF::new(0.0, 0.0, pw as f32, ph as f32), 235, true);
        st.peek_thumb = thumb;
        st.peek_target_hwnd = Some(win.hwnd_raw);
    }
}

fn close_preview(st: &mut PreviewState) {
    hide_peek(st);
    st.hover_started = None;
    if st.visible {
        st.cards.clear();
        st.visible = false;
        st.outside_since = None;
        unsafe {
            let _ = KillTimer(st.hwnd, TIMER_TRACK);
        }
        hide_window(st.hwnd);
    }
}

/// True while the cursor is on the app icon, on the preview, or in the gap between
/// them (but not on other dock items beside the icon).
fn cursor_in_corridor(st: &PreviewState) -> bool {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return true;
    }
    let (x, y) = (pt.x as f32, pt.y as f32);
    let a = st.anchor;
    let w = st.win_rect;
    if a.contains(x, y) || w.contains(x, y) {
        return true;
    }
    let bx = a.x.min(w.x);
    let by = a.y.min(w.y);
    let bbox = RectF::new(
        bx,
        by,
        a.right().max(w.right()) - bx,
        a.bottom().max(w.bottom()) - by,
    );
    if !bbox.contains(x, y) {
        return false;
    }
    // Exclude the dock band (the row/column the icon sits in) outside the icon itself.
    let stacked_vertically = w.bottom() <= a.y || w.y >= a.bottom();
    if stacked_vertically {
        !(y >= a.y && y <= a.bottom())
    } else {
        !(x >= a.x && x <= a.right())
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PreviewState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_TIMER if wparam.0 == TIMER_TRACK => {
            if !st.visible {
                let _ = KillTimer(hwnd, TIMER_TRACK);
                hide_peek(st);
            } else if st.menu_open {
                st.outside_since = None;
            } else if cursor_in_corridor(st) {
                st.outside_since = None;
                if let (Some(idx), Some(started)) = (st.hover_idx, st.hover_started) {
                    if started.elapsed().as_millis() >= AERO_PEEK_DELAY_MS {
                        if let Some(w) = st.cards.get(idx).map(|c| c.win.clone()) {
                            if st.peek_target_hwnd != Some(w.hwnd_raw) {
                                show_peek(st, &w);
                            }
                        }
                    }
                } else {
                    hide_peek(st);
                }
            } else {
                hide_peek(st);
                let since = *st.outside_since.get_or_insert_with(std::time::Instant::now);
                if since.elapsed().as_millis() >= HIDE_GRACE_MS {
                    close_preview(st);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / crate::ui::window_base::window_scale(hwnd);
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32
                / crate::ui::window_base::window_scale(hwnd);
            let mut h_card = None;
            let mut h_close = None;
            for (i, c) in st.cards.iter().enumerate() {
                if c.close_rect.contains(px, py) {
                    h_close = Some(i);
                    h_card = Some(i);
                    break;
                } else if c.card_rect.contains(px, py) {
                    h_card = Some(i);
                    break;
                }
            }
            if st.hover_idx != h_card {
                st.hover_started = h_card.map(|_| std::time::Instant::now());
                hide_peek(st);
            }
            if st.hover_idx != h_card || st.hover_close_idx != h_close {
                st.hover_idx = h_card;
                st.hover_close_idx = h_close;
                let sc = st.scale_factor.max(1.0);
                for (i, c) in st.cards.iter().enumerate() {
                    if let Some(ref th) = c._thumb {
                        let thumb_rect = RectF::new(
                            c.card_rect.x + 6.0,
                            c.card_rect.y + 28.0,
                            c.card_rect.width - 12.0,
                            c.card_rect.height - 34.0,
                        )
                        .scaled(sc);
                        let alpha = if h_card.is_none() || h_card == Some(i) {
                            255
                        } else {
                            195
                        };
                        th.update(thumb_rect, alpha, true);
                    }
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / crate::ui::window_base::window_scale(hwnd);
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32
                / crate::ui::window_base::window_scale(hwnd);
            if let Some(i) = st.cards.iter().position(|c| c.card_rect.contains(px, py)) {
                let target_hwnd = st.cards[i].win.hwnd_raw;
                hide_peek(st);
                st.menu_open = true;
                if let Ok(menu) = CreatePopupMenu() {
                    let topmost = is_window_topmost(target_hwnd);
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING,
                        1,
                        &HSTRING::from(st.loc.get_or("RestoreWindow", "Restore")),
                    );
                    let _ = AppendMenuW(
                        menu,
                        if topmost {
                            MF_STRING | MF_CHECKED
                        } else {
                            MF_STRING
                        },
                        2,
                        &HSTRING::from(st.loc.get_or("AlwaysOnTop", "Always on Top")),
                    );
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING,
                        3,
                        &HSTRING::from(st.loc.get_or("SnapLeft", "Snap Left")),
                    );
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING,
                        4,
                        &HSTRING::from(st.loc.get_or("SnapRight", "Snap Right")),
                    );
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING,
                        5,
                        &HSTRING::from(st.loc.get_or("MaximizeWindow", "Maximize")),
                    );
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING,
                        6,
                        &HSTRING::from(st.loc.get_or("MinimizeWindow", "Minimize")),
                    );
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    let _ = AppendMenuW(
                        menu,
                        MF_STRING,
                        7,
                        &HSTRING::from(st.loc.get_or("CloseWindow", "Close Window")),
                    );
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    force_foreground(hwnd);
                    let cmd = TrackPopupMenuEx(
                        menu,
                        (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                        pt.x,
                        pt.y,
                        hwnd,
                        None,
                    );
                    let _ = DestroyMenu(menu);
                    st.menu_open = false;
                    match cmd.0 {
                        1 => {
                            activate_or_toggle_window(target_hwnd, false);
                            close_preview(st);
                        }
                        2 => {
                            toggle_window_always_on_top(target_hwnd);
                        }
                        3 => {
                            snap_window_half(target_hwnd, st.mon_work_area, true);
                            close_preview(st);
                        }
                        4 => {
                            snap_window_half(target_hwnd, st.mon_work_area, false);
                            close_preview(st);
                        }
                        5 => {
                            toggle_maximize_window(target_hwnd);
                            close_preview(st);
                        }
                        6 => {
                            let _ = ShowWindow(
                                HWND(target_hwnd as *mut core::ffi::c_void),
                                SW_MINIMIZE,
                            );
                            close_preview(st);
                        }
                        7 => {
                            close_window(target_hwnd);
                            st.all_windows.retain(|w| w.hwnd_raw != target_hwnd);
                            st.cards.retain(|c| c.win.hwnd_raw != target_hwnd);
                            if st.cards.is_empty() {
                                close_preview(st);
                            } else {
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                        _ => {}
                    }
                } else {
                    st.menu_open = false;
                }
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / crate::ui::window_base::window_scale(hwnd);
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32
                / crate::ui::window_base::window_scale(hwnd);
            for i in 0..st.cards.len() {
                if st.cards[i].card_rect.contains(px, py) {
                    let h = st.cards[i].win.hwnd_raw;
                    close_window(h);
                    st.all_windows.retain(|w| w.hwnd_raw != h);
                    st.cards.remove(i);
                    if st.cards.is_empty() {
                        st.visible = false;
                        hide_window(hwnd);
                    } else {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    return LRESULT(0);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if st.all_windows.len() > 6 {
                let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
                let max_off = st.all_windows.len().saturating_sub(6);
                let next = if delta < 0.0 {
                    (st.scroll_offset + 1).min(max_off)
                } else {
                    st.scroll_offset.saturating_sub(1)
                };
                if next != st.scroll_offset {
                    st.scroll_offset = next;
                    let rects: Vec<RectF> = st.cards.iter().map(|c| c.card_rect).collect();
                    let closes: Vec<RectF> = st.cards.iter().map(|c| c.close_rect).collect();
                    let sc = st.scale_factor.max(1.0);
                    st.cards.clear();
                    for (i, w) in st
                        .all_windows
                        .iter()
                        .skip(next)
                        .take(rects.len())
                        .enumerate()
                    {
                        let card_rect = rects[i];
                        let close_rect = closes[i];
                        let thumb_rect = RectF::new(
                            card_rect.x + 6.0,
                            card_rect.y + 28.0,
                            card_rect.width - 12.0,
                            card_rect.height - 34.0,
                        );
                        let src_hwnd = HWND(w.hwnd_raw as *mut core::ffi::c_void);
                        let thumb = LiveThumbnail::register(hwnd, src_hwnd);
                        if let Some(ref th) = thumb {
                            th.update(thumb_rect.scaled(sc), 255, true);
                        }
                        st.cards.push(PreviewCard {
                            win: w.clone(),
                            _thumb: thumb,
                            card_rect,
                            close_rect,
                        });
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / crate::ui::window_base::window_scale(hwnd);
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32
                / crate::ui::window_base::window_scale(hwnd);
            for i in 0..st.cards.len() {
                if st.cards[i].close_rect.contains(px, py) {
                    let h = st.cards[i].win.hwnd_raw;
                    close_window(h);
                    st.cards.remove(i);
                    if st.cards.is_empty() {
                        st.visible = false;
                        hide_window(hwnd);
                    } else {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    return LRESULT(0);
                } else if st.cards[i].card_rect.contains(px, py) {
                    let h = st.cards[i].win.hwnd_raw;
                    activate_or_toggle_window(h, false);
                    st.cards.clear();
                    st.visible = false;
                    hide_window(hwnd);
                    return LRESULT(0);
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
            st.cards.clear();
            st.visible = false;
            hide_window(hwnd);
            LRESULT(0)
        }
        WM_SYSKEYDOWN if wparam.0 as u16 == VK_F4.0 => {
            if let Some(idx) = st.hover_idx {
                if idx < st.cards.len() {
                    let h = st.cards[idx].win.hwnd_raw;
                    close_window(h);
                    st.cards.remove(idx);
                    if st.cards.is_empty() {
                        st.visible = false;
                        hide_window(hwnd);
                    } else {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint_preview(st);
            let _ = EndPaint(hwnd, &ps);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_preview(st: &mut PreviewState) {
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

    let font = st.tokens.interface_font.clone();
    for (i, card) in st.cards.iter().enumerate() {
        let hovered = st.hover_idx == Some(i);
        let bg = if hovered {
            st.tokens.widget_card_hover
        } else {
            st.tokens.widget_card
        };
        if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bg), None) {
            let rr = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                rect: d2d_rect(
                    card.card_rect.x,
                    card.card_rect.y,
                    card.card_rect.width,
                    card.card_rect.height,
                ),
                radiusX: 10.0,
                radiusY: 10.0,
            };
            rt.FillRoundedRectangle(&rr, &br);
            if hovered {
                if let Ok(acc) = rt.CreateSolidColorBrush(&d2d_color(st.tokens.accent), None) {
                    rt.DrawRoundedRectangle(&rr, &acc, 1.5, None);
                }
            }
        }

        draw_text(
            &mut st.ctx,
            &rt,
            &card.win.title,
            RectF::new(
                card.card_rect.x + 8.0,
                card.card_rect.y + 4.0,
                card.card_rect.width - 34.0,
                20.0,
            ),
            &font,
            11.5,
            TextWeight::SemiBold,
            TextAlign::Leading,
            st.tokens.text_primary,
        );

        let close_col = if st.hover_close_idx == Some(i) {
            st.tokens.danger
        } else {
            st.tokens.text_secondary
        };
        draw_glyph(
            &st.ctx.d2d_factory,
            &rt,
            card.close_rect,
            GlyphKind::Close,
            close_col,
        );
    }

    if rt.EndDraw(None, None).is_err() {
        if let Some(t) = st.target.as_mut() {
            t.release();
        }
    }
}
