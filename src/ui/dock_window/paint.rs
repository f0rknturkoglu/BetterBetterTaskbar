use crate::config::{ClockStyle, DockEdge, DockLayout, DockSize, OpenIndicatorStyle};
use crate::layout::{FisheyeLayout, RectF};
use crate::render::engine::{d2d_color, d2d_rect, rgba_to_premul_bgra, TextAlign, TextWeight};
use crate::render::primitives::{
    draw_analog_clock, draw_button_bg, draw_fallback_plate, draw_folder_tile, draw_glass_surface,
    draw_glyph, draw_radial_spotlight, draw_ring_meter, draw_visualizer_bars, lighten, GlyphKind,
};
use crate::theme::{ColorRgba, ThemeTokens};
use crate::ui::window_base::draw_text;
use crate::widgets::{WidgetColumn, WidgetDataContext};
use chrono::Timelike;
use std::collections::HashMap;
use std::time::Instant;
use windows::core::Interface;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_BRUSH_PROPERTIES,
    D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_ROUNDED_RECT,
};

use super::*;

pub(super) unsafe fn paint_dock(st: &mut DockState, clip: Option<RectF>) {
    let Some(ref mut target) = st.target else {
        return;
    };
    let Some(rt) = target.rt() else {
        return;
    };
    // A brand-new / resized surface has undefined content: always paint it fully.
    let clip = if target.take_fresh() { None } else { clip };
    rt.BeginDraw();
    if let Some(c) = clip {
        rt.PushAxisAlignedClip(
            &d2d_rect(c.x, c.y, c.width, c.height),
            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
    }
    rt.Clear(Some(&d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.0))));

    let g = st.geometry.clone();
    let local_bar = RectF::new(
        g.bar_rect.x - g.window_rect.x,
        g.bar_rect.y - g.window_rect.y,
        g.bar_rect.width,
        g.bar_rect.height,
    );

    let resolved = st.tokens.resolve_dock_surface_full(
        &st.settings,
        st.dynamic_state,
        &st.active_exe_name,
        &st.active_window_title,
    );
    let (top, bot, border, bt, vis, hint_vis, use_liquid_glass) = (
        resolved.top,
        resolved.bot,
        resolved.border,
        resolved.border_thickness,
        resolved.visible,
        resolved.hint_visible,
        resolved.use_liquid_glass,
    );

    let radius = if st.settings.layout == DockLayout::FullWidth {
        0.0
    } else {
        st.tokens.dock_radius_override.unwrap_or(g.corner_radius)
    };
    let mut slots = st.slots.clone();
    // FLIP offsets for slots gliding to new places, and the dragged item under the cursor
    // (drawn last so it floats above its neighbours).
    for sl in slots.iter_mut() {
        if let Some(o) = st.reorder_offsets.get(&sl.key) {
            if g.is_vertical {
                sl.rect.y += o;
            } else {
                sl.rect.x += o;
            }
        }
    }
    // Slots animating out of the dock, drawn at their last on-screen position.
    for l in &st.leaving {
        let mut gs = l.slot.clone();
        gs.key = format!("leave:{}", l.slot.key);
        if g.is_vertical {
            gs.rect.y = l.axis_pos - g.window_rect.y;
        } else {
            gs.rect.x = l.axis_pos - g.window_rect.x;
        }
        slots.push(gs);
    }
    if let Some(ref d) = st.drag {
        if let Some(i) = slots.iter().position(|sl| sl.key == d.key) {
            let mut ds = slots.remove(i);
            if g.is_vertical {
                ds.rect.y = d.pos - d.grab;
            } else {
                ds.rect.x = d.pos - d.grab;
            }
            slots.push(ds);
        }
    }
    let mut pill_rects: Vec<RectF> = Vec::new();
    if st.settings.layout == DockLayout::Split && !g.is_vertical {
        let mut left_min = f32::MAX;
        let mut left_max = f32::MIN;
        let mut right_min = f32::MAX;
        let mut right_max = f32::MIN;
        for s in &slots {
            if is_right_pill(&s.kind) {
                right_min = right_min.min(s.rect.x);
                right_max = right_max.max(s.rect.right());
            } else {
                left_min = left_min.min(s.rect.x);
                left_max = left_max.max(s.rect.right());
            }
        }
        if left_min < left_max {
            pill_rects.push(RectF::new(
                (left_min - 8.0).max(local_bar.x),
                local_bar.y,
                (left_max - left_min + 16.0).min(local_bar.width),
                local_bar.height,
            ));
        }
        if right_min < right_max {
            pill_rects.push(RectF::new(
                (right_min - 8.0).max(local_bar.x),
                local_bar.y,
                (right_max - right_min + 16.0)
                    .min(local_bar.right() - (right_min - 8.0).max(local_bar.x)),
                local_bar.height,
            ));
        }
    }
    if pill_rects.is_empty() {
        pill_rects.push(local_bar);
    }

    // GPU liquid glass (HLSL refraction of the wallpaper behind the bar). Rendered per
    // pill only when an input changes; the Direct2D glass below is the fallback.
    let gpu_glass = if use_liquid_glass && vis && !st.liquid_glass_occluded {
        render_liquid_glass_pills(st, &pill_rects, radius)
    } else {
        None
    };
    if gpu_glass.is_none() {
        st.liquid_glass_cache.clear();
    }

    for (pill_idx, &pill) in pill_rects.iter().enumerate() {
        if let Some(ref glass) = gpu_glass {
            // The shader output is the whole surface: no tint layer and no dark ground
            // shadow underneath, so the glass never dims what is behind it.
            if let Some((bmp, dest)) = glass.get(pill_idx).and_then(|g| g.clone()) {
                rt.DrawBitmap(
                    &bmp,
                    Some(&dest),
                    1.0,
                    windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    None,
                );
            }
            continue;
        }
        if vis || hint_vis {
            let sheen = if use_liquid_glass {
                Some(ColorRgba::new(0.88, 0.94, 1.0, 0.34))
            } else if hint_vis {
                Some(st.tokens.sheen_color.with_alpha(0.35))
            } else {
                Some(st.tokens.sheen_color)
            };
            draw_glass_surface(&rt, pill, radius, top, bot, border, bt, sheen);
            if use_liquid_glass {
                // Chromatic refractive bevel rim accent (top warm + bottom cool edge)
                let inner = RectF::new(
                    pill.x + 1.0,
                    pill.y + 1.0,
                    (pill.width - 2.0).max(2.0),
                    (pill.height - 2.0).max(2.0),
                );
                if let Ok(br) = rt
                    .CreateSolidColorBrush(&d2d_color(ColorRgba::new(0.65, 0.88, 1.0, 0.24)), None)
                {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: d2d_rect(inner.x, inner.y, inner.width, inner.height),
                        radiusX: (radius - 1.0).max(0.0),
                        radiusY: (radius - 1.0).max(0.0),
                    };
                    rt.DrawRoundedRectangle(&rr, &br, 1.1, None);
                }
            }
        }
        if false && st.settings.hover_spotlight_enabled {
            if let Some((px, py)) = st.pointer_pos {
                if pill.contains(px, py) {
                    rt.PushAxisAlignedClip(
                        &d2d_rect(pill.x, pill.y, pill.width, pill.height),
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                    draw_radial_spotlight(
                        &rt,
                        px,
                        pill.y + pill.height * 0.5,
                        68.0,
                        pill.height * 0.68,
                        st.tokens.accent.with_alpha(0.18),
                    );
                    rt.PopAxisAlignedClip();
                }
            }
        }
    }

    let t_bg = Instant::now();
    let font = st.tokens.interface_font.clone();
    let lift_dir = if st.settings.edge == DockEdge::Top {
        -1.0
    } else {
        1.0
    };
    let max_lift_space = if st.settings.edge == DockEdge::Top {
        (g.window_rect.bottom() - g.bar_rect.bottom() - 2.0).max(12.0) as f64
    } else {
        (local_bar.y - 2.0).max(12.0) as f64
    };
    let dc: Option<ID2D1DeviceContext> = rt.cast().ok();
    let sz_rt = rt.GetSize();
    let overflow_h = !g.is_vertical && st.content_length > g.bar_rect.width - 20.0;
    if overflow_h {
        rt.PushAxisAlignedClip(
            &d2d_rect(
                local_bar.x + 24.0,
                0.0,
                (local_bar.width - 48.0).max(16.0),
                sz_rt.height,
            ),
            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
    }

    // Hairline divider between the app strip and the widget strip (single-pill layouts).
    // (The top status bar lays its items out in zones instead; no app strip there.)
    if st.settings.layout != DockLayout::Split && !g.is_vertical && st.role != BarRole::TopStatusBar
    {
        if let Some(i) = slots.iter().position(|s| is_right_pill(&s.kind)) {
            if i > 0 {
                let prev = slots[i - 1].rect;
                let x = ((prev.right() + slots[i].rect.x) * 0.5).round() + 0.5;
                let active = st.divider_drag.is_some()
                    || st
                        .pointer_pos
                        .is_some_and(|(px, py)| over_divider(st, px, py));
                if vis || active {
                    let h = local_bar.height * if active { 0.56 } else { 0.42 };
                    let y = local_bar.y + (local_bar.height - h) * 0.5;
                    let (col, w) = if active {
                        (st.tokens.accent, 2.0)
                    } else {
                        (st.tokens.border_rim, 1.0)
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(col), None) {
                        rt.DrawLine(
                            D2D_POINT_2F { x, y },
                            D2D_POINT_2F { x, y: y + h },
                            &br,
                            w,
                            None,
                        );
                    }
                }
            }
        }
    }

    let t_slots = Instant::now();
    for slot in &slots {
        // Partial repaint: skip everything outside the dirty region.
        if let Some(c) = clip {
            let r = slot.rect;
            if r.right() < c.x - 2.0
                || r.x > c.right() + 2.0
                || r.bottom() < c.y - 2.0
                || r.y > c.bottom() + 2.0
            {
                continue;
            }
        }
        let bounce = st.bounce_y.get(&slot.key).copied().unwrap_or(0.0);
        let lift = if slot.scale > 1.01 {
            FisheyeLayout::compute_safe_lift(slot.scale, 1.38, g.icon_size as f64, max_lift_space)
                as f32
        } else {
            0.0
        };
        let total_lift = (lift + bounce) * lift_dir;
        let is_hovered = st.hovered_slot_key.as_deref() == Some(slot.key.as_str());
        // Opening / closing transition: scale about the slot centre and fade.
        let transition = transition_factor(st, &slot.key)
            .map(|f| push_slot_transition(&rt, dc.as_ref(), slot.rect, f));
        // Keep size/position fractional: rounding to whole pixels makes the fisheye
        // growth advance in visible 1px steps instead of a smooth curve.
        let icon_sz = g.icon_size * slot.scale as f32;

        let top_bar = st.role == BarRole::TopStatusBar;
        match &slot.kind {
            SlotKind::Start if top_bar => {
                draw_icon_slot(
                    &rt,
                    st,
                    slot.rect,
                    15.0,
                    0.0,
                    GlyphKind::Start,
                    st.tokens.accent,
                    is_hovered,
                );
            }
            SlotKind::AppTitle { title } => {
                if is_hovered {
                    fill_compact_hover(&rt, st, slot.rect);
                }
                draw_text(
                    &mut st.ctx,
                    &rt,
                    title,
                    RectF::new(
                        slot.rect.x + 8.0,
                        slot.rect.y,
                        slot.rect.width - 12.0,
                        slot.rect.height,
                    ),
                    &font,
                    TOP_TITLE_SIZE,
                    TextWeight::Bold,
                    TextAlign::Leading,
                    st.tokens.text_primary,
                );
            }
            SlotKind::Widget {
                id,
                primary,
                secondary,
                progress,
                glyph,
                columns,
                ..
            } if top_bar => {
                paint_widget_compact(
                    st, &rt, slot.rect, is_hovered, id, primary, secondary, *progress, *glyph,
                    columns,
                );
            }
            SlotKind::Start => {
                draw_icon_slot(
                    &rt,
                    st,
                    slot.rect,
                    icon_sz * 0.92,
                    total_lift,
                    GlyphKind::Start,
                    st.tokens.accent,
                    is_hovered,
                );
            }
            SlotKind::Search => {
                draw_icon_slot(
                    &rt,
                    st,
                    slot.rect,
                    icon_sz * 0.80,
                    total_lift,
                    GlyphKind::Search,
                    st.tokens.text_primary,
                    is_hovered,
                );
            }
            SlotKind::TaskView => {
                draw_icon_slot(
                    &rt,
                    st,
                    slot.rect,
                    icon_sz * 0.80,
                    total_lift,
                    GlyphKind::TaskView,
                    st.tokens.text_primary,
                    is_hovered,
                );
            }
            SlotKind::Tray => {
                draw_icon_slot(
                    &rt,
                    st,
                    slot.rect,
                    SYS_GLYPH,
                    0.0,
                    GlyphKind::TrayChevron,
                    st.tokens.text_primary,
                    is_hovered,
                );
            }
            SlotKind::QuickSettingsCluster {
                wifi_on,
                master_volume,
                master_muted,
                battery_pct,
                night_light_on,
            } => {
                if is_hovered {
                    fill_capsule(&rt, st, slot.rect, st.tokens.widget_card_hover);
                } else if vis {
                    fill_capsule(&rt, st, slot.rect, st.tokens.widget_card.with_alpha(0.45));
                }
                let vol_glyph = if *master_muted || *master_volume <= 0.01 {
                    GlyphKind::Muted
                } else if *master_volume < 0.45 {
                    GlyphKind::SpeakerLow
                } else {
                    GlyphKind::Speaker
                };
                let wifi_glyph = if *wifi_on {
                    GlyphKind::Wifi
                } else {
                    GlyphKind::Network
                };
                let third_glyph = if battery_pct.is_some() {
                    GlyphKind::Battery
                } else if *night_light_on {
                    GlyphKind::NightLight
                } else {
                    GlyphKind::Bluetooth
                };
                let glyphs = [wifi_glyph, vol_glyph, third_glyph];
                let gs = SYS_GLYPH;
                let step = if g.is_vertical { 18.0 } else { 23.0 };
                let total_span = step * (glyphs.len() as f32 - 1.0);
                for (gi, gk) in glyphs.iter().enumerate() {
                    let off = -total_span * 0.5 + gi as f32 * step;
                    let cx =
                        slot.rect.x + slot.rect.width * 0.5 + if g.is_vertical { 0.0 } else { off };
                    let cy = slot.rect.y
                        + slot.rect.height * 0.5
                        + if g.is_vertical { off } else { 0.0 };
                    let col = if (gi == 0 && *wifi_on) || (gi == 2 && *night_light_on) {
                        st.tokens.text_primary
                    } else if gi == 1 && *master_muted {
                        st.tokens.warning
                    } else {
                        st.tokens.text_primary
                    };
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - gs * 0.5, cy - gs * 0.5, gs, gs),
                        *gk,
                        col,
                    );
                }
            }
            SlotKind::TrayPin { item } => {
                if is_hovered {
                    fill_capsule(&rt, st, slot.rect, st.tokens.widget_card_hover);
                }
                let isz = (icon_sz * 0.68).clamp(16.0, 28.0);
                let ir = RectF::new(
                    slot.rect.x + (slot.rect.width - isz) * 0.5,
                    slot.rect.y + (slot.rect.height - isz) * 0.5 - total_lift,
                    isz,
                    isz,
                );
                let px_opt = if !item.exe_path.is_empty() {
                    st.icon_cache
                        .get_or_load_exe_icon(&item.exe_path, None)
                        .cloned()
                } else {
                    None
                };
                let mut drawn = false;
                if let (Some(ref px), Some(ref mut t)) = (px_opt, &mut st.target) {
                    let key = format!("tray:{}", item.exe_path.to_ascii_lowercase());
                    if let Some(bmp) =
                        t.upload_bgra_bitmap(&key, px.width, px.height, &px.bgra_premul)
                    {
                        draw_bitmap_hq(&rt, dc.as_ref(), &bmp, ir);
                        drawn = true;
                    }
                }
                if !drawn {
                    let mono: String = item
                        .title
                        .chars()
                        .take(1)
                        .collect::<String>()
                        .to_uppercase();
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        &mono,
                        ir,
                        &font,
                        12.0,
                        TextWeight::SemiBold,
                        TextAlign::Center,
                        st.tokens.text_primary,
                    );
                }
            }
            SlotKind::ShowDesktop => {
                draw_icon_slot(
                    &rt,
                    st,
                    slot.rect,
                    SYS_GLYPH,
                    0.0,
                    GlyphKind::ShowDesktop,
                    st.tokens.text_primary,
                    is_hovered,
                );
            }
            SlotKind::RecycleBin { count } => {
                // Same size and colour as the Quick Settings glyphs next to it (it still
                // follows the fisheye scale, so it grows with its neighbours on hover).
                let (glyph, mut col) = if *count > 0 || st.recycle_count > 0 {
                    (GlyphKind::RecycleBinFull, st.tokens.text_primary)
                } else {
                    (GlyphKind::RecycleBin, st.tokens.text_primary)
                };
                // Drop animation: a sheet of paper tumbles into the bin, the bin squashes
                // on impact and springs back (damped), and a ripple spreads at its base.
                let isz = SYS_GLYPH * slot.scale as f32;
                let ir = RectF::new(
                    slot.rect.x + (slot.rect.width - isz) * 0.5,
                    slot.rect.y + (slot.rect.height - isz) * 0.5 - total_lift,
                    isz,
                    isz,
                );
                const IMPACT: f32 = 0.32;
                let anim_p = st
                    .bin_anim
                    .map(|t| (t.elapsed().as_millis() as f32 / BIN_ANIM_MS as f32).clamp(0.0, 1.0));
                let (mut sx, mut sy) = (1.0f32, 1.0f32);
                if let Some(p) = anim_p {
                    if p < IMPACT {
                        // Anticipation: the bin "opens up" a little as the paper nears.
                        let a = p / IMPACT;
                        let k = a * a * 0.07;
                        sy = 1.0 + k;
                        sx = 1.0 - k * 0.5;
                    } else {
                        let q = (p - IMPACT) / (1.0 - IMPACT);
                        let d = (-4.6 * q).exp() * (q * 15.0).cos();
                        sy = 1.0 - 0.22 * d;
                        sx = 1.0 + 0.14 * d;
                        let k = (-3.5 * q).exp();
                        let a = st.tokens.accent;
                        col = ColorRgba::new(
                            col.r + (a.r - col.r) * k,
                            col.g + (a.g - col.g) * k,
                            col.b + (a.b - col.b) * k,
                            col.a,
                        );
                    }
                }
                if is_hovered {
                    fill_capsule(&rt, st, slot.rect, st.tokens.widget_card_hover);
                }
                let mut base = Matrix3x2::default();
                rt.GetTransform(&mut base);
                let (bx, by) = (ir.x + ir.width * 0.5, ir.bottom());
                rt.SetTransform(&mat_mul(
                    &Matrix3x2 {
                        M11: sx,
                        M12: 0.0,
                        M21: 0.0,
                        M22: sy,
                        M31: bx * (1.0 - sx),
                        M32: by * (1.0 - sy),
                    },
                    &base,
                ));
                draw_glyph(&st.ctx.d2d_factory, &rt, ir, glyph, col);
                rt.SetTransform(&base);

                if let Some(p) = anim_p {
                    let accent = st.tokens.accent;
                    // Ripple on the "floor".
                    if p >= IMPACT {
                        let q = (p - IMPACT) / (1.0 - IMPACT);
                        if q < 0.75 {
                            let f = q / 0.75;
                            let r = isz * (0.38 + 0.55 * (1.0 - (1.0 - f).powi(2)));
                            if let Ok(br) = rt.CreateSolidColorBrush(
                                &d2d_color(accent.with_alpha(0.55 * (1.0 - f).powi(2))),
                                None,
                            ) {
                                let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                                    point:
                                        windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F {
                                            x: bx,
                                            y: by - isz * 0.06,
                                        },
                                    radiusX: r,
                                    radiusY: r * 0.32,
                                };
                                rt.DrawEllipse(&ell, &br, 2.0 * (1.0 - f) + 0.6, None);
                            }
                        }
                    }
                    // The falling sheet (gravity ease-in, spinning, shrinking into the bin).
                    let fall_end = IMPACT + 0.03;
                    if p < fall_end {
                        let a = (p / fall_end).min(1.0);
                        let e = a * a;
                        let y0 = ir.y - isz * 0.70;
                        let y1 = ir.y + isz * 0.40;
                        let cy = y0 + (y1 - y0) * e;
                        let cx = bx + isz * 0.22 * (1.0 - a);
                        let sc = 1.0 - 0.5 * a;
                        let alpha = if a > 0.78 {
                            ((1.0 - a) / 0.22).clamp(0.0, 1.0)
                        } else {
                            (a / 0.12).min(1.0)
                        };
                        let ang = (1.0 - a) * 0.9; // radians
                        let (c, sn) = (ang.cos(), ang.sin());
                        rt.SetTransform(&mat_mul(
                            &Matrix3x2 {
                                M11: c,
                                M12: sn,
                                M21: -sn,
                                M22: c,
                                M31: cx - cx * c + cy * sn,
                                M32: cy - cx * sn - cy * c,
                            },
                            &base,
                        ));
                        let (pw, ph) = (isz * 0.34 * sc, isz * 0.42 * sc);
                        let page = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                            rect: d2d_rect(cx - pw / 2.0, cy - ph / 2.0, pw, ph),
                            radiusX: 2.0 * sc,
                            radiusY: 2.0 * sc,
                        };
                        if let Ok(br) = rt.CreateSolidColorBrush(
                            &d2d_color(ColorRgba::new(1.0, 1.0, 1.0, 0.96 * alpha)),
                            None,
                        ) {
                            rt.FillRoundedRectangle(&page, &br);
                            br.SetColor(&d2d_color(accent.with_alpha(alpha)));
                            rt.DrawRoundedRectangle(&page, &br, 1.2, None);
                            for i in 0..3 {
                                let ly = cy - ph * 0.22 + i as f32 * ph * 0.2;
                                let lw = if i == 2 { pw * 0.35 } else { pw * 0.55 };
                                rt.FillRectangle(
                                    &d2d_rect(cx - pw * 0.28, ly, lw, (1.2 * sc).max(0.8)),
                                    &br,
                                );
                            }
                        }
                        rt.SetTransform(&base);
                    }
                }
            }
            SlotKind::Stack { folder, label } => {
                if is_hovered {
                    fill_capsule(&rt, st, slot.rect, st.tokens.widget_card_hover);
                }
                let ir = RectF::new(
                    slot.rect.x + (slot.rect.width - icon_sz) * 0.5,
                    slot.rect.y + (slot.rect.height - icon_sz) * 0.5 - total_lift,
                    icon_sz,
                    icon_sz,
                );
                let pixels = st.icon_cache.get_or_load_exe_icon(folder, None).cloned();
                let key = format!("icon:{}", folder.to_ascii_lowercase());
                let mut drawn = false;
                if let (Some(px), Some(t)) = (pixels, st.target.as_mut()) {
                    if let Some(bmp) =
                        t.upload_bgra_bitmap(&key, px.width, px.height, &px.bgra_premul)
                    {
                        draw_bitmap_hq(&rt, dc.as_ref(), &bmp, ir);
                        drawn = true;
                    }
                }
                if !drawn {
                    draw_folder_tile(
                        &st.ctx.d2d_factory,
                        &rt,
                        ir,
                        st.tokens.accent,
                        stack_overlay_glyph(label),
                    );
                }
            }
            SlotKind::App {
                exe_path,
                aumid,
                title,
                running,
                audio_playing,
                audio_muted,
                ..
            } => {
                let is_fg = running.as_ref().is_some_and(|r| r.has_foreground);
                let is_flashing = running.as_ref().is_some_and(|r| r.has_flashing);
                if is_fg {
                    fill_capsule(&rt, st, slot.rect, st.tokens.foreground_capsule);
                } else if is_flashing {
                    fill_capsule(&rt, st, slot.rect, st.tokens.warning.with_alpha(0.32));
                } else if is_hovered {
                    fill_capsule(&rt, st, slot.rect, st.tokens.widget_card_hover);
                }

                let ir = RectF::new(
                    slot.rect.x + (slot.rect.width - icon_sz) * 0.5,
                    slot.rect.y + (slot.rect.height - icon_sz) * 0.5 - total_lift,
                    icon_sz,
                    icon_sz,
                );

                let exe_key = exe_path.to_ascii_lowercase();
                let override_img = match st.icon_override_cache.get(&exe_key) {
                    Some(v) => v.clone(),
                    None => {
                        let v = st
                            .matcher
                            .resolve_app(aumid.as_deref(), Some(exe_path.as_str()));
                        st.icon_override_cache.insert(exe_key.clone(), v.clone());
                        v
                    }
                };
                let pixels_opt = st
                    .icon_cache
                    .get_or_load_app_icon(exe_path, aumid.as_deref(), override_img.as_deref())
                    .cloned();

                if let Some(ref px) = pixels_opt {
                    let mut draw_ir = ir;
                    if let Some(ref fb) = st.matcher.fallback {
                        let plate_bg = ColorRgba::from_hex(&fb.background).unwrap_or_else(|| {
                            px.dominant
                                .unwrap_or(st.tokens.widget_card)
                                .with_alpha(0.32)
                        });
                        draw_fallback_plate(&rt, ir, fb.shape, fb.corner_radius, plate_bg);
                        let inset = ir.width * (1.0 - fb.icon_scale) * 0.5;
                        draw_ir = RectF::new(
                            ir.x + inset,
                            ir.y + inset,
                            ir.width - inset * 2.0,
                            ir.height - inset * 2.0,
                        );
                    }
                    let key = if let Some(ref a) = aumid {
                        format!("aumid:{}", a.to_ascii_lowercase())
                    } else {
                        format!("icon:{}", exe_path.to_ascii_lowercase())
                    };
                    if let Some(ref mut t) = st.target {
                        if let Some(bmp) =
                            t.upload_bgra_bitmap(&key, px.width, px.height, &px.bgra_premul)
                        {
                            draw_bitmap_hq(&rt, dc.as_ref(), &bmp, draw_ir);
                        }
                    }
                } else {
                    // Monogram tile for apps without an icon.
                    if let Ok(br) =
                        rt.CreateSolidColorBrush(&d2d_color(st.tokens.widget_card), None)
                    {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(ir.x, ir.y, ir.width, ir.height),
                            radiusX: ir.width * 0.24,
                            radiusY: ir.width * 0.24,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                    }
                    let mono: String = title.chars().take(1).collect::<String>().to_uppercase();
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        &mono,
                        ir,
                        &font,
                        (ir.height * 0.46).max(10.0),
                        TextWeight::SemiBold,
                        TextAlign::Center,
                        st.tokens.text_primary,
                    );
                }

                // Running indicator (Dot / LargeDot / Line) & Unread / Window count badge
                if let Some(grp) = running {
                    let dot_col = if grp.has_foreground {
                        st.tokens.accent
                    } else if grp.has_flashing {
                        st.tokens.warning
                    } else {
                        st.tokens.text_secondary.with_alpha(0.75)
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(dot_col), None) {
                        let (dw, dh) = match st.settings.open_indicator_style {
                            OpenIndicatorStyle::Dot => {
                                if grp.has_foreground {
                                    (12.0, 3.0)
                                } else {
                                    (4.0, 3.0)
                                }
                            }
                            OpenIndicatorStyle::LargeDot => {
                                if grp.has_foreground {
                                    (16.0, 4.0)
                                } else {
                                    (6.0, 4.0)
                                }
                            }
                            OpenIndicatorStyle::Line => {
                                if grp.has_foreground {
                                    (18.0, 3.0)
                                } else {
                                    (10.0, 3.0)
                                }
                            }
                        };
                        // The indicator hugs the screen edge the dock is attached to.
                        let (ix, iy, iw, ih) = match st.settings.edge {
                            DockEdge::Top => (
                                slot.rect.x + (slot.rect.width - dw) * 0.5,
                                slot.rect.y + 1.0,
                                dw,
                                dh,
                            ),
                            DockEdge::Bottom => (
                                slot.rect.x + (slot.rect.width - dw) * 0.5,
                                slot.rect.bottom() - dh - 1.0,
                                dw,
                                dh,
                            ),
                            DockEdge::Left => (
                                slot.rect.x - 3.0,
                                slot.rect.y + (slot.rect.height - dw) * 0.5,
                                dh,
                                dw,
                            ),
                            DockEdge::Right => (
                                slot.rect.right() + 3.0 - dh,
                                slot.rect.y + (slot.rect.height - dw) * 0.5,
                                dh,
                                dw,
                            ),
                        };
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(ix.round(), iy.round(), iw, ih),
                            radiusX: dh * 0.5,
                            radiusY: dh * 0.5,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                    }
                    let unread = grp.unread_count;
                    let display_badge = if unread > 0 {
                        unread
                    } else if grp.badge_count > 1 {
                        grp.badge_count as u32
                    } else {
                        0
                    };
                    if st.settings.effective_notification_badges_enabled() && display_badge > 0 {
                        let badge_txt = if display_badge > 9 {
                            "9+".to_string()
                        } else {
                            display_badge.to_string()
                        };
                        let badge_col = if unread > 0 {
                            st.tokens.danger
                        } else {
                            st.tokens.accent
                        };
                        let bw = if badge_txt.len() > 1 { 19.0 } else { 15.0 };
                        let br_rect = RectF::new(ir.right() - bw + 4.0, ir.y - 4.0, bw, 15.0);
                        // Ring in the dock colour separates the badge from the icon.
                        if let Ok(br) =
                            rt.CreateSolidColorBrush(&d2d_color(top.with_alpha(1.0)), None)
                        {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: d2d_rect(
                                    br_rect.x - 1.5,
                                    br_rect.y - 1.5,
                                    br_rect.width + 3.0,
                                    br_rect.height + 3.0,
                                ),
                                radiusX: 9.0,
                                radiusY: 9.0,
                            };
                            rt.FillRoundedRectangle(&rr, &br);
                        }
                        if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(badge_col), None) {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: d2d_rect(br_rect.x, br_rect.y, br_rect.width, br_rect.height),
                                radiusX: 7.5,
                                radiusY: 7.5,
                            };
                            rt.FillRoundedRectangle(&rr, &br);
                        }
                        draw_text(
                            &mut st.ctx,
                            &rt,
                            &badge_txt,
                            br_rect,
                            &font,
                            9.0,
                            TextWeight::Bold,
                            TextAlign::Center,
                            ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                        );
                    }
                    // Window progress indicator (e.g. downloads / builds)
                    if let Some(frac) = grp.progress_pct {
                        let pw = ((slot.rect.width - 10.0) * frac.clamp(0.08, 1.0)).max(6.0);
                        let px_bar = slot.rect.x + 5.0;
                        let py_bar = (slot.rect.bottom() - 7.5).max(ir.bottom() - 2.0);
                        let pcol = if grp.progress_paused {
                            st.tokens.warning
                        } else {
                            st.tokens.success
                        };
                        if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(pcol), None) {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: d2d_rect(px_bar, py_bar, pw, 3.0),
                                radiusX: 1.5,
                                radiusY: 1.5,
                            };
                            rt.FillRoundedRectangle(&rr, &br);
                        }
                    }
                    // Subtle Always-on-Top accent dot (top-left of icon)
                    if grp.has_topmost {
                        if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(st.tokens.accent), None)
                        {
                            rt.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: ir.x + 3.0,
                                        y: ir.y + 3.0,
                                    },
                                    radiusX: 2.5,
                                    radiusY: 2.5,
                                },
                                &br,
                            );
                        }
                    }
                    // Per-app audio indicator (bottom-right of icon)
                    if *audio_playing || *audio_muted {
                        let ax = ir.right() - 7.0;
                        let ay = ir.bottom() - 7.0;
                        let acol = if *audio_muted {
                            st.tokens.warning
                        } else {
                            st.tokens.accent
                        };
                        if let Ok(br) =
                            rt.CreateSolidColorBrush(&d2d_color(top.with_alpha(0.95)), None)
                        {
                            rt.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: ax, y: ay },
                                    radiusX: 7.0,
                                    radiusY: 7.0,
                                },
                                &br,
                            );
                        }
                        let gk = if *audio_muted {
                            GlyphKind::Muted
                        } else {
                            GlyphKind::Speaker
                        };
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(ax - 5.0, ay - 5.0, 10.0, 10.0),
                            gk,
                            acol,
                        );
                    }
                }
            }
            SlotKind::Widget {
                id,
                primary,
                secondary,
                progress,
                glyph,
                columns,
                media_active,
                media_playing,
                viz_active,
            } => {
                let card = widget_card_rect(slot.rect);
                if is_hovered || vis {
                    let bg = if is_hovered {
                        st.tokens.widget_card_hover
                    } else {
                        st.tokens.widget_card
                    };
                    let card_r = st.tokens.widget_radius.min(card.height * 0.5);
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bg), None) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(card.x, card.y, card.width, card.height),
                            radiusX: card_r,
                            radiusY: card_r,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                    }
                }

                let small = !g.is_vertical
                    && st
                        .settings
                        .widget_sizes
                        .get(slot.key.strip_prefix("widget:").unwrap_or(id.as_str()))
                        .is_some_and(|v| v == "small");
                if small {
                    // Icon-only tile (e.g. a moon / sun for Night light).
                    if let Some(gk) = glyph {
                        let sz = (card.height * 0.6).min(card.width * 0.7);
                        let col = if id == "NightLight" {
                            st.tokens.accent
                        } else {
                            st.tokens.text_primary
                        };
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(
                                card.x + (card.width - sz) / 2.0,
                                card.y + (card.height - sz) / 2.0,
                                sz,
                                sz,
                            ),
                            *gk,
                            col,
                        );
                    } else {
                        draw_text(
                            &mut st.ctx,
                            &rt,
                            primary,
                            card,
                            &font,
                            11.0,
                            TextWeight::SemiBold,
                            TextAlign::Center,
                            st.tokens.text_primary,
                        );
                    }
                } else if g.is_vertical {
                    paint_widget_vertical(
                        st, &rt, &font, card, id, primary, secondary, *progress, *glyph, columns,
                    );
                } else if id == "Media" {
                    paint_media_tile(
                        st,
                        &rt,
                        card,
                        primary,
                        secondary,
                        *media_active,
                        *media_playing,
                        *viz_active,
                    );
                } else if id == "Clock" && st.settings.clock_style == ClockStyle::AnalogMinimal {
                    let dial_r = (card.height * 0.34).clamp(9.0, 14.0);
                    let now_local = chrono::Local::now();
                    draw_analog_clock(
                        &rt,
                        card.x + W_PAD + dial_r,
                        card.y + card.height * 0.5,
                        dial_r,
                        now_local.hour(),
                        now_local.minute(),
                        now_local.second(),
                        st.tokens.text_secondary,
                        st.tokens.text_primary,
                        st.tokens.accent,
                    );
                    let left = card.x + W_PAD + dial_r * 2.0 + LEAD_GAP;
                    let tw = (card.right() - W_PAD - left).max(20.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                } else if id == "Clock" && st.settings.clock_style == ClockStyle::Flip {
                    let tile_h = card.height - 10.0;
                    let ty = card.y + 5.0;
                    if let Ok(tile_br) = rt.CreateSolidColorBrush(
                        &d2d_color(ColorRgba::new(0.06, 0.07, 0.09, 0.78)),
                        None,
                    ) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(card.x + 5.0, ty, card.width - 10.0, tile_h),
                            radiusX: 6.0,
                            radiusY: 6.0,
                        };
                        rt.FillRoundedRectangle(&rr, &tile_br);
                    }
                    if let Ok(hinge_br) = rt.CreateSolidColorBrush(
                        &d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.55)),
                        None,
                    ) {
                        let mid_y = (ty + tile_h * 0.5).round() + 0.5;
                        rt.DrawLine(
                            D2D_POINT_2F {
                                x: card.x + 5.0,
                                y: mid_y,
                            },
                            D2D_POINT_2F {
                                x: card.right() - 5.0,
                                y: mid_y,
                            },
                            &hinge_br,
                            1.0,
                            None,
                        );
                    }
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        primary,
                        RectF::new(card.x + 5.0, ty, card.width - 10.0, tile_h),
                        &font,
                        15.0,
                        TextWeight::Bold,
                        TextAlign::Center,
                        ColorRgba::new(0.96, 0.97, 0.99, 1.0),
                    );
                } else if id == "Clock" {
                    let tw = card.width - W_PAD * 2.0;
                    draw_two_lines_sized(
                        st,
                        &rt,
                        &font,
                        card.x + W_PAD,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Center,
                        CLOCK_SIZE * widget_font_scale(st.settings.size),
                    );
                } else if !columns.is_empty() {
                    paint_columns(st, &rt, &font, card, *glyph, columns);
                } else {
                    let mut left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let fg = st.tokens.text_primary;
                    // Icon-only tiles (Notifications, Do Not Disturb, ...) centre the icon
                    // in the card instead of leaving it in the leading slot.
                    let solo = display_primary(id, primary, true).is_empty()
                        && secondary.trim().is_empty();
                    let lead_cx = if solo {
                        card.x + card.width * 0.5
                    } else {
                        left + LEAD_SIZE * 0.5
                    };
                    match (progress, glyph) {
                        (Some(frac), g) => {
                            let ring_r = LEAD_SIZE * 0.5 - 1.5;
                            let cx = left + LEAD_SIZE * 0.5;
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.6,
                                *frac,
                                st.tokens.text_secondary.with_alpha(0.22),
                                if id == "BluetoothBattery" {
                                    crate::widgets::wireless_ring_color(
                                        &st.tokens,
                                        (*frac * 100.0).round() as u8,
                                        false,
                                    )
                                } else {
                                    load_color(&st.tokens, *frac, id)
                                },
                            );
                            if let Some(gk) = g {
                                let gs = if id == "BluetoothBattery" { 13.0 } else { 12.0 };
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(cx - gs * 0.5, cy - gs * 0.5, gs, gs),
                                    *gk,
                                    fg,
                                );
                            }
                            left += LEAD_SIZE + LEAD_GAP;
                        }
                        (None, Some(gk)) => {
                            let gs = 18.0;
                            // The PowerToys Hub shows the real PowerToys logo.
                            let logo = if id == "PowerToys" {
                                let exe = st
                                    .powertoys_exe
                                    .get_or_insert_with(|| {
                                        crate::platform::powertoys::detect_powertoys_exe()
                                            .map(|p| p.to_string_lossy().into_owned())
                                    })
                                    .clone();
                                let r = RectF::new(lead_cx - 10.0, cy - 10.0, 20.0, 20.0);
                                exe.is_some_and(|e| draw_exe_icon(st, &rt, dc.as_ref(), &e, r))
                            } else {
                                false
                            };
                            if !logo {
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(lead_cx - gs * 0.5, cy - gs * 0.5, gs, gs),
                                    *gk,
                                    fg,
                                );
                            }
                            left += LEAD_SIZE + LEAD_GAP;
                        }
                        (None, None) => {}
                    }
                    let tw = (card.right() - W_PAD - left).max(16.0);
                    let align = if progress.is_none() && glyph.is_none() {
                        TextAlign::Center
                    } else {
                        TextAlign::Leading
                    };
                    let p = display_primary(id, primary, glyph.is_some());
                    draw_two_lines(st, &rt, &font, left, card, tw, &p, secondary, align);
                }
            }
        }
        if let Some(saved) = transition {
            pop_slot_transition(&rt, dc.as_ref(), saved);
        }
    }

    if overflow_h {
        rt.PopAxisAlignedClip();
        let container_len = g.bar_rect.width - 48.0;
        let cs = 14.0;
        let cy = local_bar.y + (local_bar.height - cs) * 0.5;
        let pill_h = (local_bar.height - 10.0).max(20.0);
        let pill_y = local_bar.y + (local_bar.height - pill_h) * 0.5;
        if st.scroll_offset > 0.5 {
            if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(st.tokens.widget_card), None) {
                let rr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(local_bar.x + 2.0, pill_y, 20.0, pill_h),
                    radiusX: 7.0,
                    radiusY: 7.0,
                };
                rt.FillRoundedRectangle(&rr, &br);
            }
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(local_bar.x + 5.0, cy, cs, cs),
                GlyphKind::ChevronLeft,
                st.tokens.accent,
            );
        }
        if st.scroll_offset < st.content_length - container_len - 0.5 {
            if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(st.tokens.widget_card), None) {
                let rr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(local_bar.right() - 22.0, pill_y, 20.0, pill_h),
                    radiusX: 7.0,
                    radiusY: 7.0,
                };
                rt.FillRoundedRectangle(&rr, &br);
            }
            draw_glyph(
                &st.ctx.d2d_factory,
                &rt,
                RectF::new(local_bar.right() - 19.0, cy, cs, cs),
                GlyphKind::ChevronRight,
                st.tokens.accent,
            );
        }
    }

    if clip.is_some() {
        rt.PopAxisAlignedClip();
    }

    // Drag-to-unpin badge & floating hover tooltip (drawn outside clip in window headroom).
    if let Some(ref d) = st.drag {
        if d.unpin_armed {
            if let Some(slot) = slots.iter().find(|s| s.key == d.key) {
                let sz = rt.GetSize();
                let label = st.loc.get_or("ReleaseToUnpin", "Release to Unpin");
                let tw = st
                    .ctx
                    .measure_text(label, &font, 11.0, TextWeight::SemiBold)
                    + 18.0;
                let th = 22.0;
                let tx = (slot.rect.x + (slot.rect.width - tw) * 0.5)
                    .clamp(4.0, (sz.width - tw - 4.0).max(4.0));
                let ty = if st.settings.edge == DockEdge::Top {
                    (local_bar.bottom() + 6.0).min((sz.height - th - 2.0).max(2.0))
                } else {
                    (local_bar.y - th - 6.0).max(2.0)
                };
                draw_button_bg(&rt, RectF::new(tx, ty, tw, th), st.tokens.danger, false);
                draw_text(
                    &mut st.ctx,
                    &rt,
                    label,
                    RectF::new(tx, ty, tw, th),
                    &font,
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                );
            }
        }
    } else if !st.hidden_by_autohide {
        if let Some(ref hkey) = st.hovered_slot_key {
            if let Some(slot) = slots.iter().find(|s| s.key == *hkey) {
                let tip: Option<String> = match &slot.kind {
                    SlotKind::Start => Some(st.loc.get_or("Start", "Start").into()),
                    SlotKind::Search => Some(st.loc.get_or("Search", "Search").into()),
                    SlotKind::TaskView => Some(st.loc.get_or("TaskView", "Task View").into()),
                    SlotKind::Tray => Some(st.loc.get_or("BackgroundApps", "System Tray").into()),
                    SlotKind::QuickSettingsCluster { .. } => {
                        Some(st.loc.get_or("QuickSettings", "Quick Settings").into())
                    }
                    SlotKind::ShowDesktop => {
                        Some(st.loc.get_or("ShowDesktop", "Show Desktop").into())
                    }
                    SlotKind::RecycleBin { count } => {
                        let base = st.loc.get_or("RecycleBin", "Recycle Bin");
                        Some(if *count > 0 {
                            format!("{base} ({count})")
                        } else {
                            base.into()
                        })
                    }
                    SlotKind::Stack { label, .. } => Some(label.clone()),
                    SlotKind::TrayPin { item } => Some(item.title.clone()),
                    SlotKind::App { title, running, .. } => {
                        if running.as_ref().is_none_or(|r| r.windows.is_empty()) {
                            Some(title.clone())
                        } else {
                            None
                        }
                    }
                    SlotKind::AppTitle { .. } => None,
                    SlotKind::Widget { id, .. } => {
                        let compact = st
                            .settings
                            .widget_sizes
                            .get(id.as_str())
                            .is_some_and(|v| v == "small");
                        compact.then(|| id.clone())
                    }
                };
                if let Some(label) = tip {
                    if !label.is_empty() {
                        let sz = rt.GetSize();
                        let tw = (st
                            .ctx
                            .measure_text(&label, &font, 11.0, TextWeight::SemiBold)
                            + 16.0)
                            .min(180.0);
                        let th = 22.0;
                        let tx = (slot.rect.x + (slot.rect.width - tw) * 0.5)
                            .clamp(4.0, (sz.width - tw - 4.0).max(4.0));
                        let ty = if st.settings.edge == DockEdge::Top {
                            (local_bar.bottom() + 6.0).min((sz.height - th - 2.0).max(2.0))
                        } else {
                            (local_bar.y - th - 6.0).max(2.0)
                        };
                        let pill = RectF::new(tx, ty, tw, th);
                        draw_button_bg(
                            &rt,
                            pill,
                            st.tokens.menu_material_top.with_alpha(0.96),
                            false,
                        );
                        if let Ok(br) =
                            rt.CreateSolidColorBrush(&d2d_color(st.tokens.border_rim), None)
                        {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: d2d_rect(pill.x, pill.y, pill.width, pill.height),
                                radiusX: 6.0,
                                radiusY: 6.0,
                            };
                            rt.DrawRoundedRectangle(&rr, &br, 1.0, None);
                        }
                        draw_text(
                            &mut st.ctx,
                            &rt,
                            &label,
                            pill,
                            &font,
                            11.0,
                            TextWeight::SemiBold,
                            TextAlign::Center,
                            st.tokens.text_primary,
                        );
                    }
                }
            }
        }
    }

    let t_end = Instant::now();
    let end_res = rt.EndDraw(None, None);
    if frame_stats_enabled() {
        let now = Instant::now();
        PAINT_PROFILE.with(|pp| {
            let mut pp = pp.borrow_mut();
            pp.0 += 1;
            pp.1 += (t_slots - t_bg).as_secs_f64();
            pp.2 += (t_end - t_slots).as_secs_f64();
            pp.3 += (now - t_end).as_secs_f64();
            if pp.0 >= 120 {
                crate::log::info(format!(
                    "PAINT_PROFILE avg over {} frames: background={:.2}ms slots={:.2}ms end_draw={:.2}ms",
                    pp.0,
                    pp.1 / pp.0 as f64 * 1000.0,
                    pp.2 / pp.0 as f64 * 1000.0,
                    pp.3 / pp.0 as f64 * 1000.0
                ));
                *pp = (0, 0.0, 0.0, 0.0);
            }
        });
    }
    if end_res.is_err() {
        if let Some(t) = st.target.as_mut() {
            t.release();
        }
    }
}

