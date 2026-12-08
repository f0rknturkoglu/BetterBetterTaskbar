use super::rows::build_rows_for_state;
use super::{
    byte_idx, edit_buf, section_glyph, sel_range, DropItem, Focus, Hit, RowControl, SettingRow,
    SettingsState, DROP_MAX_ROWS, DROP_PAD, DROP_ROW_H, SECTIONS,
};
use crate::config::SurfaceKind;
use crate::layout::RectF;
use crate::render::engine::{d2d_color, d2d_rect, TextAlign, TextWeight};
use crate::render::primitives::{draw_flyout_surface, draw_glyph, draw_toggle, GlyphKind};
use crate::theme::{ColorRgba, ThemeTokens};
use crate::ui::window_base::draw_text;
use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;

// ───────────────────────────── layout & drawing helpers ─────────────────────────────

pub(super) const HEADER_H: f32 = 58.0;
pub(super) const SIDEBAR_W: f32 = 248.0;
pub(super) const CONTENT_X: f32 = 266.0;
pub(super) const CONTENT_RIGHT_PAD: f32 = 30.0;
pub(super) const ROW_H: f32 = 64.0;
pub(super) const NAV_Y: f32 = 60.0;
pub(super) const NAV_STRIDE: f32 = 34.0;
pub(super) const NAV_H: f32 = 32.0;
const CARD_R: f32 = 8.0;
const ROW_PAD: f32 = 18.0;
const TEXT_FIELD_W: f32 = 270.0;
const SLIDER_W: f32 = 180.0;
pub(super) const SCROLL_TIMER_ID: usize = 0x5E77;
pub(super) const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

type Rt = windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
type Brush = windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush;

#[allow(dead_code)]
pub(super) fn content_width(w: f32) -> f32 {
    w - CONTENT_X - CONTENT_RIGHT_PAD
}

/// `over` composited onto `base`, fully opaque (cards are translucent overlays).
fn flatten(over: ColorRgba, base: ColorRgba) -> ColorRgba {
    let a = over.a;
    ColorRgba::new(
        base.r * (1.0 - a) + over.r * a,
        base.g * (1.0 - a) + over.g * a,
        base.b * (1.0 - a) + over.b * a,
        1.0,
    )
}

/// Neutral wash for hover / pressed / selected fills (k = 1.0 is a hover).
fn shade(t: &ThemeTokens, k: f32) -> ColorRgba {
    t.text_primary
        .with_alpha(k * if t.is_dark { 0.06 } else { 0.045 })
}

/// Fill of a text input: rest, hovered, focused.
fn field_fill(t: &ThemeTokens, hovered: bool, focused: bool) -> ColorRgba {
    let card = flatten(t.settings_card, t.settings_bg);
    if focused {
        if t.is_dark {
            ColorRgba {
                a: 1.0,
                ..t.settings_bg
            }
        } else {
            flatten(t.widget_card_hover, card)
        }
    } else if hovered {
        t.widget_card_hover
    } else {
        t.widget_card
    }
}

unsafe fn fill_rr(rt: &Rt, br: &Brush, r: RectF, radius: f32, c: ColorRgba) {
    if c.a <= 0.001 || r.width <= 0.0 || r.height <= 0.0 {
        return;
    }
    br.SetColor(&d2d_color(c));
    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(r.x, r.y, r.width, r.height),
        radiusX: radius,
        radiusY: radius,
    };
    rt.FillRoundedRectangle(&rr, br);
}

/// Hairline / ring drawn inside `r` (crisp on whole-pixel rects).
unsafe fn stroke_rr(rt: &Rt, br: &Brush, r: RectF, radius: f32, c: ColorRgba, width: f32) {
    if c.a <= 0.001 {
        return;
    }
    br.SetColor(&d2d_color(c));
    let h = width * 0.5;
    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(r.x + h, r.y + h, r.width - width, r.height - width),
        radiusX: (radius - h).max(0.0),
        radiusY: (radius - h).max(0.0),
    };
    rt.DrawRoundedRectangle(&rr, br, width, None);
}

unsafe fn hline(rt: &Rt, br: &Brush, x0: f32, x1: f32, y: f32, c: ColorRgba) {
    br.SetColor(&d2d_color(c));
    rt.FillRectangle(&d2d_rect(x0, y, x1 - x0, 1.0), br);
}

unsafe fn vline(rt: &Rt, br: &Brush, x: f32, y0: f32, y1: f32, c: ColorRgba) {
    br.SetColor(&d2d_color(c));
    rt.FillRectangle(&d2d_rect(x.round(), y0, 1.0, y1 - y0), br);
}

