//! macOS-style "fan" for folder stacks: clicking a stack in the dock fans its newest
//! items upward along a gentle curve, each icon with a name pill, plus an
//! "Open in Explorer" entry at the top.

use crate::config::DockEdge;
use crate::layout::RectF;
use crate::platform::backdrop::{apply_window_backdrop, strip_dwm_frame, BackdropKind, CornerKind};
use crate::platform::shell::{open_folder, open_url};
use crate::render::engine::{
    d2d_color, d2d_rect, IconCache, RenderContext, TextAlign, TextWeight, WindowTarget,
};
use crate::render::primitives::{draw_glyph, GlyphKind};
use crate::theme::{ColorRgba, ThemeTokens};
use crate::ui::window_base::{
    create_popup_window, draw_text, force_foreground, hide_window, register_class, scale_at_point,
    show_window_topmost, window_scale,
};
use std::path::PathBuf;
use std::time::{Instant, SystemTime};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ValidateRect, PAINTSTRUCT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetWindowLongPtrW, KillTimer, SetTimer, SetWindowLongPtrW, CREATESTRUCTW,
    GWLP_USERDATA, WM_ACTIVATE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_NCCREATE, WM_PAINT, WM_TIMER,
};

const STACK_CLASS: &str = "BBTaskbar_StackFan";
const TIMER_ANIM: usize = 1;
const MAX_ITEMS: usize = 9;
/// Vertical distance between fan items (DIP).
const STEP: f32 = 54.0;
const ICON: f32 = 42.0;
const WIDTH: f32 = 420.0;
const OPEN_MS: f32 = 260.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum FanAction {
    /// A real file/folder: open it, or drag it out.
    OpenFile,
    OpenFolder,
    OpenRecycleBin,
    EmptyRecycleBin,
}

struct FanItem {
    name: String,
    path: PathBuf,
    is_folder_link: bool,
    action: FanAction,
    /// Secondary text shown in the pill ("5m ago").
    detail: String,
}

/// Key used for the recycle-bin fan (instead of a folder path).
pub const RECYCLE_KEY: &str = "::recyclebin";

fn ago(t: SystemTime) -> String {
    let s = SystemTime::now()
        .duration_since(t)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{}m ago", s / 60),
        3600..=86_399 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86_400),
    }
}

struct StackState {
    hwnd: HWND,
    folder: String,
    items: Vec<FanItem>,
    tokens: ThemeTokens,
    edge: DockEdge,
    target: Option<WindowTarget>,
    ctx: RenderContext,
    icons: IconCache,
    opened_at: Instant,
    hover: Option<usize>,
    /// Item hit rects in DIP client coordinates, index-aligned with `items`.
    hit: Vec<RectF>,
    visible: bool,
    /// When/for which folder the fan last closed (to swallow the closing click).
    closed_at: Option<(Instant, String)>,
    /// Left press on an item, for dragging it out of the fan.
    press: Option<(usize, f32, f32)>,
}

pub struct StackPopup {
    pub hwnd: HWND,
    state: Box<StackState>,
}

impl StackPopup {
    pub fn new(tokens: &ThemeTokens) -> Option<Self> {
        register_class(STACK_CLASS, Some(wnd_proc));
        let ctx = RenderContext::new().ok()?;
        let mut state = Box::new(StackState {
            hwnd: HWND::default(),
            folder: String::new(),
            items: Vec::new(),
            tokens: tokens.clone(),
            edge: DockEdge::Bottom,
            target: None,
            ctx,
            icons: IconCache::new(48),
            opened_at: Instant::now(),
            hover: None,
            hit: Vec::new(),
            visible: false,
            closed_at: None,
            press: None,
        });
        let ptr = (&mut *state as *mut StackState) as isize;
        let hwnd = create_popup_window(
            STACK_CLASS,
            "BBTaskbar Stack",
            RectF::new(-4000.0, -4000.0, WIDTH, 200.0),
            false,
            false,
            ptr,
        )?;
        state.hwnd = hwnd;
        state.target = state.ctx.create_hwnd_target(hwnd, WIDTH as u32, 200);
        apply_window_backdrop(hwnd, BackdropKind::None, tokens.is_dark, CornerKind::Square);
        strip_dwm_frame(hwnd);
        Some(Self { hwnd, state })
    }

    pub fn is_open_for(&self, folder: &str) -> bool {
        self.state.visible && self.state.folder.eq_ignore_ascii_case(folder)
    }

    /// True right after the fan closed for `folder` — i.e. the click that closed it
    /// (focus moved to the dock) is the same click now asking to toggle it.
    pub fn just_closed_for(&self, folder: &str) -> bool {
        self.state
            .closed_at
            .as_ref()
            .is_some_and(|(t, f)| f.eq_ignore_ascii_case(folder) && t.elapsed().as_millis() < 250)
    }