// ---------------------------------------------------------------------------------------
// Widget tile layout constants & helpers (shared by measuring, painting and hit-testing)
// ---------------------------------------------------------------------------------------

/// Horizontal padding inside a widget card.
const W_PAD: f32 = 10.0;
/// Leading visual (ring meter / glyph) box size.
const LEAD_SIZE: f32 = 24.0;
/// Gap between the leading visual and the text column.
const LEAD_GAP: f32 = 8.0;
/// Gap between stat columns.
const COL_GAP: f32 = 12.0;
const PRIMARY_SIZE: f32 = 12.5;
const SECONDARY_SIZE: f32 = 10.5;
const CLOCK_SIZE: f32 = 13.5;
const LABEL_SIZE: f32 = 9.0;
const MEDIA_TEXT_MIN: f32 = 72.0;
const MEDIA_TEXT_MAX: f32 = 168.0;
const MEDIA_BTN: f32 = 26.0;

/// The card rectangle a widget occupies inside its slot.
pub(super) fn widget_card_rect(slot: RectF) -> RectF {
    RectF::new(
        slot.x + 2.0,
        slot.y + 3.0,
        slot.width - 4.0,
        slot.height - 6.0,
    )
}

fn media_art_size(card: RectF) -> f32 {
    (card.height - 10.0).clamp(22.0, 34.0)
}

