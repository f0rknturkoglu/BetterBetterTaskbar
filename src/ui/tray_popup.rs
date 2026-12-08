use crate::config::{AppSettings, Localization, SurfaceKind};
use crate::layout::RectF;
use crate::platform::backdrop::{apply_window_backdrop, BackdropKind, CornerKind};
use crate::platform::monitors::MonitorInfoData;
use crate::platform::tray::{
    discover_tray_apps, open_tray_app_context_menu, terminate_process_by_pid,
    trigger_native_tray_context_menu, TrayAppItem,
};
use crate::render::engine::{
    d2d_color, d2d_rect, IconCache, RenderContext, TextAlign, TextWeight, WindowTarget,
};
use crate::render::primitives::{draw_button_bg, draw_flyout_surface, draw_glyph, GlyphKind};
use crate::theme::{ColorRgba, ThemeTokens};
use crate::ui::window_base::{
    create_popup_window, draw_text, hide_window, register_class, show_window_topmost,
};
use std::sync::mpsc::Sender;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ValidateRect, PAINTSTRUCT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DefWindowProcW, DestroyMenu, GetCursorPos, GetWindowLongPtrW,
    SetWindowLongPtrW, TrackPopupMenuEx, CREATESTRUCTW, GWLP_USERDATA, MF_SEPARATOR, MF_STRING,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_ACTIVATE, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCCREATE, WM_PAINT, WM_RBUTTONUP,
};

const TRAY_POPUP_CLASS: &str = "BBTaskbar_TrayPopup";

pub enum TrayPopupAction {
    TogglePin(String),
}

struct TrayPopupState {
    items: Vec<TrayAppItem>,
    scroll_offset: usize,
    confirm_kill_pid: Option<u32>,
    tokens: ThemeTokens,
    settings: AppSettings,
    loc: Localization,
    target: Option<WindowTarget>,
    ctx: RenderContext,
    tx: Sender<TrayPopupAction>,
    visible: bool,
    icons: IconCache,
    hover: Option<(f32, f32)>,
    width: f32,
    menu_open: bool,
    last_anchor: Option<RectF>,
}

const MAX_ROWS: usize = 10;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

pub struct TrayPopupWindow {
    pub hwnd: HWND,
    state: Box<TrayPopupState>,
}

impl TrayPopupWindow {
    pub fn new(
        settings: &AppSettings,
        tokens: &ThemeTokens,
        tx: Sender<TrayPopupAction>,
    ) -> Option<Self> {
        register_class(TRAY_POPUP_CLASS, Some(wnd_proc));
        let ctx = RenderContext::new().ok()?;
        let mut state = Box::new(TrayPopupState {
            items: Vec::new(),
            scroll_offset: 0,
            confirm_kill_pid: None,
            tokens: tokens.clone(),
            settings: settings.clone(),
            loc: Localization::new(&settings.language),
            target: None,
            ctx,
            tx,
            visible: false,
            icons: IconCache::new(32),
            hover: None,
            width: 320.0,
            menu_open: false,
            last_anchor: None,
        });
        let ptr = (&mut *state as *mut TrayPopupState) as isize;
        let hwnd = create_popup_window(
            TRAY_POPUP_CLASS,
            "BBTaskbar System Tray",
            RectF::new(-4000.0, -4000.0, 280.0, 220.0),
            false,
            false,
            ptr,
        )?;
        state.target = state.ctx.create_hwnd_target(hwnd, 280, 220);
        Some(Self { hwnd, state })
    }

    pub fn is_visible(&self) -> bool {
        self.state.visible
    }

    pub fn hide(&mut self) {
        if self.state.visible {
            self.state.visible = false;
            crate::ui::window_base::light_dismiss_unwatch(self.hwnd);
            hide_window(self.hwnd);
        }
    }

    pub fn toggle(
        &mut self,
        anchor: RectF,
        monitors: &[MonitorInfoData],
        settings: &AppSettings,
        tokens: &ThemeTokens,
    ) {
        if self.state.visible
            && self
                .state
                .last_anchor
                .is_some_and(|a| (a.y - anchor.y).abs() < 60.0)
        {
            self.hide();
            return;
        }
        self.state.settings = settings.clone();
        self.state.tokens = tokens.clone();
        self.state.loc.set_language(&settings.language);
        self.state.confirm_kill_pid = None;
        self.state.scroll_offset = 0;
        self.state.items = discover_tray_apps(std::process::id());
        let rows = self.state.items.len().clamp(1, MAX_ROWS) as f32;
        let w = 320.0;
        let h = HEADER_H + rows * ROW_H + 6.0;
        self.state.width = w;
        self.state.hover = None;
        self.state.last_anchor = Some(anchor);
        let rect =
            crate::ui::window_base::anchor_flyout_rect(anchor, monitors, settings.edge, w, h);
        if let Some(ref mut t) = self.state.target {
            t.resize(w as u32, h as u32);
        }
        self.state.visible = true;
        apply_window_backdrop(
            self.hwnd,
            BackdropKind::Acrylic,
            tokens.is_dark,
            CornerKind::Round,
        );
        show_window_topmost(self.hwnd, rect, true);
        crate::ui::window_base::light_dismiss_watch(self.hwnd, Some(anchor));
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }
}