    /// Opens the fan for `folder`. `anchor` is the stack slot in physical screen pixels
    /// (spanning the bar thickness); the fan rises from it, away from the dock edge.
    pub fn open(
        &mut self,
        folder: &str,
        anchor: RectF,
        edge: DockEdge,
        monitors: &[crate::platform::monitors::MonitorInfoData],
        tokens: &ThemeTokens,
    ) {
        let st = &mut *self.state;
        st.folder = folder.to_string();
        st.tokens = tokens.clone();
        st.edge = edge;
        if folder == RECYCLE_KEY {
            st.items = crate::platform::shell::list_recycled_items(MAX_ITEMS - 1)
                .into_iter()
                .map(|r| FanItem {
                    name: r
                        .original
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| r.original.to_string_lossy().to_string()),
                    path: r.data_path,
                    is_folder_link: false,
                    action: FanAction::OpenRecycleBin,
                    detail: ago(r.deleted),
                })
                .collect();
            if !st.items.is_empty() {
                st.items.push(FanItem {
                    name: "Empty Recycle Bin…".into(),
                    path: PathBuf::new(),
                    is_folder_link: true,
                    action: FanAction::EmptyRecycleBin,
                    detail: String::new(),
                });
            }
            st.items.push(FanItem {
                name: "Open Recycle Bin".into(),
                path: PathBuf::new(),
                is_folder_link: true,
                action: FanAction::OpenRecycleBin,
                detail: String::new(),
            });
        } else {
            st.items = newest_entries(folder, MAX_ITEMS);
            st.items.push(FanItem {
                name: "Open in Explorer".into(),
                path: PathBuf::from(folder),
                is_folder_link: true,
                action: FanAction::OpenFolder,
                detail: String::new(),
            });
        }
        st.hover = None;
        st.hit.clear();
        st.closed_at = None;
        st.visible = false;

        let cx = anchor.x + anchor.width * 0.5;
        let cy = anchor.y + anchor.height * 0.5;
        let sc = scale_at_point(cx, cy);
        let h = STEP * st.items.len() as f32 + 24.0;
        let mon_bounds = monitors
            .iter()
            .find(|m| m.bounds.contains(cx, cy))
            .or_else(|| monitors.first())
            .map(|m| m.bounds)
            .unwrap_or(RectF::new(0.0, 0.0, 1920.0, 1080.0));
        // The fan's icon column sits over the stack icon and leans right as it rises.
        let col_x = WIDTH - 120.0;
        let (raw_x, raw_y) = match edge {
            DockEdge::Top => (cx - col_x * sc, anchor.bottom() + 6.0 * sc),
            DockEdge::Left => (anchor.right() + 6.0 * sc, cy - h * sc * 0.5),
            DockEdge::Right => (anchor.x - WIDTH * sc - 6.0 * sc, cy - h * sc * 0.5),
            DockEdge::Bottom => (cx - col_x * sc, anchor.y - h * sc - 6.0 * sc),
        };
        let pad = 8.0 * sc;
        let x = raw_x.clamp(
            mon_bounds.x + pad,
            (mon_bounds.right() - WIDTH * sc - pad).max(mon_bounds.x + pad),
        );
        let y = raw_y.clamp(
            mon_bounds.y + pad,
            (mon_bounds.bottom() - h * sc - pad).max(mon_bounds.y + pad),
        );
        let rect = RectF::new(x.round(), y.round(), (WIDTH * sc).round(), (h * sc).round());
        show_window_topmost(self.hwnd, rect, true);
        force_foreground(self.hwnd);
        if let Some(ref mut t) = st.target {
            t.resize(WIDTH as u32, h as u32);
        }
        st.opened_at = Instant::now();
        st.closed_at = None;
        st.visible = true;
        crate::ui::window_base::light_dismiss_watch(self.hwnd, Some(anchor));
        unsafe {
            SetTimer(self.hwnd, TIMER_ANIM, 15, None);
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn hide(&mut self) {
        close_internal(&mut self.state, false);
    }
}

fn close_internal(st: &mut StackState, record_closed_at: bool) {
    st.press = None;
    st.closed_at = if record_closed_at {
        Some((Instant::now(), st.folder.clone()))
    } else {
        None
    };
    if st.visible {
        st.visible = false;
        unsafe {
            let _ = KillTimer(st.hwnd, TIMER_ANIM);
        }
        crate::ui::window_base::light_dismiss_unwatch(st.hwnd);
        hide_window(st.hwnd);
    }
}

/// Newest entries of a folder (files and sub-folders), skipping hidden/system clutter.
fn newest_entries(folder: &str, max: usize) -> Vec<FanItem> {
    let Ok(rd) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut entries: Vec<(SystemTime, FanItem)> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if name.starts_with('.') || lower == "desktop.ini" || lower == "thumbs.db" {
                return None;
            }
            let md = e.metadata().ok()?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const HIDDEN: u32 = 0x2;
                const SYSTEM: u32 = 0x4;
                if md.file_attributes() & (HIDDEN | SYSTEM) != 0 {
                    return None;
                }
            }
            let t = md.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            Some((
                t,
                FanItem {
                    name,
                    path: e.path(),
                    is_folder_link: false,
                    action: FanAction::OpenFile,
                    detail: String::new(),
                },
            ))
        })
        .collect();
    entries.sort_by_key(|a| std::cmp::Reverse(a.0));
    entries.into_iter().take(max).map(|(_, i)| i).collect()
}