/// Prev / Play-Pause / Next button rects, right-aligned inside the media card.
pub(super) fn media_control_rects(card: RectF) -> [RectF; 3] {
    let y = card.y + (card.height - MEDIA_BTN) * 0.5;
    let right = card.right() - 6.0;
    [
        RectF::new(right - MEDIA_BTN * 3.0, y, MEDIA_BTN, MEDIA_BTN),
        RectF::new(right - MEDIA_BTN * 2.0, y, MEDIA_BTN, MEDIA_BTN),
        RectF::new(right - MEDIA_BTN, y, MEDIA_BTN, MEDIA_BTN),
    ]
}

fn visualizer_width(bar_count: usize) -> f32 {
    (bar_count.clamp(4, 32) as f32 * 4.5 - 2.0).clamp(16.0, 72.0)
}

/// Normalises digits so width measurement does not change with the value itself.
fn digit_template(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect()
}

pub(super) fn widget_glyph(id: &str, data: &WidgetDataContext<'_>) -> Option<GlyphKind> {
    Some(match id {
        "Audio" => {
            if data.master_muted || data.master_volume <= 0.001 {
                GlyphKind::Muted
            } else if data.master_volume < 0.5 {
                GlyphKind::SpeakerLow
            } else {
                GlyphKind::Speaker
            }
        }
        "NightLight" => {
            if data.night_light_on {
                GlyphKind::NightLight
            } else {
                GlyphKind::Weather
            }
        }
        "Microphone" => {
            if data.mic_muted {
                GlyphKind::MicOff
            } else {
                GlyphKind::Mic
            }
        }
        "Weather" | "SunriseSunset" | "Brightness" | "DayProgress" => GlyphKind::Weather,
        "Stopwatch" | "Countdown" | "Focus" => GlyphKind::Timer,
        "ScreenTime" => GlyphKind::Clock,
        "TopCpu" => GlyphKind::Cpu,
        "TopRam" => GlyphKind::Memory,
        "NetSpeed" => GlyphKind::Network,
        "Battery" => GlyphKind::Battery,
        "BluetoothBattery" => data
            .wireless
            .first()
            .map(|d| crate::widgets::wireless_glyph(d.kind))
            .unwrap_or(GlyphKind::Bluetooth),
        "Storage" => GlyphKind::Disk,
        "UsbEject" => GlyphKind::Usb,
        "OnScreenKeyboard" | "KeyboardLayout" => GlyphKind::Keyboard,
        "Notifications" | "DoNotDisturb" => GlyphKind::Bell,
        "QuickSettings" => GlyphKind::Wifi,
        "Todos" => GlyphKind::Check,
        "Notes" => GlyphKind::Note,
        "Calendar" => GlyphKind::Calendar,
        "RecentFiles" => GlyphKind::Document,
        "Crypto" | "Currency" => GlyphKind::Coin,
        "GitHubActivity" => GlyphKind::Chart,
        "VirtualDesktops" => GlyphKind::TaskView,
        "PowerMenu" => GlyphKind::Power,
        "ClipboardQuick" => GlyphKind::Clipboard,
        "ActiveWindow" => GlyphKind::ShowDesktop,
        "Screenshot" => GlyphKind::Camera,
        "ColorPicker" => GlyphKind::Eyedropper,
        "PowerToys" => GlyphKind::Focus,
        "CustomScript" => GlyphKind::Spark,
        other if other.starts_with("custom:") => GlyphKind::Spark,
        other if other.starts_with("AiLimits") || other.starts_with("AiUsage") => GlyphKind::Spark,
        _ => return None,
    })
}