/// Outline of a button / combo box: hairline rim plus, in light mode, a slightly darker
/// bottom edge (Fluent "elevation" border) so white buttons read on white cards.
unsafe fn control_border(rt: &Rt, br: &Brush, t: &ThemeTokens, r: RectF, accent: bool) {
    stroke_rr(
        rt,
        br,
        r,
        6.0,
        if accent { t.accent } else { t.border_rim },
        1.0,
    );
    if !t.is_dark && !accent {
        hline(
            rt,
            br,
            r.x + 5.0,
            r.right() - 5.0,
            r.bottom() - 1.0,
            t.text_primary.with_alpha(0.12),
        );
    }
}

/// Card / divider hairlines: a touch softer on dark surfaces.
fn rim(t: &ThemeTokens, k: f32) -> ColorRgba {
    t.border_rim.with_alpha(if t.is_dark { k * 0.7 } else { k })
}

unsafe fn chevron_down(rt: &Rt, br: &Brush, cx: f32, cy: f32, c: ColorRgba) {
    use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
    br.SetColor(&d2d_color(c));
    let p = |x: f32, y: f32| D2D_POINT_2F { x, y };
    rt.DrawLine(p(cx - 4.0, cy - 2.0), p(cx, cy + 2.0), br, 1.3, None);
    rt.DrawLine(p(cx, cy + 2.0), p(cx + 4.0, cy - 2.0), br, 1.3, None);
}

/// Background of one row inside a grouped card: square edges between rows, the card's
/// rounded corners on the first / last row.
unsafe fn row_fill(rt: &Rt, br: &Brush, r: RectF, first: bool, last: bool, c: ColorRgba) {
    use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
    let r = RectF::new(
        r.x + 1.0,
        r.y + if first { 1.0 } else { 0.0 },
        r.width - 2.0,
        r.height - if first { 1.0 } else { 0.0 } - if last { 1.0 } else { 0.0 },
    );
    let up = if first { 0.0 } else { CARD_R * 2.0 };
    let down = if last { 0.0 } else { CARD_R * 2.0 };
    rt.PushAxisAlignedClip(
        &d2d_rect(r.x, r.y, r.width, r.height),
        D2D1_ANTIALIAS_MODE_ALIASED,
    );
    fill_rr(
        rt,
        br,
        RectF::new(r.x, r.y - up, r.width, r.height + up + down),
        CARD_R - 1.0,
        c,
    );
    rt.PopAxisAlignedClip();
}

/// Fluent slider with a hover-reactive thumb core (`core` = core radius / thumb radius).
#[allow(clippy::too_many_arguments)]
unsafe fn draw_settings_slider(
    rt: &Rt,
    br: &Brush,
    rect: RectF,
    fraction: f32,
    track: ColorRgba,
    fill: ColorRgba,
    thumb: ColorRgba,
    core: f32,
) {
    use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
    use windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE;
    let f = fraction.clamp(0.0, 1.0);
    let cy = rect.y + rect.height * 0.5;
    let kr = 10.0f32;
    let x0 = rect.x + kr;
    let w = (rect.width - kr * 2.0).max(1.0);
    fill_rr(rt, br, RectF::new(x0, cy - 2.0, w, 4.0), 2.0, track);
    fill_rr(
        rt,
        br,
        RectF::new(x0, cy - 2.0, (w * f).max(4.0), 4.0),
        2.0,
        fill,
    );
    let kx = x0 + w * f;
    let disc = |r: f32, dy: f32| D2D1_ELLIPSE {
        point: D2D_POINT_2F { x: kx, y: cy + dy },
        radiusX: r,
        radiusY: r,
    };
    br.SetColor(&d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.16)));
    rt.FillEllipse(&disc(kr + 0.8, 0.5), br);
    br.SetColor(&d2d_color(thumb));
    rt.FillEllipse(&disc(kr, 0.0), br);
    br.SetColor(&d2d_color(fill));
    rt.FillEllipse(&disc(kr * core, 0.0), br);
}

/// Slider track (x = first thumb centre, width = travel) from a slider hit rect.
pub(super) fn slider_track(hit: RectF) -> RectF {
    RectF::new(
        hit.x + 6.0 + 10.0,
        hit.y,
        hit.width - 12.0 - 20.0,
        hit.height,
    )
}

// ───────────────────────────── text editing helpers ─────────────────────────────