/// Starts a real shell drag & drop of `path`, exactly like dragging a file in Explorer:
/// it can be dropped on the dock's recycle bin, a folder, the desktop or any app.
fn start_shell_drag(hwnd: HWND, path: &std::path::Path) {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::{
        OleInitialize, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE,
    };
    use windows::Win32::UI::Shell::{
        BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop,
    };
    unsafe {
        let _ = OleInitialize(None);
        let wide = HSTRING::from(path.as_os_str());
        let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&wide, None) else {
            return;
        };
        let Ok(data) = item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) else {
            return;
        };
        let _ = SHDoDragDrop(
            hwnd,
            &data,
            None,
            DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK,
        );
    }
}

fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.2;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StackState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;
    match msg {
        WM_TIMER if wparam.0 == TIMER_ANIM => {
            let _ = InvalidateRect(hwnd, None, false);
            if st.opened_at.elapsed().as_secs_f32() * 1000.0
                > OPEN_MS + 30.0 * st.items.len() as f32
            {
                let _ = KillTimer(hwnd, TIMER_ANIM);
            }
            LRESULT(0)
        }
        m if m == crate::ui::window_base::WM_APP_LIGHT_DISMISS => {
            close_internal(st, true);
            LRESULT(0)
        }
        WM_ACTIVATE if (wparam.0 & 0xFFFF) == 0 => {
            if st.visible && st.opened_at.elapsed().as_millis() >= 200 {
                close_internal(st, true);
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 == 0x1B => {
            close_internal(st, true);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let sc = window_scale(hwnd);
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            st.press = st
                .hit
                .iter()
                .position(|r| r.contains(px, py))
                .filter(|&i| {
                    st.items
                        .get(i)
                        .is_some_and(|it| it.action == FanAction::OpenFile)
                })
                .map(|i| (i, px, py));
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let sc = window_scale(hwnd);
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            // Drag an item out of the fan (to the recycle bin, Explorer, an app...).
            if let Some((i, sx, sy)) = st.press {
                if ((px - sx).powi(2) + (py - sy).powi(2)).sqrt() > 6.0 {
                    st.press = None;
                    if let Some(item) = st.items.get(i) {
                        let path = item.path.clone();
                        start_shell_drag(hwnd, &path);
                    }
                    close_internal(st, false);
                    return LRESULT(0);
                }
            }
            let h = st.hit.iter().position(|r| r.contains(px, py));
            if h != st.hover {
                st.hover = h;
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            st.press = None;
            let sc = window_scale(hwnd);
            let px = (lparam.0 & 0xFFFF) as i16 as f32 / sc;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            if let Some(i) = st.hit.iter().position(|r| r.contains(px, py)) {
                if let Some(item) = st.items.get(i) {
                    let p = item.path.to_string_lossy().to_string();
                    match item.action {
                        FanAction::OpenRecycleBin => crate::platform::shell::open_recycle_bin(),
                        FanAction::EmptyRecycleBin => {
                            close_internal(st, false);
                            let _ = crate::platform::shell::empty_recycle_bin();
                            return LRESULT(0);
                        }
                        FanAction::OpenFolder => open_folder(&p),
                        FanAction::OpenFile if item.path.is_dir() => open_folder(&p),
                        FanAction::OpenFile => open_url(&p),
                    }
                }
            }
            close_internal(st, false);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint(st);
            let _ = EndPaint(hwnd, &ps);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint(st: &mut StackState) {
    let Some(ref mut target) = st.target else {
        return;
    };
    let Some(rt) = target.rt() else {
        return;
    };
    let sz = rt.GetSize();
    rt.BeginDraw();
    rt.Clear(Some(&d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.0))));

    let font = st.tokens.interface_font.clone();
    let elapsed = st.opened_at.elapsed().as_secs_f32() * 1000.0;
    let n = st.items.len();
    let col_x = WIDTH - 120.0;
    let from_top = st.edge == DockEdge::Top;
    st.hit.clear();

    let pill_bg = if st.tokens.is_dark {
        ColorRgba::new(0.12, 0.13, 0.16, 0.92)
    } else {
        ColorRgba::new(0.98, 0.98, 0.99, 0.94)
    };
    for i in 0..n {
        // Stagger: lower items arrive first, each following its predecessor.
        let t = ((elapsed - i as f32 * 26.0) / OPEN_MS).clamp(0.0, 1.0);
        let k = ease_out_back(t);
        // Target position: index 0 nearest to the dock, rising and curving right.
        let rise = (i as f32 + 0.5) * STEP;
        let curve = 2.2 * (i as f32).powf(1.55);
        let ty = if from_top {
            rise
        } else {
            sz.height - rise - 12.0
        };
        let start_y = if from_top { 0.0 } else { sz.height };
        let cy = start_y + (ty - start_y) * k;
        let cx = col_x + curve * k;
        let alpha = (t * 2.0).min(1.0);
        let icon = RectF::new(cx - ICON * 0.5, cy - ICON * 0.5, ICON, ICON);

        let item = &st.items[i];
        let hovered = st.hover == Some(i);

        // Name pill to the left of the icon.
        let label = if item.detail.is_empty() {
            item.name.clone()
        } else {
            format!("{}  ·  {}", item.name, item.detail)
        };
        let tw = st
            .ctx
            .measure_text(&label, &font, 12.0, TextWeight::SemiBold)
            .min(240.0);
        let pill = RectF::new(icon.x - 12.0 - tw - 22.0, cy - 14.0, tw + 22.0, 28.0);
        let bg = if hovered { st.tokens.accent } else { pill_bg };
        if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bg.with_alpha(alpha)), None) {
            let rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(pill.x, pill.y, pill.width, pill.height),
                radiusX: 14.0,
                radiusY: 14.0,
            };
            rt.FillRoundedRectangle(&rr, &br);
        }
        let fg = if hovered {
            ColorRgba::new(1.0, 1.0, 1.0, alpha)
        } else {
            st.tokens.text_primary.with_alpha(alpha)
        };
        draw_text(
            &mut st.ctx,
            &rt,
            &label,
            RectF::new(pill.x + 11.0, pill.y, pill.width - 22.0, pill.height),
            &font,
            12.0,
            TextWeight::SemiBold,
            TextAlign::Center,
            fg,
        );

        // Icon (file type icon from the shell; arrow glyph for "Open in Explorer").
        if item.is_folder_link {
            let (tile, glyph) = match item.action {
                FanAction::EmptyRecycleBin => (st.tokens.danger, GlyphKind::RecycleBinFull),
                FanAction::OpenRecycleBin => (st.tokens.accent, GlyphKind::RecycleBin),
                _ => (st.tokens.accent, GlyphKind::Folder),
            };
            if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(tile.with_alpha(alpha)), None) {
                let rr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(icon.x + 3.0, icon.y + 3.0, ICON - 6.0, ICON - 6.0),
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                rt.FillRoundedRectangle(&rr, &br);
            }
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(icon.x + 11.0, icon.y + 11.0, ICON - 22.0, ICON - 22.0),
                glyph,
                ColorRgba::new(1.0, 1.0, 1.0, alpha),
            );
        } else {
            let path = item.path.to_string_lossy().to_string();
            if let Some(px) = st.icons.get_or_load_exe_icon(&path, None).cloned() {
                if let Some(t) = st.target.as_mut() {
                    let key = format!("fan:{}", path.to_lowercase());
                    if let Some(bmp) =
                        t.upload_bgra_bitmap(&key, px.width, px.height, &px.bgra_premul)
                    {
                        let grow = if hovered { 3.0 } else { 0.0 };
                        rt.DrawBitmap(
                            &bmp,
                            Some(&d2d_rect(
                                icon.x - grow,
                                icon.y - grow,
                                ICON + grow * 2.0,
                                ICON + grow * 2.0,
                            )),
                            alpha,
                            windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                }
            }
        }
        // Whole row (pill + icon) is clickable.
        st.hit.push(RectF::new(
            pill.x,
            cy - STEP * 0.5,
            icon.right() - pill.x + 6.0,
            STEP,
        ));
    }

    if n <= 1 {
        draw_text(
            &mut st.ctx,
            &rt,
            if st.folder == RECYCLE_KEY {
                "Recycle Bin is empty"
            } else {
                "Folder is empty"
            },
            RectF::new(0.0, 0.0, col_x - 40.0, sz.height - STEP),
            &font,
            12.0,
            TextWeight::Normal,
            TextAlign::Trailing,
            st.tokens.text_secondary,
        );
    }

    if rt.EndDraw(None, None).is_err() {
        if let Some(t) = st.target.as_mut() {
            t.release();
        }
    }
}