/// Strips decorative symbol prefixes ("⏻ Power", "☀ 40%") when a real glyph is drawn.
fn display_primary(id: &str, primary: &str, has_glyph: bool) -> String {
    if !has_glyph || id == "NetSpeed" {
        return primary.to_string();
    }
    let trimmed = primary.trim_start_matches(|c: char| {
        !(c.is_alphanumeric() || c == '—' || c == '-' || c == '+' || c == '$')
    });
    trimmed.trim_start().to_string()
}

fn load_color(tokens: &ThemeTokens, frac: f32, id: &str) -> ColorRgba {
    let is_load = matches!(id, "SystemStats" | "TopCpu" | "Storage") || id.starts_with("Ai");
    if is_load && frac >= 0.85 {
        tokens.danger
    } else if is_load && frac >= 0.65 {
        tokens.warning
    } else {
        tokens.accent
    }
}

fn stack_overlay_glyph(label: &str) -> Option<GlyphKind> {
    let l = label.to_lowercase();
    if l.contains("download") || l.contains("indir") || l.contains("İndir") {
        Some(GlyphKind::Download)
    } else if l.contains("doc") || l.contains("belge") {
        Some(GlyphKind::Document)
    } else if l.contains("pic") || l.contains("resim") || l.contains("photo") {
        Some(GlyphKind::Picture)
    } else if l.contains("music") || l.contains("müzik") {
        Some(GlyphKind::Music)
    } else {
        None
    }
}