pub(super) unsafe fn paint_dropdown(st: &mut SettingsState, rt: &Rt, br: &Brush, sz_h: f32) {
    let t = st.tokens.clone();
    let font = t.interface_font.clone();
    let Some(dd) = st.dropdown.as_mut() else {
        return;
    };
    let rows = dd.items.len().min(DROP_MAX_ROWS);
    let w = if dd.id == "ui_font" {
        260.0
    } else {
        dd.anchor.width.max(190.0)
    };
    let h = rows as f32 * DROP_ROW_H + DROP_PAD * 2.0;
    let x = (dd.anchor.right() - w).max(SIDEBAR_W);
    let below = dd.anchor.bottom() + 4.0;
    let y = if below + h > sz_h - 8.0 {
        (dd.anchor.y - 4.0 - h).max(HEADER_H)
    } else {
        below
    };
    dd.rect = RectF::new(x, y, w, h);
    let items: Vec<(usize, DropItem)> = dd
        .items
        .iter()
        .cloned()
        .enumerate()
        .skip(dd.scroll)
        .take(rows)
        .collect();
    let (hover, current, scroll, total) = (dd.hover, dd.current, dd.scroll, dd.items.len());

    // Soft layered shadow, then an opaque elevated surface (cards are translucent, so
    // flatten them onto the window colour; never a hard-coded white).
    let sh = if t.is_dark { 1.8 } else { 1.0 };
    for (g, a) in [(14.0, 0.035), (8.0, 0.05), (3.0, 0.07)] {
        fill_rr(
            rt,
            br,
            RectF::new(x - g * 0.5, y - g * 0.5 + g * 0.45, w + g, h + g),
            8.0 + g * 0.5,
            ColorRgba::new(0.0, 0.0, 0.0, a * sh),
        );
    }
    let mut surface = flatten(t.settings_card, t.settings_bg);
    if t.is_dark {
        surface = flatten(t.widget_card, surface);
    }
    let rect = RectF::new(x, y, w, h);
    fill_rr(rt, br, rect, 8.0, surface);
    stroke_rr(rt, br, rect, 8.0, t.border_rim, 1.0);

    for (n, (i, it)) in items.into_iter().enumerate() {
        let row = RectF::new(
            x + DROP_PAD,
            y + DROP_PAD + n as f32 * DROP_ROW_H,
            w - DROP_PAD * 2.0,
            DROP_ROW_H,
        );
        let bg = RectF::new(row.x, row.y + 1.0, row.width, row.height - 2.0);
        if hover == Some(i) {
            fill_rr(rt, br, bg, 5.0, shade(&t, 1.2));
        } else if i == current {
            fill_rr(rt, br, bg, 5.0, shade(&t, 0.8));
        }
        if i == current {
            fill_rr(
                rt,
                br,
                RectF::new(row.x + 1.0, row.y + 10.0, 3.0, row.height - 20.0),
                1.5,
                t.accent,
            );
        }
        let f = it.font.clone().unwrap_or_else(|| font.clone());
        draw_text(
            &mut st.ctx,
            rt,
            &it.label,
            RectF::new(row.x + 14.0, row.y, row.width - 24.0, row.height),
            &f,
            12.5,
            if i == current {
                TextWeight::SemiBold
            } else {
                TextWeight::Normal
            },
            TextAlign::Leading,
            t.text_primary,
        );
    }
    // Thin scroll indicator when the list is longer than the box.
    if total > rows {
        let track_h = h - 12.0;
        let thumb_h = (track_h * rows as f32 / total as f32).max(18.0);
        let ty = y + 6.0 + (track_h - thumb_h) * scroll as f32 / (total - rows) as f32;
        fill_rr(
            rt,
            br,
            RectF::new(x + w - 6.0, ty, 3.0, thumb_h),
            1.5,
            t.text_secondary.with_alpha(0.5),
        );
    }
}

// ───────────────────────────── painting ─────────────────────────────

pub(super) unsafe fn paint_settings(st: &mut SettingsState) {
    let Some(ref mut target) = st.target else {
        return;
    };
    let Some(rt0) = target.rt() else {
        return;
    };
    let rt: &Rt = &rt0;
    let sz = rt.GetSize();
    let (w, h) = (sz.width, sz.height);
    rt.BeginDraw();
    rt.Clear(Some(&d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.0))));

    let (top, bot, border, bt, vis) = st
        .tokens
        .resolve_surface_colors(&st.settings, SurfaceKind::Settings);
    if vis {
        draw_flyout_surface(
            &rt0,
            w,
            h,
            top,
            bot,
            border,
            bt,
            Some(st.tokens.sheen_color),
        );
    }

    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(st.tokens.text_primary), None) {
        paint_content(st, rt, &br, w, h);
        paint_header(st, rt, &br, w);
        paint_nav(st, rt, &br);
        paint_scrollbar(st, rt, &br, w);
        paint_dropdown(st, rt, &br, h);
    }

    if rt.EndDraw(None, None).is_err() {
        if let Some(t) = st.target.as_mut() {
            t.release();
        }
    }
}

