use crate::config::{AppSettings, Localization, SurfaceKind};
use crate::layout::RectF;
use crate::platform::backdrop::{apply_window_backdrop, BackdropKind, CornerKind};
use crate::platform::monitors::MonitorInfoData;
use crate::platform::shell::write_clipboard_text;
use crate::platform::windows::launch_app;
use crate::productivity::{parse_smart_command, SmartCommand};
use crate::render::engine::{
    d2d_color, d2d_rect, IconCache, RenderContext, TextAlign, TextWeight, WindowTarget,
};
use crate::render::primitives::{draw_button_bg, draw_flyout_surface, draw_glyph, GlyphKind};
use crate::theme::ColorRgba;
use crate::theme::ThemeTokens;
use crate::ui::window_base::{
    create_popup_window, draw_text, force_foreground, hide_window, register_class,
    show_window_topmost,
};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Instant, SystemTime};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ValidateRect, PAINTSTRUCT,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetWindowLongPtrW, SetWindowLongPtrW, CREATESTRUCTW, GWLP_USERDATA,
    WM_ACTIVATE, WM_CHAR, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE,
    WM_PAINT,
};

const LAUNCHER_CLASS: &str = "BetterTaskbar_Launcher";

#[derive(Debug, Clone)]
pub struct LauncherEntry {
    pub name: String,
    pub path: String,
}

struct LauncherState {
    all_apps: Vec<LauncherEntry>,
    recent_files: Vec<LauncherEntry>,
    filtered: Vec<LauncherEntry>,
    smart_match: Option<SmartCommand>,
    cmd_tx: Sender<SmartCommand>,
    query: String,
    selected: usize,
    hover_idx: Option<usize>,
    scroll_offset: usize,
    copied_at: Option<Instant>,
    tokens: ThemeTokens,
    settings: AppSettings,
    loc: Localization,
    target: Option<WindowTarget>,
    ctx: RenderContext,
    visible: bool,
    icons: IconCache,
}

pub struct LauncherWindow {
    pub hwnd: HWND,
    state: Box<LauncherState>,
}

impl LauncherWindow {
    pub fn new(
        settings: &AppSettings,
        tokens: &ThemeTokens,
        cmd_tx: Sender<SmartCommand>,
    ) -> Option<Self> {
        register_class(LAUNCHER_CLASS, Some(wnd_proc));
        let ctx = RenderContext::new().ok()?;
        let all_apps = discover_start_menu_apps();
        let filtered = all_apps.iter().take(7).cloned().collect();
        let mut state = Box::new(LauncherState {
            all_apps,
            recent_files: Vec::new(),
            filtered,
            smart_match: None,
            cmd_tx,
            query: String::new(),
            selected: 0,
            hover_idx: None,
            scroll_offset: 0,
            copied_at: None,
            tokens: tokens.clone(),
            settings: settings.clone(),
            loc: Localization::new(&settings.language),
            target: None,
            ctx,
            visible: false,
            icons: IconCache::new(64),
        });
        let ptr = (&mut *state as *mut LauncherState) as isize;
        let hwnd = create_popup_window(
            LAUNCHER_CLASS,
            "BBTaskbar Launcher",
            RectF::new(-4000.0, -4000.0, 520.0, 380.0),
            false,
            false,
            ptr,
        )?;
        state.target = state.ctx.create_hwnd_target(hwnd, 520, 380);
        Some(Self { hwnd, state })
    }

    pub fn toggle(&mut self, mon: &MonitorInfoData, settings: &AppSettings, tokens: &ThemeTokens) {
        self.state.settings = settings.clone();
        self.state.tokens = tokens.clone();
        if self.state.visible {
            self.hide();
            return;
        }
        self.open_internal(mon, settings, tokens, "");
    }

    pub fn open_with_query(
        &mut self,
        mon: &MonitorInfoData,
        settings: &AppSettings,
        tokens: &ThemeTokens,
        initial_query: &str,
    ) {
        self.open_internal(mon, settings, tokens, initial_query);
    }