/// How long a widget must need less room before its slot is allowed to shrink.
const WIDTH_SHRINK_DELAY_SECS: u64 = 10;

pub(super) fn sticky_width(
    floors: &mut HashMap<String, (f32, Instant)>,
    key: &str,
    measured: f32,
) -> f32 {
    let now = Instant::now();
    match floors.get_mut(key) {
        Some((floor, since)) => {
            if measured >= *floor - 0.5 {
                *floor = measured.max(*floor);
                *since = now;
                *floor
            } else if since.elapsed().as_secs() >= WIDTH_SHRINK_DELAY_SECS {
                *floor = measured;
                *since = now;
                measured
            } else {
                *floor
            }
        }
        None => {
            floors.insert(key.to_string(), (measured, now));
            measured
        }
    }
}

fn widget_font_scale(size: DockSize) -> f32 {
    match size {
        DockSize::Compact => 1.0,
        DockSize::Medium => 1.05,
        DockSize::Large => 1.12,
    }
}

// ---------------------------------------------------------------- top status bar (compact)

const C_PAD: f32 = 8.0;
const C_LEAD: f32 = 14.0;
const C_LEAD_GAP: f32 = 6.0;
const C_PRIMARY: f32 = 12.0;
const C_SECONDARY: f32 = 11.0;
const C_COL_GAP: f32 = 10.0;

fn compact_secondary(id: &str, secondary: &str) -> bool {
    !secondary.is_empty() && secondary.chars().count() <= 22 && id != "Clock"
}

/// Single-line width for the top status bar: lead, primary and (short) secondary text.
pub(super) fn measure_widget_compact(
    st: &mut DockState,
    tile: &crate::widgets::WidgetRenderText,
    glyph: Option<GlyphKind>,
    columns: &[WidgetColumn],
) -> f32 {
    let font = st.tokens.interface_font.clone();
    let ctx = &mut st.ctx;
    if tile.id == "Clock" {
        let text = compact_clock_text(&tile.primary, &tile.secondary);
        return (ctx.measure_text(
            &digit_template(&text),
            &font,
            C_PRIMARY,
            TextWeight::SemiBold,
        ) + C_PAD * 2.0
            + 6.0)
            .ceil();
    }
    let lead = if glyph.is_some() || tile.progress_frac.is_some() {
        C_LEAD + C_LEAD_GAP
    } else {
        0.0
    };
    let body = if !columns.is_empty() {
        let mut w = 0.0;
        for (i, c) in columns.iter().enumerate() {
            if i > 0 {
                w += C_COL_GAP;
            }
            w += ctx.measure_text(&c.label, &font, C_SECONDARY, TextWeight::SemiBold) + 4.0;
            w += ctx
                .measure_text(&c.value, &font, C_PRIMARY, TextWeight::SemiBold)
                .max(ctx.measure_text(&c.template, &font, C_PRIMARY, TextWeight::SemiBold));
        }
        w
    } else {
        let p = display_primary(&tile.id, &tile.primary, glyph.is_some());
        let mut w = ctx.measure_text(&digit_template(&p), &font, C_PRIMARY, TextWeight::SemiBold);
        if p.ends_with('%') {
            w = w.max(ctx.measure_text("100%", &font, C_PRIMARY, TextWeight::SemiBold));
        }
        if compact_secondary(&tile.id, &tile.secondary) {
            w += 6.0
                + ctx.measure_text(
                    &digit_template(&tile.secondary),
                    &font,
                    C_SECONDARY,
                    TextWeight::Normal,
                );
        }
        w
    };
    (C_PAD * 2.0 + lead + body.min(260.0)).ceil().max(30.0)
}

fn compact_clock_text(time: &str, date: &str) -> String {
    if date.is_empty() {
        time.to_string()
    } else {
        format!("{date}   {time}")
    }
}

unsafe fn fill_compact_hover(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    st: &DockState,
    r: RectF,
) {
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(st.tokens.widget_card_hover), None) {
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(r.x, r.y, r.width, r.height),
            radiusX: 7.0,
            radiusY: 7.0,
        };
        rt.FillRoundedRectangle(&rr, &br);
    }
}