unsafe fn paint_header(st: &mut SettingsState, rt: &Rt, br: &Brush, w: f32) {
    let t = st.tokens.clone();
    let font = t.interface_font.clone();

    draw_glyph(
        &st.ctx.d2d_factory,
        rt,
        RectF::new(24.0, 20.0, 18.0, 18.0),
        GlyphKind::Settings,
        t.accent,
    );
    draw_text(
        &mut st.ctx,
        rt,
        st.loc.get("SettingsTitle"),
        RectF::new(52.0, 12.0, SIDEBAR_W - 62.0, 34.0),
        &font,
        15.0,
        TextWeight::SemiBold,
        TextAlign::Leading,
        t.text_primary,
    );

    // Hairline under the header once content scrolls beneath it.
    if st.scroll_y > 0.5 {
        hline(
            rt,
            br,
            SIDEBAR_W,
            w,
            HEADER_H - 1.0,
            t.border_rim.with_alpha(0.7),
        );
    }

    // Search field.
    let sr = RectF::new(CONTENT_X, 12.0, content_width(w).min(380.0), 34.0);
    st.search_rect = sr;
    let focused = st.focus == Focus::Search && st.editing.is_none() && st.dropdown.is_none();
    let hovered = matches!(st.hover, Hit::SearchBox | Hit::SearchClear);
    fill_rr(rt, br, sr, 6.0, field_fill(&t, hovered, focused));
    stroke_rr(rt, br, sr, 6.0, t.border_rim, 1.0);
    if focused {
        fill_rr(
            rt,
            br,
            RectF::new(sr.x + 3.0, sr.bottom() - 2.0, sr.width - 6.0, 2.0),
            1.0,
            t.accent,
        );
    } else {
        hline(
            rt,
            br,
            sr.x + 5.0,
            sr.right() - 5.0,
            sr.bottom() - 1.0,
            t.text_secondary.with_alpha(0.35),
        );
    }
    draw_glyph(
        &st.ctx.d2d_factory,
        rt,
        RectF::new(sr.x + 12.0, sr.y + 9.0, 16.0, 16.0),
        GlyphKind::Search,
        t.text_secondary,
    );
    let searching = !st.search.is_empty();
    let text_x = sr.x + 38.0;
    let text_w = sr.width - 38.0 - 36.0;
    let shown = if searching {
        st.search.clone()
    } else {
        st.loc.get("SearchSettings").to_string()
    };
    draw_text(
        &mut st.ctx,
        rt,
        &shown,
        RectF::new(text_x, sr.y, text_w, sr.height),
        &font,
        12.5,
        TextWeight::Normal,
        TextAlign::Leading,
        if searching {
            t.text_primary
        } else {
            t.text_secondary
        },
    );
    if focused {
        // Caret after the query, or just before the placeholder when empty.
        let cx = if searching {
            text_x
                + st.ctx
                    .measure_text(&st.search, &font, 12.5, TextWeight::Normal)
                    .min(text_w)
                + 1.0
        } else {
            text_x - 2.0
        };
        vline(rt, br, cx, sr.y + 9.0, sr.bottom() - 9.0, t.text_primary);
    }
    st.search_clear_rect = if searching {
        let r = RectF::new(sr.right() - 31.0, sr.y + 5.0, 24.0, 24.0);
        let k = match (st.hover, st.pressed) {
            (_, Hit::SearchClear) => 0.7,
            (Hit::SearchClear, _) => 1.4,
            _ => 0.0,
        };
        fill_rr(rt, br, r, 4.0, shade(&t, k));
        draw_glyph(
            &st.ctx.d2d_factory,
            rt,
            RectF::new(r.x + 7.0, r.y + 7.0, 10.0, 10.0),
            GlyphKind::Close,
            t.text_secondary,
        );
        r
    } else {
        RectF::default()
    };

    // Close button (Windows-style red on hover).
    let cr = RectF::new(w - 48.0, 12.0, 34.0, 34.0);
    st.close_rect = cr;
    let (bg, fg) = match (st.hover, st.pressed) {
        (_, Hit::Close) => (t.danger.with_alpha(0.8), ColorRgba::new(1.0, 1.0, 1.0, 1.0)),
        (Hit::Close, _) => (t.danger, ColorRgba::new(1.0, 1.0, 1.0, 1.0)),
        _ => (ColorRgba::new(0.0, 0.0, 0.0, 0.0), t.text_secondary),
    };
    fill_rr(rt, br, cr, 6.0, bg);
    draw_glyph(
        &st.ctx.d2d_factory,
        rt,
        RectF::new(cr.x + 11.0, cr.y + 11.0, 12.0, 12.0),
        GlyphKind::Close,
        fg,
    );
}