    fn open_internal(
        &mut self,
        mon: &MonitorInfoData,
        settings: &AppSettings,
        tokens: &ThemeTokens,
        initial_query: &str,
    ) {
        if self.state.settings.language != settings.language {
            self.state.loc.set_language(&settings.language);
        }
        self.state.settings = settings.clone();
        self.state.tokens = tokens.clone();
        self.state.query = initial_query.to_string();
        self.state.recent_files = discover_recent_files(15);
        self.state.copied_at = None;
        self.state.scroll_offset = 0;
        self.state.hover_idx = None;
        refilter(&mut self.state);
        let sc = mon.scale_factor();
        let (w, h) = (520.0 * sc, 380.0 * sc);
        let rect = RectF::new(
            mon.bounds.x + (mon.bounds.width - w) * 0.5,
            mon.bounds.y + mon.bounds.height * 0.22,
            w,
            h,
        );
        self.state.visible = true;
        apply_window_backdrop(
            self.hwnd,
            BackdropKind::Acrylic,
            tokens.is_dark,
            CornerKind::Round,
        );
        show_window_topmost(self.hwnd, rect, true);
        force_foreground(self.hwnd);
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn hide(&mut self) {
        self.state.visible = false;
        hide_window(self.hwnd);
        if let Some(t) = self.state.target.as_mut() {
            t.release();
        }
    }
}

fn discover_start_menu_apps() -> Vec<LauncherEntry> {
    let mut out = Vec::new();
    let mut dirs = Vec::new();
    if let Ok(pd) = std::env::var("ProgramData") {
        dirs.push(PathBuf::from(pd).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    if let Ok(ad) = std::env::var("APPDATA") {
        dirs.push(PathBuf::from(ad).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    for d in dirs {
        collect_lnks(&d, &mut out, 0);
    }
    out.extend(discover_uwp_apps());
    out.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    out.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    out
}

fn discover_uwp_apps() -> Vec<LauncherEntry> {
    let mut out = Vec::new();
    #[cfg(windows)]
    unsafe {
        let Ok(folder) =
            SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None)
        else {
            return out;
        };
        let Ok(enum_items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems)
        else {
            return out;
        };
        let mut count = 0usize;
        while count < 400 {
            let mut arr: [Option<IShellItem>; 1] = [None];
            let mut fetched = 0u32;
            if enum_items.Next(&mut arr, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            if let Some(item) = arr[0].take() {
                let name = item
                    .GetDisplayName(SIGDN_NORMALDISPLAY)
                    .ok()
                    .and_then(|pw| {
                        let s = pw.to_string().ok();
                        CoTaskMemFree(Some(pw.0 as *const _));
                        s
                    })
                    .unwrap_or_default();
                let aumid = item
                    .GetDisplayName(SIGDN_PARENTRELATIVEPARSING)
                    .ok()
                    .and_then(|pw| {
                        let s = pw.to_string().ok();
                        CoTaskMemFree(Some(pw.0 as *const _));
                        s
                    })
                    .unwrap_or_default();
                if !name.trim().is_empty() && !aumid.trim().is_empty() {
                    out.push(LauncherEntry {
                        name,
                        path: format!("shell:AppsFolder\\{aumid}"),
                    });
                }
            }
            count += 1;
        }
    }
    out
}

fn discover_recent_files(limit: usize) -> Vec<LauncherEntry> {
    let Ok(appdata) = std::env::var("APPDATA") else {
        return Vec::new();
    };
    let recent_dir = PathBuf::from(appdata).join("Microsoft\\Windows\\Recent");
    let Ok(rd) = std::fs::read_dir(recent_dir) else {
        return Vec::new();
    };
    let mut items: Vec<(SystemTime, LauncherEntry)> = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if p.extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        {
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                let mtime = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                items.push((
                    mtime,
                    LauncherEntry {
                        name: stem.to_string(),
                        path: p.to_string_lossy().to_string(),
                    },
                ));
            }
        }
    }
    items.sort_by_key(|a| std::cmp::Reverse(a.0));
    items.into_iter().take(limit).map(|(_, e)| e).collect()
}

fn collect_lnks(dir: &PathBuf, out: &mut Vec<LauncherEntry>, depth: usize) {
    if depth > 3 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_lnks(&p, out, depth + 1);
        } else if p
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        {
            if let Some(name) = p.file_stem().and_then(|s| s.to_str()) {
                if !name.to_ascii_lowercase().contains("uninstall") {
                    out.push(LauncherEntry {
                        name: name.to_string(),
                        path: p.to_string_lossy().to_string(),
                    });
                }
            }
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
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LauncherState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    match msg {
        WM_ACTIVATE if (wparam.0 & 0xFFFF) == 0 => {
            st.visible = false;
            hide_window(hwnd);
            if let Some(t) = st.target.as_mut() {
                t.release(); // big, rarely shown: free its D3D device while hidden
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                st.visible = false;
                hide_window(hwnd);
                if let Some(t) = st.target.as_mut() {
                    t.release(); // big, rarely shown: free its D3D device while hidden
                }
            } else if vk == VK_DOWN.0 && !st.filtered.is_empty() {
                st.selected = (st.selected + 1) % st.filtered.len();
                ensure_selected_visible(st);
                let _ = InvalidateRect(hwnd, None, false);
            } else if vk == VK_UP.0 && !st.filtered.is_empty() {
                st.selected = (st.selected + st.filtered.len() - 1) % st.filtered.len();
                ensure_selected_visible(st);
                let _ = InvalidateRect(hwnd, None, false);
            } else if vk == VK_RETURN.0 {
                if let Some(ref cmd) = st.smart_match {
                    match cmd {
                        SmartCommand::EvaluateMath { result, .. } => {
                            let _ = write_clipboard_text(&format!("{result}"));
                            st.copied_at = Some(Instant::now());
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                        other => {
                            let _ = st.cmd_tx.send(other.clone());
                            st.visible = false;
                            hide_window(hwnd);
                            if let Some(t) = st.target.as_mut() {
                                t.release(); // big, rarely shown: free its D3D device while hidden
                            }
                        }
                    }
                } else if let Some(entry) = st.filtered.get(st.selected) {
                    launch_app(&entry.path);
                    st.visible = false;
                    hide_window(hwnd);
                    if let Some(t) = st.target.as_mut() {
                        t.release(); // big, rarely shown: free its D3D device while hidden
                    }
                }
            } else if vk == VK_BACK.0 {
                st.query.pop();
                refilter(st);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let ch = char::from_u32(wparam.0 as u32).unwrap_or('\0');
            if !ch.is_control() {
                st.query.push(ch);
                refilter(st);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32
                / crate::ui::window_base::window_scale(hwnd);
            let list_start = if st.smart_match.is_some() {
                112.0
            } else {
                66.0
            };
            let new_hover = if py >= list_start {
                let row = ((py - list_start) / ROW_H) as usize;
                let idx = st.scroll_offset + row;
                (row < visible_rows(st) && idx < st.filtered.len()).then_some(idx)
            } else {
                None
            };
            if new_hover != st.hover_idx {
                st.hover_idx = new_hover;
                if let Some(idx) = new_hover {
                    st.selected = idx;
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let max_scroll = st.filtered.len().saturating_sub(visible_rows(st));
            let next = if delta > 0 {
                st.scroll_offset.saturating_sub(1)
            } else {
                (st.scroll_offset + 1).min(max_scroll)
            };
            if next != st.scroll_offset {
                st.scroll_offset = next;
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32
                / crate::ui::window_base::window_scale(hwnd);
            let list_start = if st.smart_match.is_some() {
                112.0
            } else {
                66.0
            };
            if let Some(ref cmd) = st.smart_match {
                if (66.0..=106.0).contains(&py) {
                    if let SmartCommand::EvaluateMath { result, .. } = cmd {
                        let _ = write_clipboard_text(&format!("{result}"));
                        st.copied_at = Some(Instant::now());
                        let _ = InvalidateRect(hwnd, None, false);
                    } else {
                        let _ = st.cmd_tx.send(cmd.clone());
                        st.visible = false;
                        hide_window(hwnd);
                        if let Some(t) = st.target.as_mut() {
                            t.release(); // big, rarely shown: free its D3D device while hidden
                        }
                    }
                    return LRESULT(0);
                }
            }
            if py >= list_start {
                let idx = st.scroll_offset + ((py - list_start) / ROW_H) as usize;
                if let Some(entry) = st.filtered.get(idx) {
                    launch_app(&entry.path);
                    st.visible = false;
                    hide_window(hwnd);
                    if let Some(t) = st.target.as_mut() {
                        t.release(); // big, rarely shown: free its D3D device while hidden
                    }
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint_launcher(st);
            let _ = EndPaint(hwnd, &ps);
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

const ROW_H: f32 = 40.0;

fn visible_rows(st: &LauncherState) -> usize {
    if st.smart_match.is_some() {
        6
    } else {
        7
    }
}

fn ensure_selected_visible(st: &mut LauncherState) {
    let vis = visible_rows(st);
    if st.selected < st.scroll_offset {
        st.scroll_offset = st.selected;
    } else if st.selected >= st.scroll_offset + vis {
        st.scroll_offset = st.selected + 1 - vis;
    }
}

fn score_entry<'a>(
    entry: &'a LauncherEntry,
    q: &str,
    penalty: u8,
) -> Option<(u8, usize, &'a LauncherEntry)> {
    if q.is_empty() {
        return Some((penalty, 0, entry));
    }
    let n = entry.name.to_lowercase();
    let s: u8 = if n.starts_with(q) {
        0
    } else if n
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w.starts_with(q))
    {
        1
    } else if n.contains(q) {
        2
    } else {
        return None;
    };
    Some((s.saturating_add(penalty), n.chars().count(), entry))
}

/// Ranks apps: name prefix > word prefix > substring, then shorter names first.
/// Uses full Unicode lower-casing so Turkish names ("İndirilenler") match too.
fn refilter(st: &mut LauncherState) {
    st.smart_match = parse_smart_command(&st.query);
    let q = st.query.trim().to_lowercase();

    let mut scored: Vec<(u8, usize, &LauncherEntry)> = st
        .all_apps
        .iter()
        .filter_map(|a| score_entry(a, &q, 0))
        .collect();
    if !q.is_empty() {
        for r in &st.recent_files {
            if let Some(item) = score_entry(r, &q, 1) {
                scored.push(item);
            }
        }
        scored.sort_by_key(|a| (a.0, a.1));
    }
    let mut seen = std::collections::HashSet::new();
    let mut results = Vec::new();
    for (_, _, a) in scored {
        if seen.insert(a.path.to_ascii_lowercase()) {
            results.push(a.clone());
            if results.len() >= 30 {
                break;
            }
        }
    }
    st.filtered = results;
    st.selected = 0;
    st.scroll_offset = 0;
    st.hover_idx = None;
}

unsafe fn paint_launcher(st: &mut LauncherState) {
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
    let pad = 14.0;

    // ---- Search field --------------------------------------------------------------
    let field = RectF::new(pad, pad, sz.width - pad * 2.0, 44.0);
    draw_button_bg(&rt, field, st.tokens.widget_card, false);
    // Accent underline marks the focused input (Fluent text box).
    draw_button_bg(
        &rt,
        RectF::new(field.x + 6.0, field.bottom() - 2.0, field.width - 12.0, 2.0),
        st.tokens.accent,
        true,
    );
    draw_glyph(
        &st.ctx.d2d_factory,
        &rt,
        RectF::new(field.x + 12.0, field.y + 13.0, 18.0, 18.0),
        GlyphKind::Search,
        fg2,
    );
    let text_x = field.x + 42.0;
    let text_w = field.right() - 12.0 - text_x;
    if st.query.is_empty() {
        let placeholder = st
            .loc
            .get_or(
                "LauncherPlaceholder",
                "Search apps, files, 12*4, web:, volume 60, timer 5m",
            )
            .to_string();
        draw_text(
            &mut st.ctx,
            &rt,
            &placeholder,
            RectF::new(text_x, field.y, text_w, field.height),
            &font,
            13.5,
            TextWeight::Normal,
            TextAlign::Leading,
            fg2,
        );
    } else {
        draw_text(
            &mut st.ctx,
            &rt,
            &st.query,
            RectF::new(text_x, field.y, text_w, field.height),
            &font,
            14.0,
            TextWeight::Normal,
            TextAlign::Leading,
            fg,
        );
    }
    // Caret after the typed text.
    let qw = st
        .ctx
        .measure_text(&st.query, &font, 14.0, TextWeight::Normal)
        .min(text_w);
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(fg), None) {
        let cx = (text_x + qw + 1.0).round() + 0.5;
        rt.DrawLine(
            D2D_POINT_2F {
                x: cx,
                y: field.y + 12.0,
            },
            D2D_POINT_2F {
                x: cx,
                y: field.bottom() - 12.0,
            },
            &br,
            1.0,
            None,
        );
    }

    // ---- Smart command result ------------------------------------------------------
    let mut y = field.bottom() + 8.0;
    if let Some(ref cmd) = st.smart_match {
        let banner = RectF::new(pad, y, sz.width - pad * 2.0, 40.0);
        draw_button_bg(&rt, banner, st.tokens.accent.with_alpha(0.16), false);
        draw_glyph(
            &st.ctx.d2d_factory,
            &rt,
            RectF::new(banner.x + 12.0, banner.y + 11.0, 18.0, 18.0),
            GlyphKind::Spark,
            st.tokens.accent,
        );
        let label = cmd.display_label();
        draw_text(
            &mut st.ctx,
            &rt,
            label.trim_start_matches(|c: char| !c.is_alphanumeric() && c != '='),
            RectF::new(
                banner.x + 42.0,
                banner.y,
                banner.width - 110.0,
                banner.height,
            ),
            &font,
            13.5,
            TextWeight::SemiBold,
            TextAlign::Leading,
            fg,
        );
        let show_copied = matches!(cmd, SmartCommand::EvaluateMath { .. })
            && st.copied_at.is_some_and(|t| t.elapsed().as_secs() < 2);
        let hint_txt = if show_copied {
            st.loc.get_or("Copied", "Copied!").to_string()
        } else {
            "Enter ↵".to_string()
        };
        let hint_col = if show_copied { st.tokens.accent } else { fg2 };
        draw_text(
            &mut st.ctx,
            &rt,
            &hint_txt,
            RectF::new(banner.right() - 78.0, banner.y, 66.0, banner.height),
            &font,
            11.0,
            if show_copied {
                TextWeight::SemiBold
            } else {
                TextWeight::Normal
            },
            TextAlign::Trailing,
            hint_col,
        );
        y = banner.bottom() + 6.0;
    }

    // ---- App results -----------------------------------------------------------------
    if st.filtered.is_empty() && st.smart_match.is_none() {
        let empty_txt = st
            .loc
            .get_or("LauncherEmpty", "No matching apps or files")
            .to_string();
        draw_text(
            &mut st.ctx,
            &rt,
            &empty_txt,
            RectF::new(pad, y + 20.0, sz.width - pad * 2.0, 30.0),
            &font,
            13.0,
            TextWeight::Normal,
            TextAlign::Center,
            fg2,
        );
    }
    let vis = visible_rows(st);
    let apps: Vec<(usize, LauncherEntry)> = st
        .filtered
        .iter()
        .enumerate()
        .skip(st.scroll_offset)
        .take(vis)
        .map(|(i, e)| (i, e.clone()))
        .collect();
    for (row_i, (i, app)) in apps.iter().enumerate() {
        let row = RectF::new(
            pad,
            y + row_i as f32 * ROW_H,
            sz.width - pad * 2.0,
            ROW_H - 4.0,
        );
        let is_active = *i == st.selected || st.hover_idx == Some(*i);
        if is_active {
            draw_button_bg(&rt, row, st.tokens.widget_card_hover, false);
            draw_button_bg(
                &rt,
                RectF::new(row.x + 2.0, row.y + 10.0, 3.0, row.height - 20.0),
                st.tokens.accent,
                true,
            );
        }
        let isz = 24.0;
        let ir = RectF::new(row.x + 12.0, row.y + (row.height - isz) * 0.5, isz, isz);
        let mut drawn = false;
        if let Some(px) = st.icons.get_or_load_exe_icon(&app.path, None).cloned() {
            if let Some(t) = st.target.as_mut() {
                let key = format!("icon:{}", app.path.to_lowercase());
                if let Some(bmp) = t.upload_bgra_bitmap(&key, px.width, px.height, &px.bgra_premul)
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
        if !drawn {
            draw_glyph(&st.ctx.d2d_factory, &rt, ir, GlyphKind::Document, fg2);
        }
        draw_text(
            &mut st.ctx,
            &rt,
            &app.name,
            RectF::new(ir.right() + 12.0, row.y, row.width - 60.0, row.height),
            &font,
            13.0,
            if is_active {
                TextWeight::SemiBold
            } else {
                TextWeight::Normal
            },
            TextAlign::Leading,
            fg,
        );
    }

    // ---- Footer hint -------------------------------------------------------------------
    let footer_txt = st
        .loc
        .get_or("LauncherFooter", "↑↓ select   ↵ open   Esc close")
        .to_string();
    draw_text(
        &mut st.ctx,
        &rt,
        &footer_txt,
        RectF::new(pad, sz.height - 26.0, sz.width - pad * 2.0, 20.0),
        &font,
        10.5,
        TextWeight::Normal,
        TextAlign::Trailing,
        fg2.with_alpha(0.8),
    );

    if rt.EndDraw(None, None).is_err() {
        if let Some(t) = st.target.as_mut() {
            t.release();
        }
    }
}