/// Menu-bar style widget: no card, a soft capsule on hover, everything on one line.
#[allow(clippy::too_many_arguments)]
unsafe fn paint_widget_compact(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    r: RectF,
    hovered: bool,
    id: &str,
    primary: &str,
    secondary: &str,
    progress: Option<f32>,
    glyph: Option<GlyphKind>,
    columns: &[WidgetColumn],
) {
    if hovered {
        fill_compact_hover(rt, st, r);
    }
    let font = st.tokens.interface_font.clone();
    let fg = st.tokens.text_primary;
    let fg2 = st.tokens.text_secondary;
    let cy = r.y + r.height * 0.5;
    if id == "Clock" {
        let text = compact_clock_text(primary, secondary);
        draw_text(
            &mut st.ctx,
            rt,
            &text,
            r,
            &font,
            C_PRIMARY,
            TextWeight::SemiBold,
            TextAlign::Center,
            fg,
        );
        return;
    }
    let mut x = r.x + C_PAD;
    match (progress, glyph) {
        (Some(frac), _) => {
            let col = if id == "BluetoothBattery" {
                crate::widgets::wireless_ring_color(&st.tokens, (frac * 100.0).round() as u8, false)
            } else {
                load_color(&st.tokens, frac, id)
            };
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                x + C_LEAD * 0.5,
                cy,
                C_LEAD * 0.5 - 1.0,
                1.8,
                frac,
                fg2.with_alpha(0.25),
                col,
            );
            x += C_LEAD + C_LEAD_GAP;
        }
        (None, Some(gk)) => {
            let solo = columns.is_empty()
                && display_primary(id, primary, true).is_empty()
                && secondary.trim().is_empty();
            let gx = if solo {
                r.x + (r.width - C_LEAD) * 0.5
            } else {
                x
            };
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(gx, cy - C_LEAD * 0.5, C_LEAD, C_LEAD),
                gk,
                fg,
            );
            x += C_LEAD + C_LEAD_GAP;
        }
        (None, None) => {}
    }
    let right = r.right() - C_PAD;
    if !columns.is_empty() {
        for (i, c) in columns.iter().enumerate() {
            if i > 0 {
                x += C_COL_GAP;
            }
            let lw = st
                .ctx
                .measure_text(&c.label, &font, C_SECONDARY, TextWeight::SemiBold);
            draw_text(
                &mut st.ctx,
                rt,
                &c.label,
                RectF::new(x, r.y, lw + 1.0, r.height),
                &font,
                C_SECONDARY,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg2,
            );
            x += lw + 4.0;
            let vw = st
                .ctx
                .measure_text(&c.value, &font, C_PRIMARY, TextWeight::SemiBold)
                .max(
                    st.ctx
                        .measure_text(&c.template, &font, C_PRIMARY, TextWeight::SemiBold),
                );
            let col = c
                .frac
                .map(|f| load_color(&st.tokens, f, id))
                .filter(|_| c.frac.is_some_and(|f| f >= 0.85))
                .unwrap_or(fg);
            draw_text(
                &mut st.ctx,
                rt,
                &c.value,
                RectF::new(x, r.y, (vw + 1.0).min(right - x), r.height),
                &font,
                C_PRIMARY,
                TextWeight::SemiBold,
                TextAlign::Leading,
                col,
            );
            x += vw;
        }
        return;
    }
    let p = display_primary(id, primary, glyph.is_some());
    let mut pw = st
        .ctx
        .measure_text(&p, &font, C_PRIMARY, TextWeight::SemiBold);
    if p.ends_with('%') {
        pw = pw.max(
            st.ctx
                .measure_text("100%", &font, C_PRIMARY, TextWeight::SemiBold),
        );
    }
    draw_text(
        &mut st.ctx,
        rt,
        &p,
        RectF::new(x, r.y, (pw + 1.0).min(right - x), r.height),
        &font,
        C_PRIMARY,
        TextWeight::SemiBold,
        TextAlign::Leading,
        fg,
    );
    x += pw + 6.0;
    if compact_secondary(id, secondary) && x < right {
        draw_text(
            &mut st.ctx,
            rt,
            secondary,
            RectF::new(x, r.y, right - x, r.height),
            &font,
            C_SECONDARY,
            TextWeight::Normal,
            TextAlign::Leading,
            fg2,
        );
    }
}

/// Measures the width a widget slot needs so that no text gets cut.
pub(super) fn measure_widget_width(
    st: &mut DockState,
    tile: &crate::widgets::WidgetRenderText,
    glyph: Option<GlyphKind>,
    columns: &[WidgetColumn],
    media: Option<(bool, bool)>,
    card_h: f32,
) -> f32 {
    let font = st.tokens.interface_font.clone();
    let fs = widget_font_scale(st.settings.size);
    let p_sz = PRIMARY_SIZE * fs;
    let s_sz = SECONDARY_SIZE * fs;
    let c_sz = CLOCK_SIZE * fs;
    let l_sz = LABEL_SIZE * fs;
    let ctx = &mut st.ctx;
    let inner = if let Some((controls, viz)) = media {
        let art = media_art_size(RectF::new(0.0, 0.0, 10.0, card_h));
        let text = ctx
            .measure_text(&tile.primary, &font, p_sz, TextWeight::SemiBold)
            .max(ctx.measure_text(&tile.secondary, &font, s_sz, TextWeight::Normal))
            .clamp(MEDIA_TEXT_MIN, MEDIA_TEXT_MAX);
        let mut w = 5.0 + art + 9.0 + text;
        if viz {
            w += 10.0 + visualizer_width(st.settings.taskbar_visualizer_bar_count);
        }
        if controls {
            w += 6.0 + MEDIA_BTN * 3.0 + 6.0;
        } else {
            w += W_PAD;
        }
        return w + 4.0;
    } else if tile.id == "Clock" && st.settings.clock_style == ClockStyle::Flip {
        ctx.measure_text(
            &digit_template(&tile.primary),
            &font,
            15.0 * fs,
            TextWeight::Bold,
        ) + 16.0
    } else if tile.id == "Clock" {
        let t = ctx.measure_text(
            &digit_template(&tile.primary),
            &font,
            c_sz,
            TextWeight::SemiBold,
        );
        let d = ctx.measure_text(&tile.secondary, &font, s_sz, TextWeight::Normal);
        let mut w = t.max(d) + W_PAD * 2.0;
        if st.settings.clock_style == ClockStyle::AnalogMinimal {
            // Dial diameter + gap, matching the painter's geometry.
            w += (card_h * 0.34).clamp(9.0, 14.0) * 2.0 + LEAD_GAP;
        }
        w
    } else if !columns.is_empty() {
        let mut total = 0.0;
        for c in columns {
            let lw = ctx.measure_text(&c.label, &font, l_sz, TextWeight::SemiBold);
            let vw = ctx
                .measure_text(&c.value, &font, p_sz, TextWeight::SemiBold)
                .max(ctx.measure_text(&c.template, &font, p_sz, TextWeight::SemiBold));
            total += lw.max(vw);
        }
        total += COL_GAP * (columns.len().saturating_sub(1)) as f32;
        let lead = if glyph.is_some() {
            LEAD_SIZE + LEAD_GAP
        } else {
            0.0
        };
        W_PAD * 2.0 + 4.0 + lead + total
    } else {
        let p = display_primary(&tile.id, &tile.primary, glyph.is_some());
        let mut pw = ctx.measure_text(&digit_template(&p), &font, p_sz, TextWeight::SemiBold);
        if p.ends_with('%') {
            pw = pw.max(ctx.measure_text("100%", &font, p_sz, TextWeight::SemiBold));
        }
        let mut sw = ctx.measure_text(&tile.secondary, &font, s_sz, TextWeight::Normal);
        if tile.id == "NetSpeed" {
            // Values hop between "7 KB/s", "978 B/s" and "12.4 MB/s" every second.
            pw = pw.max(ctx.measure_text("↓ 000.0 MB/s", &font, p_sz, TextWeight::SemiBold));
            sw = sw.max(ctx.measure_text("↑ 000.0 MB/s", &font, s_sz, TextWeight::Normal));
        }
        let lead = if glyph.is_some() || tile.progress_frac.is_some() {
            LEAD_SIZE + LEAD_GAP
        } else {
            0.0
        };
        W_PAD * 2.0 + lead + pw.max(sw).min(180.0)
    };
    (inner + 4.0).ceil().max(52.0)
}

unsafe fn fill_capsule(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    st: &DockState,
    slot: RectF,
    color: ColorRgba,
) {
    if !st.settings.icon_highlight {
        return;
    }
    let h = (st.geometry.icon_size + 14.0).min(slot.height - 2.0);
    let w = (slot.width - 4.0).max(h.min(slot.width));
    let x = slot.x + (slot.width - w) * 0.5;
    let y = slot.y + (slot.height - h) * 0.5;
    let r = (st.tokens.widget_radius).min(h * 0.5);
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(color), None) {
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(x, y, w, h),
            radiusX: r,
            radiusY: r,
        };
        rt.FillRoundedRectangle(&rr, &br);
    }
}

/// Draws a bitmap with high-quality cubic downsampling when the target supports it.
/// Draws an executable's icon (shared icon cache + GPU bitmap cache). False if the icon
/// could not be loaded.
unsafe fn draw_exe_icon(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    dc: Option<&ID2D1DeviceContext>,
    exe: &str,
    r: RectF,
) -> bool {
    let Some(px) = st.icon_cache.get_or_load_exe_icon(exe, None).cloned() else {
        return false;
    };
    let Some(t) = st.target.as_mut() else {
        return false;
    };
    let key = format!("exeicon:{}", exe.to_ascii_lowercase());
    let Some(bmp) = t.upload_bgra_bitmap(&key, px.width, px.height, &px.bgra_premul) else {
        return false;
    };
    draw_bitmap_hq(rt, dc, &bmp, r);
    true
}