unsafe fn paint_nav(st: &mut SettingsState, rt: &Rt, br: &Brush) {
    let t = st.tokens.clone();
    let font = t.interface_font.clone();
    st.nav_rects.clear();
    for (idx, &(sec, key)) in SECTIONS.iter().enumerate() {
        let rc = RectF::new(
            12.0,
            NAV_Y + idx as f32 * NAV_STRIDE,
            SIDEBAR_W - 24.0,
            NAV_H,
        );
        let selected = st.section == sec && st.search.is_empty();
        let hovered = st.hover == Hit::Nav(idx);
        let pressed = st.pressed == Hit::Nav(idx);
        let k = match (selected, hovered, pressed) {
            (_, _, true) => 0.75,
            (true, true, _) => 1.9,
            (true, false, _) => 1.4,
            (false, true, _) => 1.0,
            _ => 0.0,
        };
        fill_rr(rt, br, rc, 6.0, shade(&t, k));
        if selected {
            fill_rr(
                rt,
                br,
                RectF::new(rc.x, rc.y + 9.0, 3.0, rc.height - 18.0),
                1.5,
                t.accent,
            );
        }
        draw_glyph(
            &st.ctx.d2d_factory,
            rt,
            RectF::new(rc.x + 14.0, rc.y + 9.0, 16.0, 16.0),
            section_glyph(sec),
            if selected { t.accent } else { t.text_secondary },
        );
        draw_text(
            &mut st.ctx,
            rt,
            st.loc.get(key),
            RectF::new(rc.x + 42.0, rc.y, rc.width - 48.0, rc.height),
            &font,
            13.0,
            if selected {
                TextWeight::SemiBold
            } else {
                TextWeight::Normal
            },
            TextAlign::Leading,
            if pressed {
                t.text_secondary
            } else {
                t.text_primary
            },
        );
        if st.focus == Focus::Nav && st.focus_visible && st.section == sec {
            stroke_rr(rt, br, rc, 6.0, t.accent, 2.0);
        }
        st.nav_rects.push((sec, rc));
    }
}

unsafe fn paint_scrollbar(st: &mut SettingsState, rt: &Rt, br: &Brush, w: f32) {
    if st.max_scroll <= 0.5 {
        st.scroll_track = RectF::default();
        st.scroll_thumb = RectF::default();
        return;
    }
    let t = st.tokens.clone();
    let view = st.view_rect;
    let track = RectF::new(w - 16.0, view.y + 6.0, 14.0, view.height - 14.0);
    let total = view.height + st.max_scroll;
    let th = (track.height * view.height / total).max(36.0);
    let ty = track.y + (track.height - th) * (st.scroll_y / st.max_scroll).clamp(0.0, 1.0);
    st.scroll_track = track;
    st.scroll_thumb = RectF::new(track.x, ty, track.width, th);
    let active = matches!(st.hover, Hit::ScrollThumb | Hit::ScrollTrack) || st.thumb_drag.is_some();
    let bw = if active { 6.0 } else { 3.0 };
    let cx = w - 9.0;
    if active {
        fill_rr(
            rt,
            br,
            RectF::new(cx - 5.0, track.y, 10.0, track.height),
            5.0,
            shade(&t, 0.8),
        );
    }
    fill_rr(
        rt,
        br,
        RectF::new(cx - bw * 0.5, ty, bw, th),
        bw * 0.5,
        t.text_secondary.with_alpha(if st.thumb_drag.is_some() {
            0.85
        } else if active {
            0.7
        } else {
            0.45
        }),
    );
}