/// Layout of the tray list (DIP).
const HEADER_H: f32 = 40.0;
const ROW_H: f32 = 40.0;
const PAD: f32 = 8.0;

/// Row / pin-button / close-button rects for item `i` in a popup of width `w`.
fn row_rects(i: usize, w: f32) -> (RectF, RectF, RectF) {
    let y = HEADER_H + i as f32 * ROW_H;
    let row = RectF::new(PAD, y, w - PAD * 2.0, ROW_H - 4.0);
    let btn = 28.0;
    let by = row.y + (row.height - btn) * 0.5;
    let close = RectF::new(row.right() - 6.0 - btn, by, btn, btn);
    let pin = RectF::new(close.x - 2.0 - btn, by, btn, btn);
    (row, pin, close)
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TrayPopupState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;
    let sc = crate::ui::window_base::window_scale(hwnd);
    let px = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
    let width = st.width;

    match msg {
        m if (m == WM_ACTIVATE && (wparam.0 & 0xFFFF) == 0)
            || m == crate::ui::window_base::WM_APP_LIGHT_DISMISS =>
        {
            if st.menu_open {
                return LRESULT(0);
            }
            st.visible = false;
            crate::ui::window_base::light_dismiss_unwatch(hwnd);
            hide_window(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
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
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            st.hover = None;
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if st.items.len() > MAX_ROWS {
                let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
                let max_scroll = st.items.len().saturating_sub(MAX_ROWS);
                let next = if delta < 0.0 {
                    (st.scroll_offset + 2).min(max_scroll)
                } else {
                    st.scroll_offset.saturating_sub(2)
                };
                if next != st.scroll_offset {
                    st.scroll_offset = next;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let max_scroll = st.items.len().saturating_sub(MAX_ROWS);
            st.scroll_offset = st.scroll_offset.min(max_scroll);
            let visible_count = st
                .items
                .len()
                .saturating_sub(st.scroll_offset)
                .min(MAX_ROWS);
            for vis_i in 0..visible_count {
                let idx = st.scroll_offset + vis_i;
                let (row, pin, close) = row_rects(vis_i, width);
                if !row.contains(px, py) {
                    continue;
                }
                let Some(item) = st.items.get(idx).cloned() else {
                    break;
                };
                if close.contains(px, py) {
                    // First click arms, second click ends the process.
                    if st.confirm_kill_pid == Some(item.pid) {
                        let _ = terminate_process_by_pid(item.pid);
                        st.items.remove(idx);
                        st.scroll_offset = st
                            .scroll_offset
                            .min(st.items.len().saturating_sub(MAX_ROWS));
                        st.confirm_kill_pid = None;
                    } else {
                        st.confirm_kill_pid = Some(item.pid);
                    }
                } else if pin.contains(px, py) {
                    let _ = st.tx.send(TrayPopupAction::TogglePin(item.id.clone()));
                    // Reflect the change immediately.
                    if let Some(p) = st
                        .settings
                        .pinned_tray_icons
                        .iter()
                        .position(|p| p == &item.id)
                    {
                        st.settings.pinned_tray_icons.remove(p);
                    } else {
                        st.settings.pinned_tray_icons.push(item.id.clone());
                    }
                } else {
                    crate::platform::tray::activate_tray_app(item.pid, &item.exe_path);
                    st.visible = false;
                    hide_window(hwnd);
                    return LRESULT(0);
                }
                let _ = InvalidateRect(hwnd, None, false);
                break;
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let max_scroll = st.items.len().saturating_sub(MAX_ROWS);
            st.scroll_offset = st.scroll_offset.min(max_scroll);
            let visible_count = st
                .items
                .len()
                .saturating_sub(st.scroll_offset)
                .min(MAX_ROWS);
            for vis_i in 0..visible_count {
                let idx = st.scroll_offset + vis_i;
                if row_rects(vis_i, width).0.contains(px, py) {
                    if let Some(item) = st.items.get(idx).cloned() {
                        let shift_down = windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(
                            windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT.0 as i32,
                        ) < 0;
                        if !shift_down && item.callback_msg != 0 && item.hwnd_raw != 0 {
                            let mut pt = windows::Win32::Foundation::POINT::default();
                            let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
                            st.visible = false;
                            crate::ui::window_base::light_dismiss_unwatch(hwnd);
                            hide_window(hwnd);
                            let _ = trigger_native_tray_context_menu(&item, pt.x, pt.y);
                            return LRESULT(0);
                        }
                        let is_pinned = st.settings.pinned_tray_icons.iter().any(|p| p == &item.id);
                        st.menu_open = true;
                        let cmd = show_tray_context_menu(hwnd, &st.loc, &item, is_pinned);
                        st.menu_open = false;
                        match cmd {
                            1 => {
                                crate::platform::tray::activate_tray_app(item.pid, &item.exe_path);
                                st.visible = false;
                                crate::ui::window_base::light_dismiss_unwatch(hwnd);
                                hide_window(hwnd);
                            }
                            2 => {
                                open_tray_app_context_menu(item.hwnd_raw);
                            }
                            3 => {
                                let _ = st.tx.send(TrayPopupAction::TogglePin(item.id.clone()));
                                if let Some(p) = st
                                    .settings
                                    .pinned_tray_icons
                                    .iter()
                                    .position(|p| p == &item.id)
                                {
                                    st.settings.pinned_tray_icons.remove(p);
                                } else {
                                    st.settings.pinned_tray_icons.push(item.id.clone());
                                }
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            4 => {
                                if !item.exe_path.is_empty() {
                                    crate::platform::windows::open_file_location(&item.exe_path);
                                }
                            }
                            5 => {
                                let exe = item.exe_path.clone();
                                if terminate_process_by_pid(item.pid) && !exe.is_empty() {
                                    crate::platform::windows::launch_app(&exe);
                                }
                                st.visible = false;
                                crate::ui::window_base::light_dismiss_unwatch(hwnd);
                                hide_window(hwnd);
                            }
                            6 if terminate_process_by_pid(item.pid) => {
                                if idx < st.items.len() {
                                    st.items.remove(idx);
                                }
                                st.scroll_offset = st
                                    .scroll_offset
                                    .min(st.items.len().saturating_sub(MAX_ROWS));
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            _ => {}
                        }
                    }
                    break;
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint_tray_popup(st);
            let _ = EndPaint(hwnd, &ps);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_tray_popup(st: &mut TrayPopupState) {
    let Some(ref mut target) = st.target else {
        return;
    };
    let Some(rt) = target.rt() else {
        return;
    };
    let sz = rt.GetSize();
    rt.BeginDraw();
    rt.Clear(Some(&d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.0))));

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
    let fg = st.tokens.text_primary;
    let fg2 = st.tokens.text_secondary;
    let hover = st.hover;
    let is_hover = |r: RectF| hover.is_some_and(|(x, y)| r.contains(x, y));

    draw_text(
        &mut st.ctx,
        &rt,
        st.loc.get_or("BackgroundAppsTitle", "Background apps"),
        RectF::new(16.0, 6.0, sz.width - 32.0, 30.0),
        &font,
        13.0,
        TextWeight::SemiBold,
        TextAlign::Leading,
        fg,
    );
    draw_text(
        &mut st.ctx,
        &rt,
        &format!("{}", st.items.len()),
        RectF::new(16.0, 6.0, sz.width - 32.0, 30.0),
        &font,
        12.0,
        TextWeight::Normal,
        TextAlign::Trailing,
        fg2,
    );

    if st.items.is_empty() {
        draw_text(
            &mut st.ctx,
            &rt,
            st.loc
                .get_or("NoBgApps", "No apps are running in the background"),
            RectF::new(16.0, HEADER_H, sz.width - 32.0, 32.0),
            &font,
            12.0,
            TextWeight::Normal,
            TextAlign::Center,
            fg2,
        );
    }

    let max_scroll = st.items.len().saturating_sub(MAX_ROWS);
    st.scroll_offset = st.scroll_offset.min(max_scroll);
    let items: Vec<TrayAppItem> = st
        .items
        .iter()
        .skip(st.scroll_offset)
        .take(MAX_ROWS)
        .cloned()
        .collect();
    let confirm_text = st
        .loc
        .get_or("ConfirmEndApp", "Click × again to end this app")
        .to_string();
    for (i, item) in items.iter().enumerate() {
        let (row, pin, close) = row_rects(i, sz.width);
        let row_hover = is_hover(row);
        if row_hover {
            draw_button_bg(&rt, row, st.tokens.widget_card_hover, false);
        }

        // App icon
        let isz = 22.0;
        let ir = RectF::new(row.x + 10.0, row.y + (row.height - isz) * 0.5, isz, isz);
        let mut drawn = false;
        if !item.exe_path.is_empty() {
            if let Some(px) = st.icons.get_or_load_exe_icon(&item.exe_path, None).cloned() {
                if let Some(t) = st.target.as_mut() {
                    let key = format!("icon:{}", item.exe_path.to_lowercase());
                    if let Some(bmp) =
                        t.upload_bgra_bitmap(&key, px.width, px.height, &px.bgra_premul)
                    {
                        rt.DrawBitmap(
                            &bmp,
                            Some(&d2d_rect(ir.x, ir.y, isz, isz)),
                            1.0,
                            windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                        drawn = true;
                    }
                }
            }
        }
        if !drawn {
            draw_glyph(&st.ctx.d2d_factory, &rt, ir, GlyphKind::Document, fg2);
        }

        let confirm = st.confirm_kill_pid == Some(item.pid);
        let text_w = pin.x - 8.0 - (ir.right() + 10.0);
        draw_text(
            &mut st.ctx,
            &rt,
            if confirm {
                confirm_text.as_str()
            } else {
                &item.title
            },
            RectF::new(ir.right() + 10.0, row.y, text_w, row.height),
            &font,
            12.5,
            if confirm {
                TextWeight::SemiBold
            } else {
                TextWeight::Normal
            },
            TextAlign::Leading,
            if confirm { st.tokens.danger } else { fg },
        );

        // Pin and close buttons (visible on hover, always for pinned / armed rows).
        let pinned = st.settings.pinned_tray_icons.iter().any(|p| p == &item.id);
        if row_hover || pinned || confirm {
            if is_hover(pin) {
                draw_button_bg(&rt, pin, st.tokens.widget_card_hover, true);
            }
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(pin.x + 7.0, pin.y + 7.0, 14.0, 14.0),
                if pinned {
                    GlyphKind::PinFilled
                } else {
                    GlyphKind::Pin
                },
                if pinned { st.tokens.accent } else { fg2 },
            );
        }
        if row_hover || confirm {
            let close_bg = if confirm {
                st.tokens.danger
            } else if is_hover(close) {
                st.tokens.widget_card_hover
            } else {
                ColorRgba::new(0.0, 0.0, 0.0, 0.0)
            };
            draw_button_bg(&rt, close, close_bg, true);
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(close.x + 8.0, close.y + 8.0, 12.0, 12.0),
                GlyphKind::Close,
                if confirm {
                    ColorRgba::new(1.0, 1.0, 1.0, 1.0)
                } else {
                    fg2
                },
            );
        }
        if st.items.len() > MAX_ROWS {
            let track_h = MAX_ROWS as f32 * ROW_H - 8.0;
            let thumb_h = (track_h * (MAX_ROWS as f32 / st.items.len() as f32)).max(24.0);
            let frac = st.scroll_offset as f32 / (st.items.len() - MAX_ROWS).max(1) as f32;
            let ty = HEADER_H + 2.0 + (track_h - thumb_h) * frac;
            draw_button_bg(
                &rt,
                RectF::new(sz.width - 5.0, ty, 3.0, thumb_h),
                fg2.with_alpha(0.45),
                true,
            );
        }
    }

    if rt.EndDraw(None, None).is_err() {
        if let Some(t) = st.target.as_mut() {
            t.release();
        }
    }
}

unsafe fn show_tray_context_menu(
    hwnd: HWND,
    loc: &Localization,
    item: &TrayAppItem,
    is_pinned: bool,
) -> i32 {
    let Ok(hmenu) = CreatePopupMenu() else {
        return 0;
    };
    let append_item = |id: usize, text: &str| {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = AppendMenuW(hmenu, MF_STRING, id, windows::core::PCWSTR(wide.as_ptr()));
    };

    append_item(
        1,
        &format!(
            "{} — {}",
            loc.get_or("TrayMenuOpen", "Open / Activate"),
            item.title
        ),
    );
    if item.hwnd_raw != 0 {
        append_item(2, loc.get_or("TrayMenuNative", "Native Tray Menu (Win32)"));
    }
    let pin_label = if is_pinned {
        loc.get_or("TrayMenuUnpin", "Unpin from Taskbar")
    } else {
        loc.get_or("TrayMenuPin", "Pin to Taskbar")
    };
    append_item(3, pin_label);
    if !item.exe_path.is_empty() {
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
        append_item(4, loc.get_or("TrayMenuFolder", "Open File Location"));
        append_item(5, loc.get_or("TrayMenuRestart", "Restart App"));
    }
    let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
    append_item(6, loc.get_or("TrayMenuKill", "End Process"));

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
    cmd.0
}