unsafe fn draw_bitmap_hq(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    dc: Option<&ID2D1DeviceContext>,
    bmp: &windows::Win32::Graphics::Direct2D::ID2D1Bitmap,
    r: RectF,
) {
    let dest = d2d_rect(r.x, r.y, r.width, r.height);
    if let Some(dc) = dc {
        dc.DrawBitmap(
            bmp,
            Some(&dest),
            1.0,
            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
            None,
            None,
        );
    } else {
        rt.DrawBitmap(
            bmp,
            Some(&dest),
            1.0,
            windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_two_lines(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    font: &str,
    left: f32,
    card: RectF,
    tw: f32,
    primary: &str,
    secondary: &str,
    align: TextAlign,
) {
    let fs = widget_font_scale(st.settings.size);
    draw_two_lines_sized(
        st,
        rt,
        font,
        left,
        card,
        tw,
        primary,
        secondary,
        align,
        PRIMARY_SIZE * fs,
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_two_lines_sized(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    font: &str,
    left: f32,
    card: RectF,
    tw: f32,
    primary: &str,
    secondary: &str,
    align: TextAlign,
    primary_size: f32,
) {
    let fg = st.tokens.text_primary;
    let fg2 = st.tokens.text_secondary;
    let sec_size = SECONDARY_SIZE * widget_font_scale(st.settings.size);
    if secondary.is_empty() {
        draw_text(
            &mut st.ctx,
            rt,
            primary,
            RectF::new(left, card.y, tw, card.height),
            font,
            primary_size,
            TextWeight::SemiBold,
            align,
            fg,
        );
        return;
    }
    let p_h = primary_size + 5.0;
    let s_h = sec_size + 4.0;
    let top = card.y + ((card.height - p_h - s_h) * 0.5).round();
    draw_text(
        &mut st.ctx,
        rt,
        primary,
        RectF::new(left, top, tw, p_h),
        font,
        primary_size,
        TextWeight::SemiBold,
        align,
        fg,
    );
    draw_text(
        &mut st.ctx,
        rt,
        secondary,
        RectF::new(left, top + p_h - 1.0, tw, s_h),
        font,
        sec_size,
        TextWeight::Normal,
        align,
        fg2,
    );
}

/// Labelled value columns, each with an optional thin load meter.
unsafe fn paint_columns(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    font: &str,
    card: RectF,
    glyph: Option<GlyphKind>,
    columns: &[WidgetColumn],
) {
    let fs = widget_font_scale(st.settings.size);
    let p_sz = PRIMARY_SIZE * fs;
    let l_sz = LABEL_SIZE * fs;
    let mut x = card.x + W_PAD;
    if let Some(gk) = glyph {
        let gs = 18.0;
        draw_glyph(
            &st.ctx.d2d_factory,
            rt,
            RectF::new(
                x + (LEAD_SIZE - gs) * 0.5,
                card.y + (card.height - gs) * 0.5,
                gs,
                gs,
            ),
            gk,
            st.tokens.text_primary,
        );
        x += LEAD_SIZE + LEAD_GAP;
    }
    let label_h = l_sz + 4.0;
    let value_h = p_sz + 5.0;
    let meter_h = 2.5;
    let block_h = label_h + value_h + 2.0 + meter_h;
    let top = card.y + ((card.height - block_h) * 0.5).round();
    let n = columns.len();
    for (i, c) in columns.iter().enumerate() {
        let lw = st
            .ctx
            .measure_text(&c.label, font, l_sz, TextWeight::SemiBold);
        let vw = st
            .ctx
            .measure_text(&c.value, font, p_sz, TextWeight::SemiBold)
            .max(
                st.ctx
                    .measure_text(&c.template, font, p_sz, TextWeight::SemiBold),
            );
        let cw = lw.max(vw);
        draw_text(
            &mut st.ctx,
            rt,
            &c.label,
            RectF::new(x, top, cw + 2.0, label_h),
            font,
            l_sz,
            TextWeight::SemiBold,
            TextAlign::Leading,
            st.tokens.text_secondary,
        );
        draw_text(
            &mut st.ctx,
            rt,
            &c.value,
            RectF::new(x, top + label_h - 1.0, cw + 2.0, value_h),
            font,
            p_sz,
            TextWeight::SemiBold,
            TextAlign::Leading,
            st.tokens.text_primary,
        );
        if let Some(frac) = c.frac {
            let my = top + label_h + value_h + 1.0;
            if let Ok(tb) = rt
                .CreateSolidColorBrush(&d2d_color(st.tokens.text_secondary.with_alpha(0.22)), None)
            {
                let rr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(x, my, cw, meter_h),
                    radiusX: meter_h * 0.5,
                    radiusY: meter_h * 0.5,
                };
                rt.FillRoundedRectangle(&rr, &tb);
            }
            let f = frac.clamp(0.0, 1.0);
            if f > 0.005 {
                if let Ok(fb) = rt.CreateSolidColorBrush(
                    &d2d_color(load_color(&st.tokens, f, "SystemStats")),
                    None,
                ) {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: d2d_rect(x, my, (cw * f).max(meter_h), meter_h),
                        radiusX: meter_h * 0.5,
                        radiusY: meter_h * 0.5,
                    };
                    rt.FillRoundedRectangle(&rr, &fb);
                }
            }
        }
        x += cw;
        if i + 1 < n {
            x += COL_GAP;
        }
    }
}

/// Media tile: rounded cover art, title/artist, live spectrum and transport buttons.
#[allow(clippy::too_many_arguments)]
unsafe fn paint_media_tile(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    card: RectF,
    title: &str,
    artist: &str,
    media_active: bool,
    playing: bool,
    viz_active: bool,
) {
    let font = st.tokens.interface_font.clone();
    let art = media_art_size(card);
    let art_rect = RectF::new(card.x + 5.0, card.y + (card.height - art) * 0.5, art, art);
    let art_r = (st.tokens.widget_radius - 3.0).clamp(4.0, 8.0);
    let art_rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(art_rect.x, art_rect.y, art_rect.width, art_rect.height),
        radiusX: art_r,
        radiusY: art_r,
    };

    let mut art_drawn = false;
    if let Some((tw, th, ref rgba)) = st.media_thumb_rgba {
        if let Some(ref mut t) = st.target {
            let cached = t.get_cached_bitmap("dock_media_art");
            let bmp = cached.or_else(|| {
                let bgra = rgba_to_premul_bgra(rgba);
                t.upload_bgra_bitmap("dock_media_art", tw, th, &bgra)
            });
            if let Some(bmp) = bmp {
                let props = D2D1_BITMAP_BRUSH_PROPERTIES {
                    extendModeX: D2D1_EXTEND_MODE_CLAMP,
                    extendModeY: D2D1_EXTEND_MODE_CLAMP,
                    interpolationMode:
                        windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                };
                if let Ok(bb) = rt.CreateBitmapBrush(&bmp, Some(&props), None) {
                    // Centre-crop the cover into the rounded square.
                    let scale = (art / tw.max(1) as f32).max(art / th.max(1) as f32);
                    let dx = art_rect.x + (art - tw as f32 * scale) * 0.5;
                    let dy = art_rect.y + (art - th as f32 * scale) * 0.5;
                    bb.SetTransform(&Matrix3x2 {
                        M11: scale,
                        M12: 0.0,
                        M21: 0.0,
                        M22: scale,
                        M31: dx,
                        M32: dy,
                    });
                    rt.FillRoundedRectangle(&art_rr, &bb);
                    art_drawn = true;
                }
            }
        }
    }
    if !art_drawn {
        if let Ok(br) =
            rt.CreateSolidColorBrush(&d2d_color(st.tokens.accent.with_alpha(0.18)), None)
        {
            rt.FillRoundedRectangle(&art_rr, &br);
        }
        let gs = art * 0.52;
        draw_glyph(
            &st.ctx.d2d_factory,
            rt,
            RectF::new(
                art_rect.x + (art - gs) * 0.5,
                art_rect.y + (art - gs) * 0.5,
                gs,
                gs,
            ),
            GlyphKind::Music,
            st.tokens.accent,
        );
    }

    let text_left = art_rect.right() + 9.0;
    let controls = st.settings.taskbar_widget_controls_enabled && media_active;
    let mut text_right = card.right() - W_PAD;
    if controls {
        let btns = media_control_rects(card);
        let hover = st.pointer_pos;
        let paused = !playing;
        for (i, b) in btns.iter().enumerate() {
            let is_play = i == 1;
            let hovered = hover.is_some_and(|(px, py)| b.contains(px, py));
            let cx = b.x + b.width * 0.5;
            let cy = b.y + b.height * 0.5;
            if is_play {
                let r = 11.5;
                let col = if hovered {
                    lighten(st.tokens.accent, 0.15)
                } else {
                    st.tokens.accent
                };
                if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(col), None) {
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: r,
                            radiusY: r,
                        },
                        &br,
                    );
                }
            } else if hovered {
                if let Ok(br) =
                    rt.CreateSolidColorBrush(&d2d_color(st.tokens.widget_card_hover), None)
                {
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: 11.5,
                            radiusY: 11.5,
                        },
                        &br,
                    );
                }
            }
            let (gk, gs, col) = match i {
                0 => (GlyphKind::Previous, 12.0, st.tokens.text_primary),
                1 => (
                    if paused {
                        GlyphKind::Play
                    } else {
                        GlyphKind::Pause
                    },
                    11.0,
                    ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                ),
                _ => (GlyphKind::Next, 12.0, st.tokens.text_primary),
            };
            // Play triangles look off-centre unless nudged right a hair.
            let nudge = if gk == GlyphKind::Play { 1.0 } else { 0.0 };
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - gs * 0.5 + nudge, cy - gs * 0.5, gs, gs),
                gk,
                col,
            );
        }
        text_right = btns[0].x - 6.0;
    }
    if viz_active {
        // Same width the layout reserved (bar-count setting), so the text never
        // reflows when the spectrum goes quiet.
        let viz_w = visualizer_width(st.settings.taskbar_visualizer_bar_count);
        if st.viz_live && !st.visualizer_bars.is_empty() {
            let viz_rect = RectF::new(
                text_right - viz_w,
                card.y + card.height * 0.28,
                viz_w,
                card.height * 0.44,
            );
            draw_visualizer_bars(
                rt,
                viz_rect,
                &st.visualizer_bars,
                st.tokens.accent.with_alpha(0.9),
                false,
            );
        }
        text_right -= viz_w + 10.0;
    }
    let tw = (text_right - text_left).max(24.0);
    draw_two_lines(
        st,
        rt,
        &font,
        text_left,
        card,
        tw,
        title,
        artist,
        TextAlign::Leading,
    );
}

/// `a` then `b` (Direct2D row-vector convention).
/// Starts drawing a slot that is `f` (0..1) of the way into the dock: scaled about its
/// centre and faded through an opacity layer. Returns what `pop_slot_transition` needs.
unsafe fn push_slot_transition(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    dc: Option<&ID2D1DeviceContext>,
    r: RectF,
    f: f32,
) -> (Matrix3x2, bool) {
    use windows::Win32::Graphics::Direct2D::{
        ID2D1Layer, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_LAYER_OPTIONS1_NONE,
        D2D1_LAYER_PARAMETERS1,
    };
    let mut base = Matrix3x2::default();
    rt.GetTransform(&mut base);
    let s = 0.45 + 0.55 * f;
    let (cx, cy) = (r.x + r.width * 0.5, r.y + r.height * 0.5);
    rt.SetTransform(&mat_mul(
        &Matrix3x2 {
            M11: s,
            M12: 0.0,
            M21: 0.0,
            M22: s,
            M31: cx * (1.0 - s),
            M32: cy * (1.0 - s),
        },
        &base,
    ));
    let layered = if let Some(dc) = dc {
        let params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: d2d_rect(r.x - 40.0, r.y - 60.0, r.width + 80.0, r.height + 120.0),
            geometricMask: std::mem::ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: f.clamp(0.0, 1.0),
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        dc.PushLayer(&params, None::<&ID2D1Layer>);
        true
    } else {
        false
    };
    (base, layered)
}

unsafe fn pop_slot_transition(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    dc: Option<&ID2D1DeviceContext>,
    saved: (Matrix3x2, bool),
) {
    if saved.1 {
        if let Some(dc) = dc {
            dc.PopLayer();
        }
    }
    rt.SetTransform(&saved.0);
}

fn mat_mul(a: &Matrix3x2, b: &Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21,
        M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21,
        M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31,
        M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}

/// One size for the small monochrome system glyphs on the right of the dock
/// (Quick Settings cluster, tray chevron, recycle bin, Show desktop).
const SYS_GLYPH: f32 = 16.0;

#[allow(clippy::too_many_arguments)]
unsafe fn draw_icon_slot(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    st: &DockState,
    slot_rect: RectF,
    icon_sz: f32,
    lift: f32,
    glyph: GlyphKind,
    color: ColorRgba,
    hovered: bool,
) {
    if hovered {
        fill_capsule(rt, st, slot_rect, st.tokens.widget_card_hover);
    }
    let ir = RectF::new(
        slot_rect.x + (slot_rect.width - icon_sz) * 0.5,
        slot_rect.y + (slot_rect.height - icon_sz) * 0.5 - lift,
        icon_sz,
        icon_sz,
    );
    draw_glyph(&st.ctx.d2d_factory, rt, ir, glyph, color);
}