unsafe fn paint_content(st: &mut SettingsState, rt: &Rt, br: &Brush, w: f32, h: f32) {
    use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
    let t = st.tokens.clone();
    let font = t.interface_font.clone();
    let cw = content_width(w);
    let view = RectF::new(SIDEBAR_W, HEADER_H, w - SIDEBAR_W, h - HEADER_H);
    st.view_rect = view;

    // ── Layout (content coordinates: 0 = top of the scrolled page) ──
    let mut rows = build_rows_for_state(st);
    let title_y = 4.0;
    let mut y = title_y + 48.0;
    // (first row, end row, heading y, card top)
    let mut cards: Vec<(usize, usize, f32, f32)> = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let mut j = i + 1;
        while j < rows.len() && rows[j].group == rows[i].group && rows[j].section == rows[i].section
        {
            j += 1;
        }
        if !cards.is_empty() {
            y += 20.0;
        }
        let head_y = y;
        if !rows[i].group.is_empty() {
            y += 30.0;
        }
        let card_top = y;
        for r in &mut rows[i..j] {
            r.content_y = y;
            y += ROW_H;
            r.content_bottom = y;
        }
        cards.push((i, j, head_y, card_top));
        i = j;
    }
    let total = y + 28.0;
    st.max_scroll = (total - view.height).max(0.0);
    st.scroll_target = st.scroll_target.min(st.max_scroll);
    st.scroll_y = st.scroll_y.min(st.max_scroll);
    if let Focus::Row(fi) = st.focus {
        if fi >= rows.len() {
            st.focus = if rows.is_empty() {
                Focus::Search
            } else {
                Focus::Row(rows.len() - 1)
            };
        }
    }
    let oy = view.y - st.scroll_y.round();

    rt.PushAxisAlignedClip(
        &d2d_rect(view.x, view.y, view.width, view.height),
        D2D1_ANTIALIAS_MODE_ALIASED,
    );

    // Page title.
    let searching = !st.search.trim().is_empty();
    let page_title = if searching {
        st.loc.get_or("SearchResults", "Search results").to_string()
    } else {
        SECTIONS
            .iter()
            .find(|(s, _)| *s == st.section)
            .map(|(_, k)| st.loc.get(k).to_string())
            .unwrap_or_default()
    };
    draw_text(
        &mut st.ctx,
        rt,
        &page_title,
        RectF::new(CONTENT_X, oy + title_y, cw, 40.0),
        &font,
        24.0,
        TextWeight::SemiBold,
        TextAlign::Leading,
        t.text_primary,
    );
    if searching && !rows.is_empty() {
        let n = rows.len();
        let unit = if n == 1 {
            st.loc.get_or("ResultSingle", "result")
        } else {
            st.loc.get_or("ResultPlural", "results")
        };
        draw_text(
            &mut st.ctx,
            rt,
            &format!("{n} {unit}"),
            RectF::new(CONTENT_X, oy + title_y + 6.0, cw - 4.0, 34.0),
            &font,
            12.5,
            TextWeight::Normal,
            TextAlign::Trailing,
            t.text_secondary,
        );
    }

    if rows.is_empty() && searching {
        let cx = CONTENT_X + cw * 0.5;
        let cy = view.y + view.height * 0.42;
        draw_glyph(
            &st.ctx.d2d_factory,
            rt,
            RectF::new(cx - 18.0, cy - 50.0, 36.0, 36.0),
            GlyphKind::Search,
            t.text_secondary.with_alpha(0.7),
        );
        draw_text(
            &mut st.ctx,
            rt,
            st.loc.get_or("NoSettingsFound", "No settings found"),
            RectF::new(CONTENT_X, cy, cw, 26.0),
            &font,
            15.0,
            TextWeight::SemiBold,
            TextAlign::Center,
            t.text_primary,
        );
        draw_text(
            &mut st.ctx,
            rt,
            st.loc.get_or(
                "TryDifferentWord",
                "Try a different word, or press Esc to clear the search",
            ),
            RectF::new(CONTENT_X, cy + 26.0, cw, 22.0),
            &font,
            12.5,
            TextWeight::Normal,
            TextAlign::Center,
            t.text_secondary,
        );
    }

    for &(a, b, head_y, card_top) in &cards {
        let card = RectF::new(CONTENT_X, oy + card_top, cw, (b - a) as f32 * ROW_H);
        let visible = card.bottom() >= view.y && oy + head_y <= view.bottom();
        if !visible {
            for r in &mut rows[a..b] {
                r.row_rect = RectF::default();
                r.hit_rect = RectF::default();
            }
            continue;
        }
        if !rows[a].group.is_empty() {
            draw_text(
                &mut st.ctx,
                rt,
                &rows[a].group,
                RectF::new(CONTENT_X + 2.0, oy + head_y, cw, 24.0),
                &font,
                13.5,
                TextWeight::SemiBold,
                TextAlign::Leading,
                t.text_primary,
            );
        }
        fill_rr(rt, br, card, CARD_R, t.settings_card);
        stroke_rr(rt, br, card, CARD_R, rim(&t, 0.6), 1.0);
        for (k, row) in rows.iter_mut().enumerate().take(b).skip(a) {
            let r = RectF::new(card.x, oy + row.content_y, cw, ROW_H);
            paint_row(st, rt, br, &t, row, k, r, k == a, k + 1 == b, view);
        }
    }

    rt.PopAxisAlignedClip();
    st.row_rects = rows;
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_row(
    st: &mut SettingsState,
    rt: &Rt,
    br: &Brush,
    t: &ThemeTokens,
    row: &mut SettingRow,
    idx: usize,
    r: RectF,
    first: bool,
    last: bool,
    view: RectF,
) {
    use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED;
    if r.bottom() < view.y || r.y > view.bottom() {
        row.row_rect = RectF::default();
        row.hit_rect = RectF::default();
        return;
    }
    row.row_rect = r;
    let font = t.interface_font.clone();
    let row_hover = st.hover == Hit::Row(idx) || st.hover == Hit::Control(idx);
    let ctl_hover = st.hover == Hit::Control(idx);
    let row_press = st.pressed == Hit::Row(idx) || st.pressed == Hit::Control(idx);
    let whole_row = matches!(
        row.control,
        RowControl::Toggle { .. } | RowControl::Cycle { .. } | RowControl::Text { .. }
    );
    if whole_row && (row_hover || row_press) {
        row_fill(
            rt,
            br,
            r,
            first,
            last,
            shade(t, if row_press { 0.6 } else { 1.0 }),
        );
    }
    if !first {
        hline(
            rt,
            br,
            r.x + ROW_PAD,
            r.right() - ROW_PAD,
            r.y,
            rim(t, 0.55),
        );
    }

    // Control geometry (right-aligned), then the text gets whatever is left.
    let right = r.right() - ROW_PAD;
    let cy = r.y + r.height * 0.5;
    let ctrl = match &row.control {
        RowControl::Toggle { .. } => RectF::new(right - 40.0, cy - 10.0, 40.0, 20.0),
        RowControl::Cycle { val, .. } => {
            let tw = st.ctx.measure_text(val, &font, 12.5, TextWeight::Normal);
            let bw = (tw + 50.0).clamp(132.0, 240.0);
            RectF::new(right - bw, cy - 16.0, bw, 32.0)
        }
        RowControl::Action { label, .. } => {
            let tw = st.ctx.measure_text(label, &font, 12.5, TextWeight::Normal);
            let bw = (tw + 40.0).max(96.0);
            RectF::new(right - bw, cy - 16.0, bw, 32.0)
        }
        RowControl::Slider { .. } => RectF::new(right - 52.0 - SLIDER_W, cy - 10.0, SLIDER_W, 20.0),
        RowControl::Text { .. } => RectF::new(right - TEXT_FIELD_W, cy - 16.0, TEXT_FIELD_W, 32.0),
    };
    let ctrl_left = match row.control {
        RowControl::Toggle { .. } => ctrl.x - 44.0, // "On" / "Off"
        _ => ctrl.x,
    };
    let text_w = (ctrl_left - 20.0 - (r.x + ROW_PAD)).max(40.0);
    // A subtitle that only repeats the card heading (widget category) is left out.
    let subtitle = if row.subtitle == row.group {
        ""
    } else {
        row.subtitle.as_str()
    };
    if subtitle.is_empty() {
        draw_text(
            &mut st.ctx,
            rt,
            &row.title,
            RectF::new(r.x + ROW_PAD, r.y, text_w, r.height),
            &font,
            13.5,
            TextWeight::Normal,
            TextAlign::Leading,
            t.text_primary,
        );
    } else {
        draw_text(
            &mut st.ctx,
            rt,
            &row.title,
            RectF::new(r.x + ROW_PAD, r.y + 11.0, text_w, 22.0),
            &font,
            13.5,
            TextWeight::Normal,
            TextAlign::Leading,
            t.text_primary,
        );
        draw_text(
            &mut st.ctx,
            rt,
            subtitle,
            RectF::new(r.x + ROW_PAD, r.y + 32.0, text_w, 19.0),
            &font,
            11.5,
            TextWeight::Normal,
            TextAlign::Leading,
            t.text_secondary,
        );
    }

    let hit = match &row.control {
        RowControl::Toggle { val, .. } => {
            draw_text(
                &mut st.ctx,
                rt,
                if *val {
                    st.loc.get_or("StateOnWord", "On")
                } else {
                    st.loc.get_or("StateOffWord", "Off")
                },
                RectF::new(ctrl.x - 44.0, r.y, 34.0, r.height),
                &font,
                12.5,
                TextWeight::Normal,
                TextAlign::Trailing,
                t.text_secondary,
            );
            let (on_col, off_track) = if row_hover || row_press {
                (
                    crate::render::primitives::lighten(t.accent, 0.08),
                    t.widget_card_hover,
                )
            } else {
                (t.accent, t.widget_card)
            };
            draw_toggle(rt, ctrl, *val, on_col, off_track, t.text_secondary);
            ctrl
        }
        RowControl::Cycle { val, id } => {
            let open = st.dropdown.as_ref().is_some_and(|d| &d.id == id);
            let fill = if row_press {
                t.widget_card
            } else if row_hover || open {
                t.widget_card_hover
            } else {
                t.widget_card
            };
            fill_rr(rt, br, ctrl, 6.0, fill);
            control_border(rt, br, t, ctrl, open);
            draw_text(
                &mut st.ctx,
                rt,
                val,
                RectF::new(ctrl.x + 12.0, ctrl.y, ctrl.width - 40.0, ctrl.height),
                &font,
                12.5,
                TextWeight::Normal,
                TextAlign::Leading,
                if row_press {
                    t.text_secondary
                } else {
                    t.text_primary
                },
            );
            chevron_down(rt, br, ctrl.right() - 17.0, cy, t.text_secondary);
            ctrl
        }
        RowControl::Action { label, id } => {
            let press = st.pressed == Hit::Control(idx);
            let fill = if press {
                t.widget_card
            } else if ctl_hover {
                t.widget_card_hover
            } else {
                t.widget_card
            };
            fill_rr(rt, br, ctrl, 6.0, fill);
            control_border(rt, br, t, ctrl, false);
            let col = if id == "quit_app" {
                t.danger
            } else if press {
                t.text_secondary
            } else {
                t.text_primary
            };
            draw_text(
                &mut st.ctx,
                rt,
                label,
                ctrl,
                &font,
                12.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                col,
            );
            ctrl
        }
        RowControl::Slider {
            frac,
            val_label,
            id,
        } => {
            let dragging = st.slider_drag.as_ref().is_some_and(|(d, _)| d == id);
            let core = if dragging {
                0.42
            } else if ctl_hover {
                0.62
            } else {
                0.5
            };
            draw_settings_slider(
                rt,
                br,
                ctrl,
                *frac,
                t.text_secondary.with_alpha(0.3),
                t.accent,
                crate::render::primitives::slider_thumb_color(t.is_dark),
                core,
            );
            draw_text(
                &mut st.ctx,
                rt,
                val_label,
                RectF::new(ctrl.right() + 6.0, r.y, 46.0, r.height),
                &font,
                12.5,
                TextWeight::Normal,
                TextAlign::Trailing,
                t.text_secondary,
            );
            // Generous grab area around the track.
            RectF::new(ctrl.x - 6.0, r.y + 10.0, ctrl.width + 12.0, r.height - 20.0)
        }
        RowControl::Text {
            val,
            placeholder,
            id,
        } => {
            let editing = st.editing.as_ref().is_some_and(|(eid, _)| eid == id);
            fill_rr(
                rt,
                br,
                ctrl,
                6.0,
                field_fill(t, ctl_hover || row_hover, editing),
            );
            stroke_rr(rt, br, ctrl, 6.0, t.border_rim, 1.0);
            if editing {
                fill_rr(
                    rt,
                    br,
                    RectF::new(ctrl.x + 3.0, ctrl.bottom() - 2.0, ctrl.width - 6.0, 2.0),
                    1.0,
                    t.accent,
                );
            } else {
                hline(
                    rt,
                    br,
                    ctrl.x + 5.0,
                    ctrl.right() - 5.0,
                    ctrl.bottom() - 1.0,
                    t.text_secondary.with_alpha(0.35),
                );
            }
            let inner = RectF::new(ctrl.x + 10.0, ctrl.y, ctrl.width - 20.0, ctrl.height);
            if !editing {
                let (txt, col) = if val.is_empty() {
                    (placeholder.as_str(), t.text_secondary)
                } else {
                    (val.as_str(), t.text_primary)
                };
                draw_text(
                    &mut st.ctx,
                    rt,
                    txt,
                    inner,
                    &font,
                    12.5,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    col,
                );
            } else {
                st.edit_inner = inner;
                let buf = edit_buf(st).to_string();
                let x_of = |st: &mut SettingsState, ci: usize| {
                    let b = byte_idx(&buf, ci);
                    st.ctx
                        .measure_text(&buf[..b], &font, 12.5, TextWeight::Normal)
                };
                let caret_x = x_of(st, st.caret);
                let full = x_of(st, usize::MAX);
                // Keep the caret inside the field.
                let room = inner.width - 2.0;
                if caret_x - st.text_scroll > room {
                    st.text_scroll = caret_x - room;
                } else if caret_x < st.text_scroll {
                    st.text_scroll = caret_x;
                }
                if full - st.text_scroll < room {
                    st.text_scroll = (full - room).max(0.0);
                }
                let sx = inner.x - st.text_scroll;
                rt.PushAxisAlignedClip(
                    &d2d_rect(
                        inner.x - 1.0,
                        ctrl.y + 2.0,
                        inner.width + 2.0,
                        ctrl.height - 4.0,
                    ),
                    D2D1_ANTIALIAS_MODE_ALIASED,
                );
                if let Some((a, b)) = sel_range(st) {
                    let (xa, xb) = (x_of(st, a), x_of(st, b));
                    fill_rr(
                        rt,
                        br,
                        RectF::new(sx + xa, ctrl.y + 7.0, xb - xa, ctrl.height - 14.0),
                        2.0,
                        t.accent.with_alpha(0.35),
                    );
                }
                if buf.is_empty() {
                    draw_text(
                        &mut st.ctx,
                        rt,
                        placeholder,
                        inner,
                        &font,
                        12.5,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        t.text_secondary,
                    );
                } else {
                    draw_text(
                        &mut st.ctx,
                        rt,
                        &buf,
                        RectF::new(sx, ctrl.y, full + 40.0, ctrl.height),
                        &font,
                        12.5,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        t.text_primary,
                    );
                }
                vline(
                    rt,
                    br,
                    sx + caret_x,
                    ctrl.y + 8.0,
                    ctrl.bottom() - 8.0,
                    t.text_primary,
                );
                rt.PopAxisAlignedClip();
            }
            ctrl
        }
    };
    row.hit_rect = hit;

    if st.focus == Focus::Row(idx) && st.focus_visible {
        stroke_rr(
            rt,
            br,
            RectF::new(r.x + 2.0, r.y + 2.0, r.width - 4.0, r.height - 4.0),
            6.0,
            t.accent,
            2.0,
        );
    }
}