// ---------------------------------------------------------------------------------------
// Vertical (Left / Right edge) widget tiles
//
// A vertical dock is only ~40px wide, so the horizontal two-line tiles cannot fit.
// Widgets collapse to narrow stacked tiles: a ring/glyph over a short value, stat
// columns stacked as rows, and the media widget as just its cover art.
// ---------------------------------------------------------------------------------------

const V_ROW: f32 = 30.0;

/// Slot length (height) of a widget in a vertical dock.
pub(super) fn vertical_widget_len(
    tile: &crate::widgets::WidgetRenderText,
    glyph: Option<GlyphKind>,
    columns: &[WidgetColumn],
    card_w: f32,
) -> f32 {
    let inner = if tile.id == "Media" {
        card_w
    } else if tile.id == "Clock" {
        if tile.secondary.is_empty() {
            30.0
        } else {
            42.0
        }
    } else if !columns.is_empty() {
        columns.len() as f32 * V_ROW + 6.0
    } else if glyph.is_some() || tile.progress_frac.is_some() {
        if tile.primary.is_empty() {
            32.0
        } else {
            48.0
        }
    } else {
        32.0
    };
    inner + 6.0
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_widget_vertical(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    font: &str,
    card: RectF,
    id: &str,
    primary: &str,
    secondary: &str,
    progress: Option<f32>,
    glyph: Option<GlyphKind>,
    columns: &[WidgetColumn],
) {
    let fg = st.tokens.text_primary;
    let fg2 = st.tokens.text_secondary;
    let cx = card.x + card.width * 0.5;
    if id == "Media" {
        // Cover art (or the music-note placeholder) filling the tile.
        let inset = 3.0;
        let art = RectF::new(
            card.x + inset,
            card.y + inset,
            card.width - inset * 2.0,
            card.height - inset * 2.0,
        );
        let r = (st.tokens.widget_radius - 3.0).clamp(4.0, 8.0);
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(art.x, art.y, art.width, art.height),
            radiusX: r,
            radiusY: r,
        };
        let mut drawn = false;
        if let Some((tw, th, ref rgba)) = st.media_thumb_rgba {
            if let Some(ref mut t) = st.target {
                let bmp = t.get_cached_bitmap("dock_media_art").or_else(|| {
                    let bgra = rgba_to_premul_bgra(rgba);
                    t.upload_bgra_bitmap("dock_media_art", tw, th, &bgra)
                });
                if let Some(bmp) = bmp {
                    let props = D2D1_BITMAP_BRUSH_PROPERTIES {
                        extendModeX: D2D1_EXTEND_MODE_CLAMP,
                        extendModeY: D2D1_EXTEND_MODE_CLAMP,
                        interpolationMode:
                            windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    };
                    if let Ok(bb) = rt.CreateBitmapBrush(&bmp, Some(&props), None) {
                        let s = (art.width / tw.max(1) as f32).max(art.height / th.max(1) as f32);
                        bb.SetTransform(&Matrix3x2 {
                            M11: s,
                            M12: 0.0,
                            M21: 0.0,
                            M22: s,
                            M31: art.x + (art.width - tw as f32 * s) * 0.5,
                            M32: art.y + (art.height - th as f32 * s) * 0.5,
                        });
                        rt.FillRoundedRectangle(&rr, &bb);
                        drawn = true;
                    }
                }
            }
        }
        if !drawn {
            if let Ok(br) =
                rt.CreateSolidColorBrush(&d2d_color(st.tokens.accent.with_alpha(0.18)), None)
            {
                rt.FillRoundedRectangle(&rr, &br);
            }
            let gs = art.width * 0.5;
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - gs * 0.5, art.y + (art.height - gs) * 0.5, gs, gs),
                GlyphKind::Music,
                st.tokens.accent,
            );
        }
        return;
    }

    let text_rect = |y: f32, h: f32| RectF::new(card.x + 1.0, y, card.width - 2.0, h);
    if id == "Clock" {
        let lines = if secondary.is_empty() { 1.0 } else { 2.0 };
        let top = card.y + (card.height - lines * 15.0) * 0.5;
        draw_text(
            &mut st.ctx,
            rt,
            primary,
            text_rect(top, 16.0),
            font,
            11.5,
            TextWeight::SemiBold,
            TextAlign::Center,
            fg,
        );
        if !secondary.is_empty() {
            // Short date only ("25 Nov") — the weekday will not fit.
            let short: String = secondary
                .split(", ")
                .last()
                .unwrap_or(secondary)
                .to_string();
            draw_text(
                &mut st.ctx,
                rt,
                &short,
                text_rect(top + 15.0, 14.0),
                font,
                9.0,
                TextWeight::Normal,
                TextAlign::Center,
                fg2,
            );
        }
        return;
    }

    if !columns.is_empty() {
        let mut y = card.y + 3.0;
        for c in columns {
            draw_text(
                &mut st.ctx,
                rt,
                &c.label,
                text_rect(y + 1.0, 11.0),
                font,
                8.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg2,
            );
            draw_text(
                &mut st.ctx,
                rt,
                &c.value,
                text_rect(y + 11.0, 15.0),
                font,
                11.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            if let Some(f) = c.frac {
                let w = card.width - 14.0;
                let x = card.x + 7.0;
                let my = y + V_ROW - 3.5;
                if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(fg2.with_alpha(0.22)), None) {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: d2d_rect(x, my, w, 2.0),
                        radiusX: 1.0,
                        radiusY: 1.0,
                    };
                    rt.FillRoundedRectangle(&rr, &br);
                    br.SetColor(&d2d_color(load_color(&st.tokens, f, "SystemStats")));
                    let rr = D2D1_ROUNDED_RECT {
                        rect: d2d_rect(x, my, (w * f.clamp(0.0, 1.0)).max(2.0), 2.0),
                        radiusX: 1.0,
                        radiusY: 1.0,
                    };
                    rt.FillRoundedRectangle(&rr, &br);
                }
            }
            y += V_ROW;
        }
        return;
    }

    let p = display_primary(id, primary, glyph.is_some());
    if glyph.is_some() || progress.is_some() {
        let has_text = !p.is_empty();
        let lead = 22.0;
        let top = if has_text {
            card.y + 5.0
        } else {
            card.y + (card.height - lead) * 0.5
        };
        let cy = top + lead * 0.5;
        if let Some(f) = progress {
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                f,
                fg2.with_alpha(0.22),
                load_color(&st.tokens, f, id),
            );
        }
        if let Some(gk) = glyph {
            let gs = if progress.is_some() { 11.0 } else { 17.0 };
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - gs * 0.5, cy - gs * 0.5, gs, gs),
                gk,
                fg,
            );
        }
        if has_text {
            draw_text(
                &mut st.ctx,
                rt,
                &p,
                text_rect(top + lead + 2.0, 15.0),
                font,
                10.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
        }
    } else {
        draw_text(
            &mut st.ctx,
            rt,
            &p,
            card,
            font,
            10.5,
            TextWeight::SemiBold,
            TextAlign::Center,
            fg,
        );
    }
}

type GlassBitmap = Option<(
    windows::Win32::Graphics::Direct2D::ID2D1Bitmap,
    windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F,
)>;

/// Renders (or reuses) the HLSL liquid glass for every pill and returns the uploaded
/// bitmaps with their destination rects in local DIPs. `None` = use Direct2D glass.
unsafe fn render_liquid_glass_pills(
    st: &mut DockState,
    pills: &[RectF],
    radius: f32,
) -> Option<Vec<GlassBitmap>> {
    use crate::render::liquid_glass::{GlassAdapt, GlassParams, LiquidGlassEngine};
    let s = st.scale.max(0.5);
    let wr = st.geometry.window_rect;
    let origin = ((wr.x * s).round(), (wr.y * s).round());
    let lg: &mut LiquidGlassEngine = st.liquid_glass.as_mut()?;
    if !lg.is_active() {
        return None;
    }
    let generation = lg.backdrop_generation();
    if generation == 0 {
        return None;
    }
    let refraction = st.settings.liquid_glass_refraction;
    let dispersion = st.settings.liquid_glass_dispersion;
    let frost = st.settings.liquid_glass_frost;
    let dark = st.tokens.is_dark;
    // "Dock Surface Opacity" only adds a whisper of luminous white on top of macOS's
    // luminance tone: liquid glass never gets a dark veil.
    let amount = st.settings.dock_surface.opacity.clamp(0.0, 1.0) as f32;
    let tint = [
        1.0,
        1.0,
        1.0,
        if dark {
            0.03 * amount
        } else {
            0.02 + 0.06 * amount
        },
    ];
    st.liquid_glass_cache.truncate(pills.len());
    let mut out = Vec::with_capacity(pills.len());
    for (i, pill) in pills.iter().enumerate() {
        let rect = (
            origin.0 + pill.x * s,
            origin.1 + pill.y * s,
            pill.width * s,
            pill.height * s,
        );
        let cursor = st.pointer_pos.and_then(|(px, py)| {
            if pill.contains(px, py) {
                // Quantised so tiny pointer jitter does not re-render.
                let q = 2.0;
                Some((
                    ((origin.0 + px * s) / q).round() * q,
                    ((origin.1 + py * s) / q).round() * q,
                ))
            } else {
                None
            }
        });
        let params = GlassParams {
            rect,
            radius: radius * s,
            refraction,
            dispersion,
            frost,
            specular: 1.0,
            // macOS's glass boosts colour slightly (1.05 on the player, 1.15 on buttons).
            saturation: 1.12,
            tint,
            cursor,
            // macOS's measured luminance tone keeps glyphs legible (hue kept, no veil).
            adapt: if dark {
                GlassAdapt::Dark(1.0)
            } else {
                GlassAdapt::Light(1.0)
            },
        };
        let fresh = st
            .liquid_glass_cache
            .get(i)
            .is_some_and(|c| c.params == params && c.generation == generation);
        if !fresh {
            let img = lg.render(&params)?;
            let entry = super::LiquidGlassCacheEntry {
                params,
                generation,
                image: img,
                uploaded: false,
            };
            if i < st.liquid_glass_cache.len() {
                st.liquid_glass_cache[i] = entry;
            } else {
                st.liquid_glass_cache.push(entry);
            }
        }
        let entry = &mut st.liquid_glass_cache[i];
        let target = st.target.as_mut()?;
        let key = format!("liquid-glass:{i}");
        let img = &entry.image;
        let mut bmp = target.get_cached_bitmap(&key);
        if !entry.uploaded || bmp.is_none() {
            let same_size = bmp.as_ref().is_some_and(|b| {
                let sz = b.GetPixelSize();
                sz.width == img.w && sz.height == img.h
            });
            if same_size {
                let b = bmp.as_ref()?;
                if b.CopyFromMemory(None, img.bgra.as_ptr() as *const _, img.w * 4)
                    .is_err()
                {
                    target.invalidate_bitmap(&key);
                    bmp = target.upload_bgra_bitmap(&key, img.w, img.h, &img.bgra);
                }
            } else {
                target.invalidate_bitmap(&key);
                bmp = target.upload_bgra_bitmap(&key, img.w, img.h, &img.bgra);
            }
            entry.uploaded = true;
        }
        let dest = d2d_rect(
            (img.x as f32 - origin.0) / s,
            (img.y as f32 - origin.1) / s,
            img.w as f32 / s,
            img.h as f32 / s,
        );
        out.push(bmp.map(|b| (b, dest)));
    }
    Some(out)
}
