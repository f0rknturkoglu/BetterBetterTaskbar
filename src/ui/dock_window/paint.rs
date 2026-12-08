use crate::config::{ClockStyle, DockEdge, DockLayout, DockSize, OpenIndicatorStyle};
use crate::layout::{FisheyeLayout, RectF};
use crate::render::engine::{d2d_color, d2d_rect, rgba_to_premul_bgra, TextAlign, TextWeight};
use crate::render::primitives::{
    draw_analog_clock, draw_battery_gauge, draw_button_bg, draw_fallback_plate, draw_folder_tile,
    draw_glass_surface, draw_glyph, draw_radial_spotlight, draw_ring_meter, draw_solar_arc,
    draw_visualizer_bars, lighten, GlyphKind,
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

/// Adaptive background/border alphas for the Top Status Bar: airy translucent on desktop,
/// crisp high-contrast separation when a window is maximized behind it.
pub fn adaptive_top_bar_alphas(
    base_top_a: f32,
    base_bot_a: f32,
    dyn_state: crate::config::DynamicSurfaceState,
    adaptive: bool,
) -> (f32, f32, f32) {
    if !adaptive {
        return (base_top_a, base_bot_a, 0.55);
    }
    match dyn_state {
        crate::config::DynamicSurfaceState::Desktop => (
            (base_top_a * 0.48).clamp(0.18, 0.42),
            (base_bot_a * 0.48).clamp(0.16, 0.40),
            0.25,
        ),
        crate::config::DynamicSurfaceState::MaximizedWindow => (
            base_top_a.max(0.88).min(0.96),
            base_bot_a.max(0.90).min(0.97),
            0.78,
        ),
        _ => (base_top_a, base_bot_a, 0.55),
    }
}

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
    let (mut top, mut bot, mut border, bt, vis, hint_vis, use_liquid_glass) = (
        resolved.top,
        resolved.bot,
        resolved.border,
        resolved.border_thickness,
        resolved.visible,
        resolved.hint_visible,
        resolved.use_liquid_glass,
    );
    let top_rim_alpha = if st.role == BarRole::TopStatusBar && vis {
        let (ta, ba, ra) = adaptive_top_bar_alphas(
            top.a,
            bot.a,
            st.dynamic_state,
            st.settings.top_bar.adaptive_surface,
        );
        top.a = ta;
        bot.a = ba;
        if st.settings.top_bar.adaptive_surface
            && st.dynamic_state == crate::config::DynamicSurfaceState::Desktop
        {
            border.a *= 0.45;
        }
        ra
    } else {
        0.55
    };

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
            SlotKind::AppTitle { title, exe_path } => {
                if is_hovered {
                    fill_compact_hover(&rt, st, slot.rect);
                }
                let show_icon = st.settings.top_bar.show_app_icon && !exe_path.is_empty();
                let mut text_x = slot.rect.x + 8.0;
                if show_icon {
                    let isz = 14.0;
                    let ir = RectF::new(
                        slot.rect.x + 7.0,
                        slot.rect.y + (slot.rect.height - isz) * 0.5,
                        isz,
                        isz,
                    );
                    let px_opt = st.icon_cache.get_or_load_exe_icon(exe_path, None).cloned();
                    let key = format!("topapp:{}", exe_path.to_ascii_lowercase());
                    if let (Some(ref px), Some(ref mut t)) = (px_opt, &mut st.target) {
                        if let Some(bmp) =
                            t.upload_bgra_bitmap(&key, px.width, px.height, &px.bgra_premul)
                        {
                            draw_bitmap_hq(&rt, dc.as_ref(), &bmp, ir);
                            text_x = slot.rect.x + 25.0;
                        }
                    }
                }
                draw_text(
                    &mut st.ctx,
                    &rt,
                    title,
                    RectF::new(
                        text_x,
                        slot.rect.y,
                        (slot.rect.right() - text_x - 4.0).max(16.0),
                        slot.rect.height,
                    ),
                    &font,
                    TOP_TITLE_SIZE,
                    TextWeight::Bold,
                    TextAlign::Leading,
                    st.tokens.text_primary,
                );
            }
            SlotKind::TopBarMenu { label, .. } => {
                if is_hovered {
                    fill_compact_hover(&rt, st, slot.rect);
                }
                draw_text(
                    &mut st.ctx,
                    &rt,
                    label,
                    slot.rect,
                    &font,
                    TOP_MENU_SIZE,
                    TextWeight::Normal,
                    TextAlign::Center,
                    st.tokens.text_primary.with_alpha(0.92),
                );
            }
            SlotKind::Search if top_bar => {
                if is_hovered {
                    fill_compact_hover(&rt, st, slot.rect);
                }
                let ir = RectF::new(
                    slot.rect.x + (slot.rect.width - 14.0) * 0.5,
                    slot.rect.y + (slot.rect.height - 14.0) * 0.5,
                    14.0,
                    14.0,
                );
                draw_glyph(&st.ctx.d2d_factory, &rt, ir, GlyphKind::Search, st.tokens.text_primary);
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
                visual,
            } if top_bar => {
                paint_widget_compact(
                    st,
                    &rt,
                    dc.as_ref(),
                    slot.rect,
                    is_hovered,
                    id,
                    primary,
                    secondary,
                    *progress,
                    *glyph,
                    columns,
                    *media_active,
                    *media_playing,
                    *viz_active,
                    visual,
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
            SlotKind::TopTrayToggle { expanded } => {
                let glyph = if *expanded {
                    GlyphKind::ChevronRight
                } else {
                    GlyphKind::ChevronLeft
                };
                draw_icon_slot(
                    &rt,
                    st,
                    slot.rect,
                    SYS_GLYPH * 0.85,
                    0.0,
                    glyph,
                    st.tokens.text_secondary,
                    is_hovered,
                );
            }
            SlotKind::TopBarStatus {
                dnd_on,
                night_light_on,
                mic_muted,
            } => {
                if is_hovered {
                    fill_capsule(&rt, st, slot.rect, st.tokens.widget_card_hover);
                } else if vis {
                    fill_capsule(&rt, st, slot.rect, st.tokens.widget_card.with_alpha(0.35));
                }
                let mut icons: Vec<(GlyphKind, ColorRgba)> = Vec::with_capacity(3);
                if *dnd_on {
                    icons.push((GlyphKind::Focus, st.tokens.accent));
                }
                if *night_light_on {
                    icons.push((GlyphKind::NightLight, st.tokens.warning));
                }
                if *mic_muted {
                    icons.push((GlyphKind::MicOff, st.tokens.danger));
                }
                if !icons.is_empty() {
                    let gs = 11.5;
                    let step = 16.0;
                    let total_span = step * (icons.len() as f32 - 1.0);
                    for (i, (gk, col)) in icons.iter().enumerate() {
                        let off = -total_span * 0.5 + i as f32 * step;
                        let cx = slot.rect.x + slot.rect.width * 0.5 + off;
                        let cy = slot.rect.y + slot.rect.height * 0.5;
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(cx - gs * 0.5, cy - gs * 0.5, gs, gs),
                            *gk,
                            *col,
                        );
                    }
                }
            }
            SlotKind::QuickSettingsCluster {
                wifi_on,
                master_volume,
                master_muted,
                battery_pct,
                battery_charging,
                energy_saver,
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
                let gs = SYS_GLYPH;
                if let Some(pct) = *battery_pct {
                    let bat_col = battery_color(&st.tokens, Some(pct), *battery_charging, *energy_saver);
                    let pct_text = format!("{pct}%");
                    if g.is_vertical {
                        let start_y = slot.rect.y + (slot.rect.height - 64.0) * 0.5;
                        let cx = slot.rect.x + slot.rect.width * 0.5;
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(cx - gs * 0.5, start_y, gs, gs),
                            wifi_glyph,
                            st.tokens.text_primary,
                        );
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(cx - gs * 0.5, start_y + 18.0, gs, gs),
                            vol_glyph,
                            if *master_muted {
                                st.tokens.warning
                            } else {
                                st.tokens.text_primary
                            },
                        );
                        draw_battery_gauge(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(cx - 9.0, start_y + 37.0, 18.0, 10.0),
                            Some(pct),
                            *battery_charging,
                            st.tokens.text_primary,
                            bat_col,
                        );
                        let font = st.tokens.interface_font.clone();
                        draw_text(
                            &mut st.ctx,
                            &rt,
                            &pct_text,
                            RectF::new(slot.rect.x, start_y + 49.0, slot.rect.width, 14.0),
                            &font,
                            10.0,
                            TextWeight::SemiBold,
                            TextAlign::Center,
                            if pct <= 15 && !*battery_charging {
                                bat_col
                            } else {
                                st.tokens.text_primary
                            },
                        );
                    } else {
                        let font = st.tokens.interface_font.clone();
                        let cy = slot.rect.y + slot.rect.height * 0.5;
                        let pct_w = st
                            .ctx
                            .measure_text("100%", &font, 11.0, TextWeight::SemiBold)
                            .ceil();
                        let content_w = gs + 9.0 + gs + 10.0 + 20.0 + 5.0 + pct_w;
                        let mut x = slot.rect.x + (slot.rect.width - content_w) * 0.5;
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(x, cy - gs * 0.5, gs, gs),
                            wifi_glyph,
                            st.tokens.text_primary,
                        );
                        x += gs + 9.0;
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(x, cy - gs * 0.5, gs, gs),
                            vol_glyph,
                            if *master_muted {
                                st.tokens.warning
                            } else {
                                st.tokens.text_primary
                            },
                        );
                        x += gs + 10.0;
                        draw_battery_gauge(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(x, cy - 5.5, 20.0, 11.0),
                            Some(pct),
                            *battery_charging,
                            st.tokens.text_primary,
                            bat_col,
                        );
                        x += 20.0 + 5.0;
                        draw_text(
                            &mut st.ctx,
                            &rt,
                            &pct_text,
                            RectF::new(x, slot.rect.y, pct_w + 2.0, slot.rect.height),
                            &font,
                            11.0,
                            TextWeight::SemiBold,
                            TextAlign::Leading,
                            if pct <= 15 && !*battery_charging {
                                bat_col
                            } else {
                                st.tokens.text_primary
                            },
                        );
                    }
                } else {
                    let third_glyph = if *night_light_on {
                        GlyphKind::NightLight
                    } else {
                        GlyphKind::Bluetooth
                    };
                    let glyphs = [wifi_glyph, vol_glyph, third_glyph];
                    let step = if g.is_vertical { 18.0 } else { 23.0 };
                    let total_span = step * (glyphs.len() as f32 - 1.0);
                    for (gi, gk) in glyphs.iter().enumerate() {
                        let off = -total_span * 0.5 + gi as f32 * step;
                        let cx = slot.rect.x
                            + slot.rect.width * 0.5
                            + if g.is_vertical { 0.0 } else { off };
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
                visual,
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
                    let fs = widget_font_scale(st.settings.size);
                    match visual {
                        WidgetVisual::SunriseSunset {
                            arc_progress,
                            is_daytime,
                            next_time,
                            ..
                        } => {
                            let arc_rect = RectF::new(
                                card.x + 4.0,
                                card.y + 4.0,
                                (card.width - 8.0).max(16.0),
                                (card.height * 0.54).max(14.0),
                            );
                            draw_solar_arc(
                                &st.ctx.d2d_factory,
                                &rt,
                                arc_rect,
                                *arc_progress,
                                *is_daytime,
                                st.tokens.text_secondary,
                                st.tokens.warning,
                                st.tokens.accent,
                                true,
                            );
                            let time_rect = RectF::new(
                                card.x + 2.0,
                                card.y + card.height * 0.55,
                                (card.width - 4.0).max(12.0),
                                card.height * 0.41,
                            );
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                next_time,
                                time_rect,
                                &font,
                                9.5 * fs,
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                st.tokens.text_primary,
                            );
                        }
                        WidgetVisual::DayProgress {
                            day_frac,
                            pct_label,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                *day_frac,
                                st.tokens.text_secondary.with_alpha(0.22),
                                st.tokens.accent,
                            );
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                pct_label,
                                card,
                                &font,
                                (ring_r * 0.56).clamp(9.0, 12.0),
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                st.tokens.text_primary,
                            );
                        }
                        WidgetVisual::Stopwatch {
                            running,
                            elapsed_sec,
                            sweep_frac,
                            short_time,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            let ring_col = stopwatch_ring_color(&st.tokens, *running, *elapsed_sec);
                            let frac = if *elapsed_sec > 0 {
                                (*sweep_frac).max(0.03)
                            } else {
                                0.0
                            };
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                frac,
                                st.tokens.text_secondary.with_alpha(0.22),
                                ring_col,
                            );
                            if *elapsed_sec > 0 {
                                draw_text(
                                    &mut st.ctx,
                                    &rt,
                                    short_time,
                                    card,
                                    &font,
                                    (ring_r * 0.46).clamp(8.0, 11.0),
                                    TextWeight::SemiBold,
                                    TextAlign::Center,
                                    st.tokens.text_primary,
                                );
                                draw_state_dot(&rt, card, ring_col);
                            } else {
                                let sz = (ring_r * 1.05).clamp(14.0, 20.0);
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                    GlyphKind::Timer,
                                    st.tokens.text_primary,
                                );
                            }
                        }
                        WidgetVisual::Countdown {
                            running,
                            finished,
                            remaining_sec,
                            total_sec,
                            remaining_frac,
                            short_time,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            let ring_col = countdown_ring_color(
                                &st.tokens,
                                *running,
                                *finished,
                                *remaining_sec,
                                *total_sec,
                                *remaining_frac,
                            );
                            let frac = if *finished { 1.0 } else { *remaining_frac };
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                frac,
                                st.tokens.text_secondary.with_alpha(0.22),
                                ring_col,
                            );
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                short_time,
                                card,
                                &font,
                                (ring_r * 0.46).clamp(8.0, 11.0),
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                if *finished {
                                    st.tokens.danger
                                } else {
                                    st.tokens.text_primary
                                },
                            );
                            if *running || *finished {
                                draw_state_dot(&rt, card, ring_col);
                            }
                        }
                        WidgetVisual::SystemStats {
                            cpu_pct, ram_pct, ..
                        } => {
                            let pad_x = 6.0;
                            let rw = (card.width - pad_x * 2.0).max(16.0);
                            let mid_y = card.y + card.height * 0.5;
                            for (row_idx, (lbl, pct)) in [("C", *cpu_pct), ("R", *ram_pct)].iter().enumerate() {
                                let ry = if row_idx == 0 {
                                    card.y + 5.0
                                } else {
                                    mid_y + 1.0
                                };
                                let frac = (*pct / 100.0).clamp(0.0, 1.0);
                                let col = load_color(&st.tokens, frac, "SystemStats");
                                draw_text(
                                    &mut st.ctx,
                                    &rt,
                                    &format!("{lbl}{:.0}", pct.clamp(0.0, 99.0)),
                                    RectF::new(card.x + pad_x, ry, rw, 13.0),
                                    &font,
                                    9.0 * fs,
                                    TextWeight::SemiBold,
                                    TextAlign::Center,
                                    st.tokens.text_primary,
                                );
                                let by = ry + 13.0;
                                if let Ok(br) = rt.CreateSolidColorBrush(
                                    &d2d_color(st.tokens.text_secondary.with_alpha(0.22)),
                                    None,
                                ) {
                                    let tr = D2D1_ROUNDED_RECT {
                                        rect: d2d_rect(card.x + pad_x, by, rw, 2.5),
                                        radiusX: 1.25,
                                        radiusY: 1.25,
                                    };
                                    rt.FillRoundedRectangle(&tr, &br);
                                    br.SetColor(&d2d_color(col));
                                    let fr = D2D1_ROUNDED_RECT {
                                        rect: d2d_rect(
                                            card.x + pad_x,
                                            by,
                                            (rw * frac).max(2.5),
                                            2.5,
                                        ),
                                        radiusX: 1.25,
                                        radiusY: 1.25,
                                    };
                                    rt.FillRoundedRectangle(&fr, &br);
                                }
                            }
                        }
                        WidgetVisual::TopCpu { pct, .. } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            let frac = (*pct / 100.0).clamp(0.0, 1.0);
                            let col = load_color(&st.tokens, frac, "TopCpu");
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                frac,
                                st.tokens.text_secondary.with_alpha(0.22),
                                col,
                            );
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                &format!("{:.0}%", pct.clamp(0.0, 100.0)),
                                card,
                                &font,
                                (ring_r * 0.54).clamp(8.5, 11.5),
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                st.tokens.text_primary,
                            );
                        }
                        WidgetVisual::TopRam {
                            frac, compact_val, ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            let col = load_color(&st.tokens, *frac, "TopRam");
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                *frac,
                                st.tokens.text_secondary.with_alpha(0.22),
                                col,
                            );
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                compact_val,
                                card,
                                &font,
                                (ring_r * 0.48).clamp(8.0, 11.0),
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                st.tokens.text_primary,
                            );
                        }
                        WidgetVisual::Brightness { pct, .. } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                *pct as f32 / 100.0,
                                st.tokens.text_secondary.with_alpha(0.22),
                                st.tokens.warning,
                            );
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                &format!("{pct}%"),
                                card,
                                &font,
                                (ring_r * 0.52).clamp(8.5, 11.5),
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                st.tokens.text_primary,
                            );
                        }
                        WidgetVisual::NetSpeed {
                            down_compact,
                            up_compact,
                            down_active,
                            up_active,
                            ..
                        } => {
                            let mid = card.y + card.height * 0.5;
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                &format!("↓{down_compact}"),
                                RectF::new(card.x + 2.0, card.y + 4.0, card.width - 4.0, (mid - card.y - 3.0).max(12.0)),
                                &font,
                                9.5 * fs,
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                if *down_active {
                                    st.tokens.accent
                                } else {
                                    st.tokens.text_primary
                                },
                            );
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                &format!("↑{up_compact}"),
                                RectF::new(card.x + 2.0, mid - 1.0, card.width - 4.0, (card.bottom() - mid - 3.0).max(12.0)),
                                &font,
                                9.0 * fs,
                                TextWeight::Normal,
                                TextAlign::Center,
                                if *up_active {
                                    st.tokens.success
                                } else {
                                    st.tokens.text_secondary
                                },
                            );
                        }
                        WidgetVisual::Battery {
                            pct,
                            charging,
                            energy_saver,
                            ..
                        } => {
                            let col = battery_color(&st.tokens, *pct, *charging, *energy_saver);
                            if let Some(p) = pct {
                                let cx = card.x + card.width * 0.5;
                                let cy = card.y + card.height * 0.5;
                                let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                                draw_ring_meter(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    cx,
                                    cy,
                                    ring_r,
                                    2.8,
                                    *p as f32 / 100.0,
                                    st.tokens.text_secondary.with_alpha(0.22),
                                    col,
                                );
                                draw_text(
                                    &mut st.ctx,
                                    &rt,
                                    &format!("{p}%"),
                                    card,
                                    &font,
                                    (ring_r * 0.52).clamp(8.5, 11.5),
                                    TextWeight::SemiBold,
                                    TextAlign::Center,
                                    st.tokens.text_primary,
                                );
                                if *charging || *energy_saver || *p <= 20 {
                                    draw_state_dot(&rt, card, col);
                                }
                            } else {
                                let gw = (card.width * 0.58).clamp(22.0, 28.0);
                                let gh = 13.0;
                                draw_battery_gauge(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(
                                        card.x + (card.width - gw) * 0.5,
                                        card.y + card.height * 0.24,
                                        gw,
                                        gh,
                                    ),
                                    None,
                                    false,
                                    st.tokens.text_primary,
                                    st.tokens.accent,
                                );
                                draw_text(
                                    &mut st.ctx,
                                    &rt,
                                    "AC",
                                    RectF::new(card.x + 2.0, card.y + card.height * 0.56, card.width - 4.0, card.height * 0.36),
                                    &font,
                                    9.5 * fs,
                                    TextWeight::SemiBold,
                                    TextAlign::Center,
                                    st.tokens.text_secondary,
                                );
                            }
                        }
                        WidgetVisual::BluetoothBattery {
                            pct,
                            is_low,
                            kind_glyph,
                            count,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            if let Some(p) = pct {
                                let cy = card.y + card.height * 0.5;
                                let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                                let col = crate::widgets::wireless_ring_color(&st.tokens, *p, *is_low);
                                draw_ring_meter(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    cx,
                                    cy,
                                    ring_r,
                                    2.8,
                                    *p as f32 / 100.0,
                                    st.tokens.text_secondary.with_alpha(0.22),
                                    col,
                                );
                                let gs = (ring_r * 0.62).clamp(9.0, 12.0);
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(cx - gs * 0.5, cy - ring_r * 0.56, gs, gs),
                                    *kind_glyph,
                                    st.tokens.text_primary,
                                );
                                draw_text(
                                    &mut st.ctx,
                                    &rt,
                                    &format!("{p}%"),
                                    RectF::new(cx - ring_r, cy + 1.0, ring_r * 2.0, ring_r * 0.72),
                                    &font,
                                    (ring_r * 0.44).clamp(7.5, 10.0),
                                    TextWeight::SemiBold,
                                    TextAlign::Center,
                                    if *is_low {
                                        st.tokens.danger
                                    } else {
                                        st.tokens.text_primary
                                    },
                                );
                                if *count > 1 {
                                    draw_state_dot(&rt, card, st.tokens.accent);
                                }
                            } else {
                                let sz = (card.height * 0.48).clamp(16.0, 22.0);
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(cx - sz * 0.5, card.y + (card.height - sz) * 0.5, sz, sz),
                                    GlyphKind::Bluetooth,
                                    st.tokens.text_secondary,
                                );
                            }
                        }
                        WidgetVisual::Storage {
                            used_frac,
                            free_compact,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            let col = load_color(&st.tokens, *used_frac, "Storage");
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                *used_frac,
                                st.tokens.text_secondary.with_alpha(0.22),
                                col,
                            );
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                free_compact,
                                card,
                                &font,
                                (ring_r * 0.46).clamp(8.0, 11.0),
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                st.tokens.text_primary,
                            );
                        }
                        WidgetVisual::UsbEject {
                            count,
                            first_letter,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let active = *count > 0;
                            let col = if active {
                                st.tokens.accent
                            } else {
                                st.tokens.text_secondary
                            };
                            if active {
                                let sz = (card.height * 0.36).clamp(13.0, 18.0);
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(cx - sz * 0.5, card.y + 6.0, sz, sz),
                                    GlyphKind::Eject,
                                    col,
                                );
                                let tag = if *count > 1 {
                                    format!("{count} USB")
                                } else {
                                    first_letter.clone()
                                };
                                draw_text(
                                    &mut st.ctx,
                                    &rt,
                                    &tag,
                                    RectF::new(card.x + 2.0, card.y + card.height * 0.55, card.width - 4.0, card.height * 0.38),
                                    &font,
                                    9.5 * fs,
                                    TextWeight::SemiBold,
                                    TextAlign::Center,
                                    st.tokens.text_primary,
                                );
                                draw_state_dot(&rt, card, st.tokens.accent);
                            } else {
                                let sz = (card.height * 0.46).clamp(16.0, 22.0);
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(cx - sz * 0.5, card.y + (card.height - sz) * 0.5, sz, sz),
                                    GlyphKind::Eject,
                                    col,
                                );
                            }
                        }
                        WidgetVisual::OnScreenKeyboard { open, .. } => {
                            let sz = (card.height * 0.52).clamp(18.0, 24.0);
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(
                                    card.x + (card.width - sz) * 0.5,
                                    card.y + (card.height - sz) * 0.5,
                                    sz,
                                    sz,
                                ),
                                GlyphKind::Keyboard,
                                if *open {
                                    st.tokens.accent
                                } else {
                                    st.tokens.text_primary
                                },
                            );
                            if *open {
                                draw_state_dot(&rt, card, st.tokens.accent);
                            }
                        }
                        WidgetVisual::Notifications { dnd_on, .. } => {
                            let sz = (card.height * 0.50).clamp(18.0, 24.0);
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(
                                    card.x + (card.width - sz) * 0.5,
                                    card.y + (card.height - sz) * 0.5,
                                    sz,
                                    sz,
                                ),
                                GlyphKind::Bell,
                                if *dnd_on {
                                    st.tokens.warning
                                } else {
                                    st.tokens.text_primary
                                },
                            );
                            if *dnd_on {
                                draw_state_dot(&rt, card, st.tokens.warning);
                            }
                        }
                        WidgetVisual::VirtualDesktops { index, count, .. } => {
                            let fw = (card.width - 14.0).clamp(22.0, 32.0);
                            let fh = (card.height * 0.46).clamp(16.0, 24.0);
                            let fx = card.x + (card.width - fw) * 0.5;
                            let fy = card.y + 7.0;
                            if let Ok(br) = rt.CreateSolidColorBrush(
                                &d2d_color(st.tokens.accent.with_alpha(0.22)),
                                None,
                            ) {
                                let rr = D2D1_ROUNDED_RECT {
                                    rect: d2d_rect(fx, fy, fw, fh),
                                    radiusX: 4.5,
                                    radiusY: 4.5,
                                };
                                rt.FillRoundedRectangle(&rr, &br);
                                br.SetColor(&d2d_color(st.tokens.accent));
                                rt.DrawRoundedRectangle(&rr, &br, 1.3, None);
                            }
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                &index.to_string(),
                                RectF::new(fx, fy, fw, fh),
                                &font,
                                11.5 * fs,
                                TextWeight::Bold,
                                TextAlign::Center,
                                st.tokens.text_primary,
                            );
                            draw_desktop_dots(
                                &rt,
                                card.x + card.width * 0.5,
                                fy + fh + 6.0,
                                *index,
                                *count,
                                st.tokens.accent,
                                st.tokens.text_secondary,
                            );
                        }
                        WidgetVisual::PowerMenu { .. } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let plate_r = (card.width.min(card.height) * 0.34).clamp(13.0, 18.0);
                            if let Ok(br) = rt.CreateSolidColorBrush(
                                &d2d_color(if is_hovered {
                                    st.tokens.danger.with_alpha(0.24)
                                } else {
                                    st.tokens.text_secondary.with_alpha(0.14)
                                }),
                                None,
                            ) {
                                rt.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: plate_r,
                                        radiusY: plate_r,
                                    },
                                    &br,
                                );
                            }
                            let sz = (plate_r * 1.15).clamp(15.0, 20.0);
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                GlyphKind::Power,
                                if is_hovered {
                                    st.tokens.danger
                                } else {
                                    st.tokens.text_primary
                                },
                            );
                        }
                        WidgetVisual::AiLimits {
                            peak_pct,
                            active_count,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            let col = ai_ring_color(
                                &st.tokens,
                                st.tokens.accent,
                                *active_count > 0,
                                *peak_pct,
                            );
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                if *active_count > 0 {
                                    (*peak_pct / 100.0).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                },
                                st.tokens.text_secondary.with_alpha(0.22),
                                col,
                            );
                            let lbl = if *active_count > 0 {
                                format!("{peak_pct:.0}%")
                            } else {
                                "AI".into()
                            };
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                &lbl,
                                card,
                                &font,
                                (ring_r * 0.52).clamp(8.5, 11.0),
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                if *active_count > 0 {
                                    st.tokens.text_primary
                                } else {
                                    st.tokens.text_secondary
                                },
                            );
                            if *active_count > 0 {
                                draw_state_dot(&rt, card, col);
                            }
                        }
                        WidgetVisual::AiQuota {
                            code,
                            brand,
                            configured,
                            pct,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            let col = ai_ring_color(&st.tokens, *brand, *configured, *pct);
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                if *configured {
                                    (*pct / 100.0).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                },
                                st.tokens.text_secondary.with_alpha(0.22),
                                col,
                            );
                            let badge_col = if *configured {
                                *brand
                            } else {
                                st.tokens.text_secondary
                            };
                            draw_ai_badge(
                                st,
                                &rt,
                                &font,
                                code,
                                cx,
                                cy - 4.5,
                                9.0 * fs,
                                7.5 * fs,
                                badge_col,
                            );
                            let val = if *configured {
                                format!("{pct:.0}%")
                            } else {
                                "—".into()
                            };
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                &val,
                                RectF::new(card.x + 2.0, cy + 0.5, card.width - 4.0, 10.0),
                                &font,
                                7.5 * fs,
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                if *configured {
                                    st.tokens.text_primary
                                } else {
                                    st.tokens.text_secondary
                                },
                            );
                            if *configured {
                                draw_state_dot(&rt, card, col);
                            }
                        }
                        WidgetVisual::Media {
                            active,
                            playing,
                            progress,
                            ..
                        } => {
                            let inset = 4.0;
                            let art = RectF::new(
                                card.x + inset,
                                card.y + inset,
                                card.width - inset * 2.0,
                                card.height - inset * 2.0,
                            );
                            let art_r = (st.tokens.widget_radius - 3.0).clamp(4.0, 8.0);
                            let rr = D2D1_ROUNDED_RECT {
                                rect: d2d_rect(art.x, art.y, art.width, art.height),
                                radiusX: art_r,
                                radiusY: art_r,
                            };
                            let mut art_drawn = false;
                            if *active {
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
                                                let sc = (art.width / tw.max(1) as f32)
                                                    .max(art.height / th.max(1) as f32);
                                                bb.SetTransform(&Matrix3x2 {
                                                    M11: sc,
                                                    M12: 0.0,
                                                    M21: 0.0,
                                                    M22: sc,
                                                    M31: art.x + (art.width - tw as f32 * sc) * 0.5,
                                                    M32: art.y + (art.height - th as f32 * sc) * 0.5,
                                                });
                                                rt.FillRoundedRectangle(&rr, &bb);
                                                art_drawn = true;
                                            }
                                        }
                                    }
                                }
                            }
                            if !art_drawn {
                                if let Ok(br) = rt.CreateSolidColorBrush(
                                    &d2d_color(st.tokens.accent.with_alpha(if *active {
                                        0.24
                                    } else {
                                        0.12
                                    })),
                                    None,
                                ) {
                                    rt.FillRoundedRectangle(&rr, &br);
                                }
                                let gs = (art.width * 0.52).clamp(14.0, 20.0);
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(
                                        art.x + (art.width - gs) * 0.5,
                                        art.y + (art.height - gs) * 0.5,
                                        gs,
                                        gs,
                                    ),
                                    GlyphKind::Music,
                                    if *active {
                                        st.tokens.accent
                                    } else {
                                        st.tokens.text_secondary
                                    },
                                );
                            }
                            if let Some(f) = progress {
                                let bw = (art.width - 6.0).max(8.0);
                                let bx = art.x + 3.0;
                                let by = art.bottom() - 3.5;
                                if let Ok(br) = rt.CreateSolidColorBrush(
                                    &d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.35)),
                                    None,
                                ) {
                                    let tr = D2D1_ROUNDED_RECT {
                                        rect: d2d_rect(bx, by, bw, 2.4),
                                        radiusX: 1.2,
                                        radiusY: 1.2,
                                    };
                                    rt.FillRoundedRectangle(&tr, &br);
                                    let fv = f.clamp(0.0, 1.0);
                                    if fv > 0.01 {
                                        br.SetColor(&d2d_color(st.tokens.accent));
                                        let fr = D2D1_ROUNDED_RECT {
                                            rect: d2d_rect(bx, by, (bw * fv).max(2.4), 2.4),
                                            radiusX: 1.2,
                                            radiusY: 1.2,
                                        };
                                        rt.FillRoundedRectangle(&fr, &br);
                                    }
                                }
                            }
                            if *active {
                                draw_state_dot(
                                    &rt,
                                    card,
                                    if *playing {
                                        st.tokens.success
                                    } else {
                                        st.tokens.warning
                                    },
                                );
                            }
                        }
                        WidgetVisual::Audio {
                            volume,
                            muted,
                            mic_muted,
                            bt_is_low,
                            device_glyph,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            let col = if *muted {
                                st.tokens.danger
                            } else {
                                st.tokens.accent
                            };
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                if *muted { 0.0 } else { *volume },
                                st.tokens.text_secondary.with_alpha(0.22),
                                col,
                            );
                            if *muted {
                                let sz = (ring_r * 0.95).clamp(12.0, 17.0);
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                    GlyphKind::Muted,
                                    st.tokens.danger,
                                );
                                draw_state_dot(&rt, card, st.tokens.danger);
                            } else if let (true, Some(dg)) = (*bt_is_low, device_glyph) {
                                // Headset about to die: the ring keeps the volume, the
                                // centre swaps to the headset in red plus a red dot.
                                let sz = (ring_r * 0.95).clamp(12.0, 17.0);
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                    *dg,
                                    st.tokens.danger,
                                );
                                draw_state_dot(&rt, card, st.tokens.danger);
                            } else {
                                let pct = (volume * 100.0).round() as i32;
                                draw_text(
                                    &mut st.ctx,
                                    &rt,
                                    &format!("{pct}%"),
                                    card,
                                    &font,
                                    (ring_r * 0.50).clamp(8.5, 11.0),
                                    TextWeight::SemiBold,
                                    TextAlign::Center,
                                    st.tokens.text_primary,
                                );
                                if *mic_muted {
                                    draw_state_dot(&rt, card, st.tokens.warning);
                                }
                            }
                        }
                        WidgetVisual::Microphone { muted, .. } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let plate_r = (card.width.min(card.height) * 0.35).clamp(13.0, 18.0);
                            let col = if *muted {
                                st.tokens.danger
                            } else {
                                st.tokens.success
                            };
                            if let Ok(br) =
                                rt.CreateSolidColorBrush(&d2d_color(col.with_alpha(0.18)), None)
                            {
                                rt.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: plate_r,
                                        radiusY: plate_r,
                                    },
                                    &br,
                                );
                            }
                            let sz = (plate_r * 1.1).clamp(14.0, 19.0);
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                if *muted {
                                    GlyphKind::MicOff
                                } else {
                                    GlyphKind::Mic
                                },
                                col,
                            );
                            draw_state_dot(&rt, card, col);
                        }
                        WidgetVisual::QuickSettings {
                            night_light_on,
                            dnd_on,
                            master_muted,
                            ..
                        } => {
                            let cy = card.y + card.height * 0.5;
                            let cx = card.x + card.width * 0.5;
                            let gs = 13.0;
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(cx - gs - 1.5, cy - gs * 0.5, gs, gs),
                                GlyphKind::Wifi,
                                st.tokens.text_primary,
                            );
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(cx + 1.5, cy - gs * 0.5, gs, gs),
                                if *master_muted {
                                    GlyphKind::Muted
                                } else {
                                    GlyphKind::Speaker
                                },
                                if *master_muted {
                                    st.tokens.danger
                                } else {
                                    st.tokens.text_primary
                                },
                            );
                            if *night_light_on || *dnd_on || *master_muted {
                                let col = if *night_light_on {
                                    st.tokens.warning
                                } else if *dnd_on {
                                    st.tokens.accent
                                } else {
                                    st.tokens.danger
                                };
                                draw_state_dot(&rt, card, col);
                            }
                        }
                        WidgetVisual::NightLight { enabled, .. } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let plate_r = (card.width.min(card.height) * 0.35).clamp(13.0, 18.0);
                            let bg = if *enabled {
                                st.tokens.warning.with_alpha(0.22)
                            } else {
                                st.tokens.text_secondary.with_alpha(0.12)
                            };
                            if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bg), None) {
                                rt.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: plate_r,
                                        radiusY: plate_r,
                                    },
                                    &br,
                                );
                            }
                            let sz = (plate_r * 1.1).clamp(14.0, 19.0);
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                if *enabled {
                                    GlyphKind::NightLight
                                } else {
                                    GlyphKind::Weather
                                },
                                if *enabled {
                                    st.tokens.warning
                                } else {
                                    st.tokens.text_secondary
                                },
                            );
                            if *enabled {
                                draw_state_dot(&rt, card, st.tokens.warning);
                            }
                        }
                        WidgetVisual::DoNotDisturb { enabled, .. } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let plate_r = (card.width.min(card.height) * 0.35).clamp(13.0, 18.0);
                            let bg = if *enabled {
                                st.tokens.accent.with_alpha(0.22)
                            } else {
                                st.tokens.text_secondary.with_alpha(0.12)
                            };
                            if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bg), None) {
                                rt.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: plate_r,
                                        radiusY: plate_r,
                                    },
                                    &br,
                                );
                            }
                            let sz = (plate_r * 1.1).clamp(14.0, 19.0);
                            draw_dnd_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                *enabled,
                                if *enabled {
                                    st.tokens.accent
                                } else {
                                    st.tokens.text_secondary
                                },
                            );
                            if *enabled {
                                draw_state_dot(&rt, card, st.tokens.accent);
                            }
                        }
                        WidgetVisual::KeyboardLayout { code, .. } => {
                            let kw = (card.width - 10.0).clamp(24.0, 36.0);
                            let kh = (card.height * 0.56).clamp(18.0, 24.0);
                            let kx = card.x + (card.width - kw) * 0.5;
                            let ky = card.y + (card.height - kh) * 0.5;
                            if let Ok(br) = rt.CreateSolidColorBrush(
                                &d2d_color(st.tokens.accent.with_alpha(0.18)),
                                None,
                            ) {
                                let rr = D2D1_ROUNDED_RECT {
                                    rect: d2d_rect(kx, ky, kw, kh),
                                    radiusX: 5.0,
                                    radiusY: 5.0,
                                };
                                rt.FillRoundedRectangle(&rr, &br);
                                br.SetColor(&d2d_color(st.tokens.accent.with_alpha(0.75)));
                                rt.DrawRoundedRectangle(&rr, &br, 1.2, None);
                            }
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                code,
                                RectF::new(kx, ky, kw, kh),
                                &font,
                                9.5 * fs,
                                TextWeight::Bold,
                                TextAlign::Center,
                                st.tokens.text_primary,
                            );
                        }
                        WidgetVisual::Focus {
                            running,
                            is_break,
                            progress,
                            short_time,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            let col = if *is_break {
                                st.tokens.success
                            } else if *running {
                                st.tokens.accent
                            } else if *progress > 0.01 {
                                st.tokens.warning
                            } else {
                                st.tokens.text_secondary.with_alpha(0.65)
                            };
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                *progress,
                                st.tokens.text_secondary.with_alpha(0.22),
                                col,
                            );
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                short_time,
                                card,
                                &font,
                                (ring_r * 0.46).clamp(8.0, 11.0),
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                st.tokens.text_primary,
                            );
                            if *running || *is_break {
                                draw_state_dot(&rt, card, col);
                            }
                        }
                        WidgetVisual::ScreenTime {
                            daily_frac,
                            compact_total,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                *daily_frac,
                                st.tokens.text_secondary.with_alpha(0.22),
                                st.tokens.accent,
                            );
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                compact_total,
                                card,
                                &font,
                                (ring_r * 0.46).clamp(8.0, 10.5),
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                st.tokens.text_primary,
                            );
                        }
                        WidgetVisual::Todos {
                            open, total, frac, ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let ring_r = (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                            let all_done = *total > 0 && *open == 0;
                            let col = if all_done {
                                st.tokens.success
                            } else {
                                st.tokens.accent
                            };
                            draw_ring_meter(
                                &st.ctx.d2d_factory,
                                &rt,
                                cx,
                                cy,
                                ring_r,
                                2.8,
                                *frac,
                                st.tokens.text_secondary.with_alpha(0.22),
                                col,
                            );
                            let lbl = if all_done {
                                "✓".into()
                            } else if *total == 0 {
                                "+".into()
                            } else {
                                open.to_string()
                            };
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                &lbl,
                                card,
                                &font,
                                (ring_r * 0.56).clamp(9.0, 12.0),
                                TextWeight::Bold,
                                TextAlign::Center,
                                if all_done {
                                    st.tokens.success
                                } else {
                                    st.tokens.text_primary
                                },
                            );
                            if *open > 0 {
                                draw_state_dot(&rt, card, st.tokens.accent);
                            }
                        }
                        WidgetVisual::Notes { count, .. } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let plate_r = (card.width.min(card.height) * 0.35).clamp(13.0, 18.0);
                            if let Ok(br) = rt.CreateSolidColorBrush(
                                &d2d_color(st.tokens.warning.with_alpha(0.18)),
                                None,
                            ) {
                                rt.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: plate_r,
                                        radiusY: plate_r,
                                    },
                                    &br,
                                );
                            }
                            let sz = (plate_r * 1.1).clamp(14.0, 19.0);
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                GlyphKind::Note,
                                st.tokens.warning,
                            );
                            if *count > 0 {
                                draw_state_dot(&rt, card, st.tokens.warning);
                            }
                        }
                        WidgetVisual::Calendar {
                            has_event,
                            happening_now,
                            soon,
                            day_num,
                            ..
                        } => {
                            let bw = (card.width - 10.0).clamp(22.0, 30.0);
                            let bh = (card.height - 10.0).clamp(22.0, 30.0);
                            let hcol = if *happening_now {
                                st.tokens.success
                            } else if *soon {
                                st.tokens.warning
                            } else {
                                st.tokens.danger
                            };
                            draw_calendar_badge(
                                st,
                                &rt,
                                &font,
                                RectF::new(
                                    card.x + (card.width - bw) * 0.5,
                                    card.y + (card.height - bh) * 0.5,
                                    bw,
                                    bh,
                                ),
                                *day_num,
                                hcol,
                            );
                            if *has_event {
                                draw_state_dot(
                                    &rt,
                                    card,
                                    if *happening_now {
                                        st.tokens.success
                                    } else if *soon {
                                        st.tokens.warning
                                    } else {
                                        st.tokens.accent
                                    },
                                );
                            }
                        }
                        WidgetVisual::RecentFiles { .. } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let plate_r = (card.width.min(card.height) * 0.35).clamp(13.0, 18.0);
                            if let Ok(br) = rt.CreateSolidColorBrush(
                                &d2d_color(st.tokens.accent.with_alpha(0.16)),
                                None,
                            ) {
                                rt.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: plate_r,
                                        radiusY: plate_r,
                                    },
                                    &br,
                                );
                            }
                            let sz = (plate_r * 1.1).clamp(14.0, 19.0);
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                GlyphKind::Folder,
                                st.tokens.accent,
                            );
                        }
                        WidgetVisual::ActiveWindow {
                            monogram,
                            is_desktop,
                            ..
                        } => {
                            let kw = (card.width - 10.0).clamp(24.0, 34.0);
                            let kh = (card.height * 0.58).clamp(18.0, 26.0);
                            let kx = card.x + (card.width - kw) * 0.5;
                            let ky = card.y + (card.height - kh) * 0.5;
                            if let Ok(br) = rt.CreateSolidColorBrush(
                                &d2d_color(if *is_desktop {
                                    st.tokens.text_secondary.with_alpha(0.14)
                                } else {
                                    st.tokens.accent.with_alpha(0.18)
                                }),
                                None,
                            ) {
                                let rr = D2D1_ROUNDED_RECT {
                                    rect: d2d_rect(kx, ky, kw, kh),
                                    radiusX: 5.0,
                                    radiusY: 5.0,
                                };
                                rt.FillRoundedRectangle(&rr, &br);
                                br.SetColor(&d2d_color(if *is_desktop {
                                    st.tokens.border_rim
                                } else {
                                    st.tokens.accent.with_alpha(0.75)
                                }));
                                rt.DrawRoundedRectangle(&rr, &br, 1.1, None);
                            }
                            if *is_desktop {
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(kx + (kw - 13.0) * 0.5, ky + (kh - 13.0) * 0.5, 13.0, 13.0),
                                    GlyphKind::ShowDesktop,
                                    st.tokens.text_secondary,
                                );
                            } else {
                                draw_text(
                                    &mut st.ctx,
                                    &rt,
                                    monogram,
                                    RectF::new(kx, ky, kw, kh),
                                    &font,
                                    9.5 * fs,
                                    TextWeight::Bold,
                                    TextAlign::Center,
                                    st.tokens.text_primary,
                                );
                            }
                        }
                        WidgetVisual::ClipboardQuick { has_text, .. } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let plate_r = (card.width.min(card.height) * 0.35).clamp(13.0, 18.0);
                            if let Ok(br) = rt.CreateSolidColorBrush(
                                &d2d_color(if *has_text {
                                    st.tokens.accent.with_alpha(0.20)
                                } else {
                                    st.tokens.text_secondary.with_alpha(0.12)
                                }),
                                None,
                            ) {
                                rt.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: plate_r,
                                        radiusY: plate_r,
                                    },
                                    &br,
                                );
                            }
                            let sz = (plate_r * 1.1).clamp(14.0, 19.0);
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                GlyphKind::Clipboard,
                                if *has_text {
                                    st.tokens.accent
                                } else {
                                    st.tokens.text_secondary
                                },
                            );
                            if *has_text {
                                draw_state_dot(&rt, card, st.tokens.accent);
                            }
                        }
                        WidgetVisual::Screenshot { .. } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let plate_r = (card.width.min(card.height) * 0.35).clamp(13.0, 18.0);
                            if let Ok(br) = rt.CreateSolidColorBrush(
                                &d2d_color(if is_hovered {
                                    st.tokens.accent.with_alpha(0.24)
                                } else {
                                    st.tokens.text_secondary.with_alpha(0.14)
                                }),
                                None,
                            ) {
                                rt.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: plate_r,
                                        radiusY: plate_r,
                                    },
                                    &br,
                                );
                            }
                            let sz = (plate_r * 1.1).clamp(14.0, 19.0);
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                GlyphKind::Camera,
                                if is_hovered {
                                    st.tokens.accent
                                } else {
                                    st.tokens.text_primary
                                },
                            );
                        }
                        WidgetVisual::PowerToys {
                            installed,
                            awake_on,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let sz = (card.height * 0.56).clamp(16.0, 22.0);
                            let exe = st
                                .powertoys_exe
                                .get_or_insert_with(|| {
                                    crate::platform::powertoys::detect_powertoys_exe()
                                        .map(|p| p.to_string_lossy().into_owned())
                                })
                                .clone();
                            let r = RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz);
                            if !exe.is_some_and(|e| draw_exe_icon(st, &rt, dc.as_ref(), &e, r)) {
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    r,
                                    GlyphKind::Focus,
                                    st.tokens.accent,
                                );
                            }
                            draw_state_dot(
                                &rt,
                                card,
                                if *awake_on || *installed {
                                    st.tokens.success
                                } else {
                                    st.tokens.warning
                                },
                            );
                        }
                        WidgetVisual::Crypto {
                            sym,
                            price_short,
                            change_pct,
                            has_data,
                            ..
                        } => {
                            let col = if !has_data {
                                st.tokens.warning
                            } else if *change_pct >= 0.0 {
                                st.tokens.success
                            } else {
                                st.tokens.danger
                            };
                            let mid = card.y + card.height * 0.5;
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                sym,
                                RectF::new(card.x + 2.0, card.y + 4.0, card.width - 4.0, (mid - card.y - 3.0).max(12.0)),
                                &font,
                                9.0 * fs,
                                TextWeight::Bold,
                                TextAlign::Center,
                                st.tokens.text_primary,
                            );
                            let sub = if *has_data && change_pct.abs() > 0.001 {
                                format!("{:+.1}%", change_pct)
                            } else {
                                price_short.clone()
                            };
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                &sub,
                                RectF::new(card.x + 2.0, mid - 1.0, card.width - 4.0, (card.bottom() - mid - 3.0).max(12.0)),
                                &font,
                                8.5 * fs,
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                col,
                            );
                            if *has_data {
                                draw_state_dot(&rt, card, col);
                            }
                        }
                        WidgetVisual::Currency {
                            from,
                            converted_short,
                            has_rate,
                            ..
                        } => {
                            let mid = card.y + card.height * 0.5;
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                from,
                                RectF::new(card.x + 2.0, card.y + 4.0, card.width - 4.0, (mid - card.y - 3.0).max(12.0)),
                                &font,
                                9.0 * fs,
                                TextWeight::Bold,
                                TextAlign::Center,
                                st.tokens.accent,
                            );
                            draw_text(
                                &mut st.ctx,
                                &rt,
                                converted_short,
                                RectF::new(card.x + 2.0, mid - 1.0, card.width - 4.0, (card.bottom() - mid - 3.0).max(12.0)),
                                &font,
                                9.0 * fs,
                                TextWeight::SemiBold,
                                TextAlign::Center,
                                if *has_rate {
                                    st.tokens.text_primary
                                } else {
                                    st.tokens.text_secondary
                                },
                            );
                        }
                        WidgetVisual::GitHubActivity {
                            connected,
                            push_count,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let col = if *push_count > 0 {
                                st.tokens.success
                            } else if *connected {
                                st.tokens.accent
                            } else {
                                st.tokens.text_secondary
                            };
                            let plate_r = (card.width.min(card.height) * 0.35).clamp(13.0, 18.0);
                            if let Ok(br) =
                                rt.CreateSolidColorBrush(&d2d_color(col.with_alpha(0.18)), None)
                            {
                                rt.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: plate_r,
                                        radiusY: plate_r,
                                    },
                                    &br,
                                );
                            }
                            let sz = (plate_r * 1.1).clamp(14.0, 19.0);
                            draw_glyph_or_brand(
                                st,
                                &rt,
                                RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                GlyphKind::Chart,
                                Some(crate::render::svg_icon::BrandIcon::GitHub),
                                col,
                            );
                            if *connected {
                                draw_state_dot(&rt, card, col);
                            }
                        }
                        WidgetVisual::ColorPicker { swatch, .. } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let plate_r = (card.width.min(card.height) * 0.35).clamp(13.0, 18.0);
                            let fill = swatch.unwrap_or(st.tokens.accent.with_alpha(0.18));
                            if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(fill), None) {
                                rt.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: plate_r,
                                        radiusY: plate_r,
                                    },
                                    &br,
                                );
                                if swatch.is_some() {
                                    br.SetColor(&d2d_color(st.tokens.border_rim));
                                    rt.DrawEllipse(
                                        &D2D1_ELLIPSE {
                                            point: D2D_POINT_2F { x: cx, y: cy },
                                            radiusX: plate_r,
                                            radiusY: plate_r,
                                        },
                                        &br,
                                        1.2,
                                        None,
                                    );
                                }
                            }
                            let sz = (plate_r * 1.05).clamp(13.0, 18.0);
                            let icon_col = if let Some(s) = swatch {
                                let lum = 0.299 * s.r + 0.587 * s.g + 0.114 * s.b;
                                if lum > 0.6 {
                                    ColorRgba::new(0.08, 0.08, 0.10, 1.0)
                                } else {
                                    ColorRgba::new(0.98, 0.98, 0.99, 1.0)
                                }
                            } else {
                                st.tokens.accent
                            };
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                GlyphKind::Eyedropper,
                                icon_col,
                            );
                        }
                        WidgetVisual::CustomScript {
                            accent,
                            has_error,
                            progress: cprog,
                            ..
                        } => {
                            let cx = card.x + card.width * 0.5;
                            let cy = card.y + card.height * 0.5;
                            let col = if *has_error {
                                st.tokens.danger
                            } else {
                                accent.unwrap_or(st.tokens.accent)
                            };
                            if let Some(f) = cprog {
                                let ring_r =
                                    (card.width.min(card.height) * 0.37).clamp(13.0, 22.0);
                                draw_ring_meter(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    cx,
                                    cy,
                                    ring_r,
                                    2.8,
                                    f.clamp(0.0, 1.0),
                                    st.tokens.text_secondary.with_alpha(0.22),
                                    col,
                                );
                            }
                            let sz = (card.height * 0.48).clamp(14.0, 18.0);
                            draw_glyph(
                                &st.ctx.d2d_factory,
                                &rt,
                                RectF::new(cx - sz * 0.5, cy - sz * 0.5, sz, sz),
                                GlyphKind::Terminal,
                                col,
                            );
                            if *has_error || accent.is_some() {
                                draw_state_dot(&rt, card, col);
                            }
                        }
                        WidgetVisual::None => {
                            // Icon-only tile (e.g. a moon / sun for Night light).
                            if let (true, Some(gk)) =
                                (id == "Weather" && !primary.starts_with('—'), glyph)
                            {
                                // Weather is useless as a bare sun: sky icon + temperature.
                                let gs = (card.height * 0.40).clamp(13.0, 17.0);
                                let ts = (card.height * 0.27).clamp(9.5, 11.5);
                                let block = gs + 2.0 + ts + 2.0;
                                let top = card.y + (card.height - block) * 0.5;
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(card.x + (card.width - gs) * 0.5, top, gs, gs),
                                    *gk,
                                    weather_tint(&st.tokens, *gk),
                                );
                                draw_text(
                                    &mut st.ctx,
                                    &rt,
                                    primary,
                                    RectF::new(card.x, top + gs + 1.0, card.width, ts + 4.0),
                                    &font,
                                    ts,
                                    TextWeight::SemiBold,
                                    TextAlign::Center,
                                    st.tokens.text_primary,
                                );
                            } else if let Some(gk) = glyph {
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
                            } else if let (true, Some((tag, time))) =
                                (id == "WorldClocks", primary.rsplit_once(' '))
                            {
                                // "LON 10:41" overflowed the small card: city tag
                                // above, time below.
                                let cy = card.y + card.height * 0.5;
                                draw_text(
                                    &mut st.ctx,
                                    &rt,
                                    tag,
                                    RectF::new(card.x, cy - 14.0, card.width, 12.0),
                                    &font,
                                    9.0,
                                    TextWeight::SemiBold,
                                    TextAlign::Center,
                                    st.tokens.text_secondary,
                                );
                                draw_text(
                                    &mut st.ctx,
                                    &rt,
                                    time,
                                    RectF::new(card.x, cy - 1.0, card.width, 15.0),
                                    &font,
                                    11.5,
                                    TextWeight::SemiBold,
                                    TextAlign::Center,
                                    st.tokens.text_primary,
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
                        }
                    }
                } else if g.is_vertical {
                    paint_widget_vertical(
                        st, &rt, &font, card, id, primary, secondary, *progress, *glyph, columns,
                        visual,
                    );
                } else if id == "Media" {
                    let media_prog = match visual {
                        WidgetVisual::Media { progress, .. } => *progress,
                        _ => *progress,
                    };
                    paint_media_tile(
                        st,
                        &rt,
                        card,
                        primary,
                        secondary,
                        *media_active,
                        *media_playing,
                        *viz_active,
                        media_prog,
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
                } else if let WidgetVisual::SunriseSunset {
                    arc_progress,
                    is_daytime,
                    ..
                } = visual
                {
                    let arc_h = (card.height - 14.0).clamp(22.0, 30.0);
                    let arc_rect = RectF::new(
                        card.x + W_PAD,
                        card.y + (card.height - arc_h) * 0.5,
                        SOLAR_LEAD_W,
                        arc_h,
                    );
                    draw_solar_arc(
                        &st.ctx.d2d_factory,
                        &rt,
                        arc_rect,
                        *arc_progress,
                        *is_daytime,
                        st.tokens.text_secondary,
                        st.tokens.warning,
                        st.tokens.accent,
                        true,
                    );
                    let left = card.x + W_PAD + SOLAR_LEAD_W + LEAD_GAP;
                    let tw = (card.right() - W_PAD - left).max(16.0);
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
                } else if let WidgetVisual::DayProgress { day_frac, .. } = visual {
                    paint_day_progress_tile(st, &rt, &font, card, *day_frac, primary, secondary);
                } else if let WidgetVisual::Stopwatch {
                    running,
                    elapsed_sec,
                    sweep_frac,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let ring_col = stopwatch_ring_color(&st.tokens, *running, *elapsed_sec);
                    let ring_frac = if *elapsed_sec > 0 {
                        (*sweep_frac).max(0.03)
                    } else {
                        0.0
                    };
                    draw_ring_meter(
                        &st.ctx.d2d_factory,
                        &rt,
                        cx,
                        cy,
                        LEAD_SIZE * 0.5 - 1.5,
                        2.6,
                        ring_frac,
                        st.tokens.text_secondary.with_alpha(0.22),
                        ring_col,
                    );
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 6.0, cy - 6.0, 12.0, 12.0),
                        GlyphKind::Timer,
                        st.tokens.text_primary,
                    );
                    let btns = draw_timer_buttons(
                        st,
                        &rt,
                        &font,
                        card,
                        *running,
                        false,
                        *elapsed_sec > 0,
                        true,
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (btns[0].x - 6.0 - text_left).max(16.0);
                    let sec_col = if *running {
                        st.tokens.success
                    } else if *elapsed_sec > 0 {
                        st.tokens.warning
                    } else {
                        st.tokens.text_secondary
                    };
                    draw_two_lines_tinted(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        st.tokens.text_primary,
                        sec_col,
                    );
                } else if let WidgetVisual::Countdown {
                    running,
                    finished,
                    remaining_sec,
                    total_sec,
                    remaining_frac,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let ring_col = countdown_ring_color(
                        &st.tokens,
                        *running,
                        *finished,
                        *remaining_sec,
                        *total_sec,
                        *remaining_frac,
                    );
                    let ring_frac = if *finished { 1.0 } else { *remaining_frac };
                    draw_ring_meter(
                        &st.ctx.d2d_factory,
                        &rt,
                        cx,
                        cy,
                        LEAD_SIZE * 0.5 - 1.5,
                        2.6,
                        ring_frac,
                        st.tokens.text_secondary.with_alpha(0.22),
                        ring_col,
                    );
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 6.0, cy - 6.0, 12.0, 12.0),
                        GlyphKind::Hourglass,
                        if *finished {
                            st.tokens.danger
                        } else {
                            st.tokens.text_primary
                        },
                    );
                    let dirty = *running || *finished || *remaining_sec != *total_sec;
                    let btns =
                        draw_timer_buttons(st, &rt, &font, card, *running, *finished, dirty, false);
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (btns[0].x - 6.0 - text_left).max(16.0);
                    let pri_col = if *finished {
                        st.tokens.danger
                    } else {
                        st.tokens.text_primary
                    };
                    let sec_col = if *finished {
                        st.tokens.danger
                    } else if *running {
                        ring_col
                    } else if *remaining_sec < *total_sec {
                        st.tokens.warning
                    } else {
                        st.tokens.text_secondary
                    };
                    draw_two_lines_tinted(
                        st, &rt, &font, text_left, card, tw, primary, secondary, pri_col, sec_col,
                    );
                } else if let WidgetVisual::TopCpu { pct, .. } = visual {
                    let frac = (*pct / 100.0).clamp(0.0, 1.0);
                    let col = load_color(&st.tokens, frac, "TopCpu");
                    paint_ring_bar_tile(
                        st,
                        &rt,
                        &font,
                        card,
                        frac,
                        frac,
                        GlyphKind::Cpu,
                        col,
                        primary,
                        secondary,
                    );
                } else if let WidgetVisual::TopRam { frac, .. } = visual {
                    let col = load_color(&st.tokens, *frac, "TopRam");
                    paint_ring_bar_tile(
                        st,
                        &rt,
                        &font,
                        card,
                        *frac,
                        *frac,
                        GlyphKind::Memory,
                        col,
                        primary,
                        secondary,
                    );
                } else if let WidgetVisual::Brightness { pct, .. } = visual {
                    let frac = (*pct as f32 / 100.0).clamp(0.0, 1.0);
                    paint_ring_bar_tile(
                        st,
                        &rt,
                        &font,
                        card,
                        frac,
                        frac,
                        GlyphKind::Weather,
                        st.tokens.warning,
                        primary,
                        secondary,
                    );
                } else if let WidgetVisual::Storage { used_frac, .. } = visual {
                    let col = load_color(&st.tokens, *used_frac, "Storage");
                    paint_ring_bar_tile(
                        st,
                        &rt,
                        &font,
                        card,
                        *used_frac,
                        *used_frac,
                        GlyphKind::Disk,
                        col,
                        primary,
                        secondary,
                    );
                } else if let WidgetVisual::NetSpeed {
                    down_active,
                    up_active,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(left + 1.0, cy - 9.0, 16.0, 18.0),
                        GlyphKind::Network,
                        if *down_active || *up_active {
                            st.tokens.accent
                        } else {
                            st.tokens.text_primary
                        },
                    );
                    // Mini dual activity bars next to network glyph.
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(st.tokens.text_secondary.with_alpha(0.22)),
                        None,
                    ) {
                        let bx = left + 19.0;
                        let dh = if *down_active { 12.0 } else { 4.0 };
                        let uh = if *up_active { 12.0 } else { 4.0 };
                        br.SetColor(&d2d_color(if *down_active {
                            st.tokens.accent
                        } else {
                            st.tokens.text_secondary.with_alpha(0.28)
                        }));
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(bx, cy + 7.0 - dh, 2.5, dh),
                            radiusX: 1.2,
                            radiusY: 1.2,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                        br.SetColor(&d2d_color(if *up_active {
                            st.tokens.success
                        } else {
                            st.tokens.text_secondary.with_alpha(0.28)
                        }));
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(bx + 4.0, cy + 7.0 - uh, 2.5, uh),
                            radiusX: 1.2,
                            radiusY: 1.2,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                    }
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines_tinted(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        if *down_active {
                            st.tokens.accent
                        } else if !*up_active {
                            // Fully idle: the whole tile steps back.
                            st.tokens.text_secondary
                        } else {
                            st.tokens.text_primary
                        },
                        if *up_active {
                            st.tokens.success
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                } else if let WidgetVisual::Battery {
                    pct,
                    charging,
                    energy_saver,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let col = battery_color(&st.tokens, *pct, *charging, *energy_saver);
                    // Critical and unplugged: wash the card in red so it is noticed
                    // from the corner of the eye, not only when read.
                    let critical = !*charging && pct.is_some_and(|p| p <= 10);
                    if critical {
                        if let Ok(br) = rt.CreateSolidColorBrush(
                            &d2d_color(st.tokens.danger.with_alpha(0.16)),
                            None,
                        ) {
                            let rad = st.tokens.widget_radius.max(4.0);
                            rt.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: d2d_rect(card.x, card.y, card.width, card.height),
                                    radiusX: rad,
                                    radiusY: rad,
                                },
                                &br,
                            );
                        }
                    }
                    draw_battery_gauge(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(left, cy - 7.5, 28.0, 15.0),
                        *pct,
                        *charging,
                        st.tokens.text_primary,
                        col,
                    );
                    let text_left = left + 28.0 + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    let sec_col = if *charging {
                        st.tokens.success
                    } else if *energy_saver || pct.is_some_and(|p| p <= 20) {
                        col
                    } else {
                        st.tokens.text_secondary
                    };
                    draw_two_lines_tinted(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        if critical {
                            st.tokens.danger
                        } else {
                            st.tokens.text_primary
                        },
                        sec_col,
                    );
                } else if let WidgetVisual::BluetoothBattery {
                    pct,
                    is_low,
                    kind_glyph,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    if let Some(p) = pct {
                        let col = crate::widgets::wireless_ring_color(&st.tokens, *p, *is_low);
                        draw_ring_meter(
                            &st.ctx.d2d_factory,
                            &rt,
                            cx,
                            cy,
                            LEAD_SIZE * 0.5 - 1.5,
                            2.6,
                            *p as f32 / 100.0,
                            st.tokens.text_secondary.with_alpha(0.22),
                            col,
                        );
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(cx - 6.5, cy - 6.5, 13.0, 13.0),
                            *kind_glyph,
                            st.tokens.text_primary,
                        );
                    } else {
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(cx - 9.0, cy - 9.0, 18.0, 18.0),
                            GlyphKind::Bluetooth,
                            st.tokens.text_secondary,
                        );
                    }
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines_tinted(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        st.tokens.text_primary,
                        if *is_low {
                            st.tokens.danger
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                } else if let WidgetVisual::UsbEject { count, .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let active = *count > 0;
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 8.5, cy - 8.5, 17.0, 17.0),
                        GlyphKind::Eject,
                        if active {
                            st.tokens.accent
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines_tinted(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        st.tokens.text_primary,
                        if active {
                            st.tokens.accent
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                    if active {
                        draw_state_dot(&rt, card, st.tokens.accent);
                    }
                } else if let WidgetVisual::OnScreenKeyboard { open, .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 9.0, cy - 9.0, 18.0, 18.0),
                        GlyphKind::Keyboard,
                        if *open {
                            st.tokens.accent
                        } else {
                            st.tokens.text_primary
                        },
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines_tinted(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        st.tokens.text_primary,
                        if *open {
                            st.tokens.accent
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                } else if let WidgetVisual::Notifications { dnd_on, .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 9.0, cy - 9.0, 18.0, 18.0),
                        GlyphKind::Bell,
                        if *dnd_on {
                            st.tokens.warning
                        } else {
                            st.tokens.text_primary
                        },
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines_tinted(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        st.tokens.text_primary,
                        if *dnd_on {
                            st.tokens.warning
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                } else if let WidgetVisual::VirtualDesktops { index, count, .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 9.0, cy - 9.0, 18.0, 18.0),
                        GlyphKind::TaskView,
                        st.tokens.accent,
                    );
                    let btns = timer_control_rects(card);
                    let hover = st.pointer_pos;
                    for (i, (b, gk)) in btns
                        .iter()
                        .zip([GlyphKind::ChevronLeft, GlyphKind::ChevronRight])
                        .enumerate()
                    {
                        let _ = i;
                        let hov = hover.is_some_and(|(px, py)| b.contains(px, py));
                        let (bcx, bcy) = (b.x + b.width * 0.5, b.y + b.height * 0.5);
                        if let Ok(br) = rt.CreateSolidColorBrush(
                            &d2d_color(if hov {
                                st.tokens.widget_card_hover
                            } else {
                                st.tokens.text_secondary.with_alpha(0.12)
                            }),
                            None,
                        ) {
                            rt.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: bcx, y: bcy },
                                    radiusX: 10.0,
                                    radiusY: 10.0,
                                },
                                &br,
                            );
                        }
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(bcx - 5.0, bcy - 5.0, 10.0, 10.0),
                            gk,
                            st.tokens.text_primary,
                        );
                    }
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (btns[0].x - 6.0 - text_left).max(16.0);
                    let fs = widget_font_scale(st.settings.size);
                    let p_sz = PRIMARY_SIZE * fs;
                    let p_h = p_sz + 4.0;
                    let top = card.y + ((card.height - p_h - 10.0) * 0.5).round();
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        primary,
                        RectF::new(text_left, top, tw, p_h),
                        &font,
                        p_sz,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        st.tokens.text_primary,
                    );
                    draw_desktop_dots_leading(
                        &rt,
                        text_left,
                        top + p_h + 4.0,
                        *index,
                        *count,
                        st.tokens.accent,
                        st.tokens.text_secondary,
                    );
                } else if let WidgetVisual::PowerMenu { .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(if is_hovered {
                            st.tokens.danger.with_alpha(0.22)
                        } else {
                            st.tokens.text_secondary.with_alpha(0.12)
                        }),
                        None,
                    ) {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 11.5,
                                radiusY: 11.5,
                            },
                            &br,
                        );
                    }
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 7.5, cy - 7.5, 15.0, 15.0),
                        GlyphKind::Power,
                        if is_hovered {
                            st.tokens.danger
                        } else {
                            st.tokens.text_primary
                        },
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                } else if let WidgetVisual::AiLimits {
                    peak_pct,
                    active_count,
                    peak_code,
                    top_bars,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let ring_col = ai_ring_color(
                        &st.tokens,
                        st.tokens.accent,
                        *active_count > 0,
                        *peak_pct,
                    );
                    draw_ring_meter(
                        &st.ctx.d2d_factory,
                        &rt,
                        cx,
                        cy,
                        LEAD_SIZE * 0.5 - 1.5,
                        2.6,
                        if *active_count > 0 {
                            (*peak_pct / 100.0).clamp(0.0, 1.0)
                        } else {
                            0.0
                        },
                        st.tokens.text_secondary.with_alpha(0.22),
                        ring_col,
                    );
                    // The busiest provider's own logo; a gauge when none is set up.
                    draw_glyph_or_brand(
                        st,
                        &rt,
                        RectF::new(cx - 6.5, cy - 6.5, 13.0, 13.0),
                        GlyphKind::Gauge,
                        peak_code.and_then(crate::render::svg_icon::BrandIcon::for_ai_badge),
                        if *active_count > 0 {
                            st.tokens.text_primary
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                    let btn = draw_ai_refresh_btn(st, &rt, card);
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (btn.x - 6.0 - text_left).max(16.0);
                    let fs = widget_font_scale(st.settings.size);
                    let p_sz = PRIMARY_SIZE * fs;
                    let s_sz = SECONDARY_SIZE * fs;
                    let p_h = p_sz + 4.0;
                    let s_h = s_sz + 3.0;
                    let bar_h = 2.8;
                    let block_h = p_h + s_h + 3.0 + bar_h;
                    let top = card.y + ((card.height - block_h) * 0.5).round();
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        primary,
                        RectF::new(text_left, top, tw, p_h),
                        &font,
                        p_sz,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        st.tokens.text_primary,
                    );
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        secondary,
                        RectF::new(text_left, top + p_h - 1.0, tw, s_h),
                        &font,
                        s_sz,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        st.tokens.text_secondary,
                    );
                    let by = top + p_h + s_h + 1.0;
                    let segs = top_bars.len().clamp(1, 4);
                    let gap = 3.0;
                    let seg_w = ((tw - gap * (segs.saturating_sub(1) as f32)) / segs as f32).max(4.0);
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(st.tokens.text_secondary.with_alpha(0.20)),
                        None,
                    ) {
                        for idx in 0..segs {
                            let sx = text_left + idx as f32 * (seg_w + gap);
                            let rr = D2D1_ROUNDED_RECT {
                                rect: d2d_rect(sx, by, seg_w, bar_h),
                                radiusX: bar_h * 0.5,
                                radiusY: bar_h * 0.5,
                            };
                            br.SetColor(&d2d_color(st.tokens.text_secondary.with_alpha(0.20)));
                            rt.FillRoundedRectangle(&rr, &br);
                            if let Some((col, frac)) = top_bars.get(idx) {
                                let f = frac.clamp(0.0, 1.0);
                                if f > 0.005 {
                                    br.SetColor(&d2d_color(*col));
                                    let frr = D2D1_ROUNDED_RECT {
                                        rect: d2d_rect(sx, by, (seg_w * f).max(bar_h), bar_h),
                                        radiusX: bar_h * 0.5,
                                        radiusY: bar_h * 0.5,
                                    };
                                    rt.FillRoundedRectangle(&frr, &br);
                                }
                            }
                        }
                    }
                } else if let WidgetVisual::AiQuota {
                    code,
                    brand,
                    configured,
                    pct,
                    session_pct,
                    weekly_pct,
                    single_bar,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let ring_col = ai_ring_color(&st.tokens, *brand, *configured, *pct);
                    draw_ring_meter(
                        &st.ctx.d2d_factory,
                        &rt,
                        cx,
                        cy,
                        LEAD_SIZE * 0.5 - 1.5,
                        2.6,
                        if *configured {
                            (*pct / 100.0).clamp(0.0, 1.0)
                        } else {
                            0.0
                        },
                        st.tokens.text_secondary.with_alpha(0.22),
                        ring_col,
                    );
                    let fs = widget_font_scale(st.settings.size);
                    let badge_col = if *configured {
                        *brand
                    } else {
                        st.tokens.text_secondary
                    };
                    draw_ai_badge(st, &rt, &font, code, cx, cy, 12.0, 7.5 * fs, badge_col);
                    let btn = draw_ai_refresh_btn(st, &rt, card);
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (btn.x - 6.0 - text_left).max(16.0);
                    let p_sz = PRIMARY_SIZE * fs;
                    let s_sz = SECONDARY_SIZE * fs;
                    let p_h = p_sz + 4.0;
                    let s_h = s_sz + 3.0;
                    let bar_h = 2.4;
                    let block_h = p_h + s_h + 4.0 + bar_h;
                    let top = card.y + ((card.height - block_h) * 0.5).round();
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        primary,
                        RectF::new(text_left, top, tw, p_h),
                        &font,
                        p_sz,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        st.tokens.text_primary,
                    );
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        secondary,
                        RectF::new(text_left, top + p_h - 1.0, tw, s_h),
                        &font,
                        s_sz,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        st.tokens.text_secondary,
                    );
                    let by = top + p_h + s_h + 1.0;
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(st.tokens.text_secondary.with_alpha(0.20)),
                        None,
                    ) {
                        let bars: Vec<f32> = if *single_bar {
                            vec![(*session_pct / 100.0).clamp(0.0, 1.0)]
                        } else {
                            vec![
                                (*session_pct / 100.0).clamp(0.0, 1.0),
                                (*weekly_pct / 100.0).clamp(0.0, 1.0),
                            ]
                        };
                        let half_w = if *single_bar {
                            tw.max(8.0)
                        } else {
                            ((tw - 3.0) * 0.5).max(8.0)
                        };
                        for (idx, frac) in bars.into_iter().enumerate() {
                            let bx = text_left + idx as f32 * (half_w + 3.0);
                            let rr = D2D1_ROUNDED_RECT {
                                rect: d2d_rect(bx, by, half_w, bar_h),
                                radiusX: bar_h * 0.5,
                                radiusY: bar_h * 0.5,
                            };
                            br.SetColor(&d2d_color(st.tokens.text_secondary.with_alpha(0.20)));
                            rt.FillRoundedRectangle(&rr, &br);
                            if *configured && frac > 0.005 {
                                let bar_col = if idx == 0 {
                                    ring_col
                                } else {
                                    st.tokens.accent
                                };
                                br.SetColor(&d2d_color(bar_col));
                                let frr = D2D1_ROUNDED_RECT {
                                    rect: d2d_rect(bx, by, (half_w * frac).max(bar_h), bar_h),
                                    radiusX: bar_h * 0.5,
                                    radiusY: bar_h * 0.5,
                                };
                                rt.FillRoundedRectangle(&frr, &br);
                            }
                        }
                    }
                } else if let WidgetVisual::Audio {
                    volume,
                    muted,
                    mic_muted,
                    bt_is_low,
                    device_glyph,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let ring_col = if *muted {
                        st.tokens.danger
                    } else {
                        st.tokens.accent
                    };
                    draw_ring_meter(
                        &st.ctx.d2d_factory,
                        &rt,
                        cx,
                        cy,
                        LEAD_SIZE * 0.5 - 1.5,
                        2.6,
                        if *muted { 0.0 } else { *volume },
                        st.tokens.text_secondary.with_alpha(0.22),
                        ring_col,
                    );
                    let gk = if *muted {
                        GlyphKind::Muted
                    } else if let Some(dg) = device_glyph {
                        *dg
                    } else if *volume < 0.45 {
                        GlyphKind::SpeakerLow
                    } else {
                        GlyphKind::Speaker
                    };
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 6.0, cy - 6.0, 12.0, 12.0),
                        gk,
                        if *muted {
                            st.tokens.danger
                        } else {
                            st.tokens.text_primary
                        },
                    );

                    // Inline Mute / Unmute button on the right
                    let btn = audio_mute_rect(card);
                    let hov = st.pointer_pos.is_some_and(|(px, py)| btn.contains(px, py));
                    let (bcx, bcy) = (btn.x + btn.width * 0.5, btn.y + btn.height * 0.5);
                    let bbg = if *muted {
                        st.tokens.danger.with_alpha(if hov { 0.30 } else { 0.20 })
                    } else if hov {
                        st.tokens.widget_card_hover
                    } else {
                        st.tokens.text_secondary.with_alpha(0.10)
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bbg), None) {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: bcx, y: bcy },
                                radiusX: 10.0,
                                radiusY: 10.0,
                            },
                            &br,
                        );
                    }
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(bcx - 5.5, bcy - 5.5, 11.0, 11.0),
                        if *muted {
                            GlyphKind::Speaker
                        } else {
                            GlyphKind::Muted
                        },
                        if *muted {
                            st.tokens.danger
                        } else {
                            st.tokens.text_secondary
                        },
                    );

                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (btn.x - 6.0 - text_left).max(16.0);
                    let fs = widget_font_scale(st.settings.size);
                    let p_sz = PRIMARY_SIZE * fs;
                    let s_sz = SECONDARY_SIZE * fs;
                    let p_h = p_sz + 4.0;
                    let s_h = s_sz + 3.0;
                    let bar_h = 2.4;
                    let block_h = p_h + s_h + 3.0 + bar_h;
                    let top = card.y + ((card.height - block_h) * 0.5).round();
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        primary,
                        RectF::new(text_left, top, tw, p_h),
                        &font,
                        p_sz,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        if *muted {
                            st.tokens.danger
                        } else {
                            st.tokens.text_primary
                        },
                    );
                    // The text comes from `format_widget_tile`, so the measured width
                    // and what is painted always agree (no more "soundco…").
                    let sec_owned = secondary.to_string();
                    let sec_col = if *mic_muted {
                        st.tokens.warning
                    } else if *bt_is_low {
                        st.tokens.danger
                    } else {
                        st.tokens.text_secondary
                    };
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        &sec_owned,
                        RectF::new(text_left, top + p_h - 1.0, tw, s_h),
                        &font,
                        s_sz,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        sec_col,
                    );
                    let by = top + p_h + s_h + 1.0;
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(st.tokens.text_secondary.with_alpha(0.20)),
                        None,
                    ) {
                        let tr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(text_left, by, tw, bar_h),
                            radiusX: bar_h * 0.5,
                            radiusY: bar_h * 0.5,
                        };
                        rt.FillRoundedRectangle(&tr, &br);
                        if !*muted && *volume > 0.005 {
                            br.SetColor(&d2d_color(st.tokens.accent));
                            let fr = D2D1_ROUNDED_RECT {
                                rect: d2d_rect(
                                    text_left,
                                    by,
                                    (tw * volume.clamp(0.0, 1.0)).max(bar_h),
                                    bar_h,
                                ),
                                radiusX: bar_h * 0.5,
                                radiusY: bar_h * 0.5,
                            };
                            rt.FillRoundedRectangle(&fr, &br);
                        }
                    }
                } else if let WidgetVisual::Microphone { muted, .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let col = if *muted {
                        st.tokens.danger
                    } else {
                        st.tokens.success
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(col.with_alpha(0.18)), None)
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
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 7.0, cy - 7.0, 14.0, 14.0),
                        if *muted {
                            GlyphKind::MicOff
                        } else {
                            GlyphKind::Mic
                        },
                        col,
                    );
                    // The tinted plate already says live / muted; no extra pill.
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines_tinted(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        if *muted {
                            st.tokens.danger
                        } else {
                            st.tokens.text_primary
                        },
                        st.tokens.text_secondary,
                    );
                } else if let WidgetVisual::QuickSettings {
                    night_light_on,
                    dnd_on,
                    master_muted,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let has_flag = *night_light_on || *dnd_on || *master_muted;
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(if has_flag {
                            st.tokens.accent.with_alpha(0.20)
                        } else {
                            st.tokens.text_secondary.with_alpha(0.12)
                        }),
                        None,
                    ) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(left, cy - 11.5, LEAD_SIZE, 23.0),
                            radiusX: 6.5,
                            radiusY: 6.5,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                    }
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 7.0, cy - 7.0, 14.0, 14.0),
                        GlyphKind::Wifi,
                        if has_flag {
                            st.tokens.accent
                        } else {
                            st.tokens.text_primary
                        },
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                    // Active status mini dots at top-right corner
                    let mut dx = card.right() - 7.5;
                    for (on, col) in [
                        (*master_muted, st.tokens.danger),
                        (*dnd_on, st.tokens.accent),
                        (*night_light_on, st.tokens.warning),
                    ] {
                        if on {
                            if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(col), None) {
                                rt.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: dx, y: card.y + 6.5 },
                                        radiusX: 2.3,
                                        radiusY: 2.3,
                                    },
                                    &br,
                                );
                            }
                            dx -= 6.5;
                        }
                    }
                } else if let WidgetVisual::NightLight { enabled, .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let bg = if *enabled {
                        st.tokens.warning.with_alpha(0.22)
                    } else {
                        st.tokens.text_secondary.with_alpha(0.12)
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bg), None) {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 11.5,
                                radiusY: 11.5,
                            },
                            &br,
                        );
                    }
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 7.0, cy - 7.0, 14.0, 14.0),
                        if *enabled {
                            GlyphKind::NightLight
                        } else {
                            GlyphKind::Weather
                        },
                        if *enabled {
                            st.tokens.warning
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                    // The tinted plate shows on/off; the ON/OFF pill repeated the
                    // second line and squeezed the title to "Night Lig…".
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines_tinted(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        st.tokens.text_primary,
                        if *enabled {
                            st.tokens.warning
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                } else if let WidgetVisual::DoNotDisturb { enabled, .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let bg = if *enabled {
                        st.tokens.accent.with_alpha(0.22)
                    } else {
                        st.tokens.text_secondary.with_alpha(0.12)
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bg), None) {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 11.5,
                                radiusY: 11.5,
                            },
                            &br,
                        );
                    }
                    draw_dnd_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 7.0, cy - 7.0, 14.0, 14.0),
                        *enabled,
                        if *enabled {
                            st.tokens.accent
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                    // The tinted plate shows on/off; the ON/OFF pill repeated the
                    // second line and squeezed the title to the title.
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines_tinted(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        st.tokens.text_primary,
                        if *enabled {
                            st.tokens.accent
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                } else if let WidgetVisual::KeyboardLayout { code, .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let kw = 32.0;
                    let kh = 21.0;
                    let kr = RectF::new(left, cy - kh * 0.5, kw, kh);
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(st.tokens.accent.with_alpha(0.18)),
                        None,
                    ) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(kr.x, kr.y, kr.width, kr.height),
                            radiusX: 5.0,
                            radiusY: 5.0,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                        br.SetColor(&d2d_color(st.tokens.accent.with_alpha(0.70)));
                        rt.DrawRoundedRectangle(&rr, &br, 1.1, None);
                    }
                    let fs = widget_font_scale(st.settings.size);
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        code,
                        kr,
                        &font,
                        9.5 * fs,
                        TextWeight::Bold,
                        TextAlign::Center,
                        st.tokens.text_primary,
                    );
                    let text_left = left + kw + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        secondary,
                        "Layout · Scroll",
                        TextAlign::Leading,
                    );
                } else if let WidgetVisual::Focus {
                    running,
                    is_break,
                    progress: fprog,
                    session_index,
                    total_sessions,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let ring_col = if *is_break {
                        st.tokens.success
                    } else if *running {
                        st.tokens.accent
                    } else if *fprog > 0.01 {
                        st.tokens.warning
                    } else {
                        st.tokens.accent
                    };
                    draw_ring_meter(
                        &st.ctx.d2d_factory,
                        &rt,
                        cx,
                        cy,
                        LEAD_SIZE * 0.5 - 1.5,
                        2.6,
                        *fprog,
                        st.tokens.text_secondary.with_alpha(0.22),
                        ring_col,
                    );
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 5.5, cy - 5.5, 11.0, 11.0),
                        GlyphKind::Focus,
                        ring_col,
                    );
                    let btns = draw_focus_buttons(
                        st,
                        &rt,
                        card,
                        *running,
                        *is_break,
                        *fprog > 0.01 || *is_break,
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (btns[0].x - 6.0 - text_left).max(16.0);
                    let fs = widget_font_scale(st.settings.size);
                    let p_sz = PRIMARY_SIZE * fs;
                    let s_sz = SECONDARY_SIZE * fs;
                    let p_h = p_sz + 4.0;
                    let s_h = s_sz + 3.0;
                    let dots_h = 5.0;
                    let top = card.y + ((card.height - (p_h + s_h + dots_h)) * 0.5).round();
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        primary,
                        RectF::new(text_left, top, tw, p_h),
                        &font,
                        p_sz,
                        TextWeight::SemiBold,
                        TextAlign::Leading,
                        st.tokens.text_primary,
                    );
                    draw_text(
                        &mut st.ctx,
                        &rt,
                        secondary,
                        RectF::new(text_left, top + p_h - 1.0, tw, s_h),
                        &font,
                        s_sz,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        if *is_break {
                            st.tokens.success
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                    draw_desktop_dots_leading(
                        &rt,
                        text_left,
                        top + p_h + s_h + 1.5,
                        *session_index,
                        *total_sessions,
                        ring_col,
                        st.tokens.text_secondary,
                    );
                } else if let WidgetVisual::ScreenTime { daily_frac, .. } = visual {
                    let col = st.tokens.accent;
                    paint_ring_bar_tile(
                        st,
                        &rt,
                        &font,
                        card,
                        *daily_frac,
                        *daily_frac,
                        GlyphKind::Clock,
                        col,
                        primary,
                        secondary,
                    );
                } else if let WidgetVisual::Todos {
                    open, total, frac, ..
                } = visual
                {
                    let all_done = *total > 0 && *open == 0;
                    let col = if all_done {
                        st.tokens.success
                    } else {
                        st.tokens.accent
                    };
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    draw_ring_meter(
                        &st.ctx.d2d_factory,
                        &rt,
                        cx,
                        cy,
                        LEAD_SIZE * 0.5 - 1.5,
                        2.6,
                        *frac,
                        st.tokens.text_secondary.with_alpha(0.22),
                        col,
                    );
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 6.0, cy - 6.0, 12.0, 12.0),
                        GlyphKind::Check,
                        col,
                    );
                    // The ring carries progress; text is the next task + counts.
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines_tinted(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        st.tokens.text_primary,
                        if all_done {
                            st.tokens.success
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                } else if let WidgetVisual::Notes { count, .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(st.tokens.warning.with_alpha(0.18)),
                        None,
                    ) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(left, cy - 11.5, LEAD_SIZE, 23.0),
                            radiusX: 6.5,
                            radiusY: 6.5,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                    }
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 7.0, cy - 7.0, 14.0, 14.0),
                        GlyphKind::Note,
                        st.tokens.warning,
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                    if *count > 0 {
                        draw_state_dot(&rt, card, st.tokens.warning);
                    }
                } else if let WidgetVisual::Calendar {
                    has_event,
                    happening_now,
                    soon,
                    day_num,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let hcol = if *happening_now {
                        st.tokens.success
                    } else if *soon {
                        st.tokens.warning
                    } else {
                        st.tokens.danger
                    };
                    draw_calendar_badge(
                        st,
                        &rt,
                        &font,
                        RectF::new(left, cy - 12.0, LEAD_SIZE, 24.0),
                        *day_num,
                        hcol,
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                    if *has_event {
                        draw_state_dot(
                            &rt,
                            card,
                            if *happening_now {
                                st.tokens.success
                            } else if *soon {
                                st.tokens.warning
                            } else {
                                st.tokens.accent
                            },
                        );
                    }
                } else if let WidgetVisual::RecentFiles { .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(st.tokens.accent.with_alpha(0.16)),
                        None,
                    ) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(left, cy - 11.5, LEAD_SIZE, 23.0),
                            radiusX: 6.5,
                            radiusY: 6.5,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                    }
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 7.0, cy - 7.0, 14.0, 14.0),
                        GlyphKind::Folder,
                        st.tokens.accent,
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                } else if let WidgetVisual::ActiveWindow {
                    monogram,
                    is_desktop,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let box_r = RectF::new(left, cy - 11.0, 26.0, 22.0);
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(if *is_desktop {
                            st.tokens.text_secondary.with_alpha(0.12)
                        } else {
                            st.tokens.accent.with_alpha(0.18)
                        }),
                        None,
                    ) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(box_r.x, box_r.y, box_r.width, box_r.height),
                            radiusX: 5.0,
                            radiusY: 5.0,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                        br.SetColor(&d2d_color(if *is_desktop {
                            st.tokens.border_rim
                        } else {
                            st.tokens.accent.with_alpha(0.65)
                        }));
                        rt.DrawRoundedRectangle(&rr, &br, 1.0, None);
                    }
                    if *is_desktop {
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            RectF::new(box_r.x + 6.5, box_r.y + 4.5, 13.0, 13.0),
                            GlyphKind::ShowDesktop,
                            st.tokens.text_secondary,
                        );
                    } else {
                        let fs = widget_font_scale(st.settings.size);
                        draw_text(
                            &mut st.ctx,
                            &rt,
                            monogram,
                            box_r,
                            &font,
                            9.0 * fs,
                            TextWeight::Bold,
                            TextAlign::Center,
                            st.tokens.accent,
                        );
                    }
                    let text_left = left + 26.0 + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                } else if let WidgetVisual::ClipboardQuick { has_text, .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(if *has_text {
                            st.tokens.accent.with_alpha(0.18)
                        } else {
                            st.tokens.text_secondary.with_alpha(0.12)
                        }),
                        None,
                    ) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(left, cy - 11.5, LEAD_SIZE, 23.0),
                            radiusX: 6.5,
                            radiusY: 6.5,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                    }
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 7.0, cy - 7.0, 14.0, 14.0),
                        GlyphKind::Clipboard,
                        if *has_text {
                            st.tokens.accent
                        } else {
                            st.tokens.text_secondary
                        },
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                    if *has_text {
                        draw_state_dot(&rt, card, st.tokens.accent);
                    }
                } else if let WidgetVisual::Screenshot { .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    if let Ok(br) = rt.CreateSolidColorBrush(
                        &d2d_color(if is_hovered {
                            st.tokens.accent.with_alpha(0.22)
                        } else {
                            st.tokens.text_secondary.with_alpha(0.14)
                        }),
                        None,
                    ) {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 11.5,
                                radiusY: 11.5,
                            },
                            &br,
                        );
                    }
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 7.0, cy - 7.0, 14.0, 14.0),
                        GlyphKind::Camera,
                        if is_hovered {
                            st.tokens.accent
                        } else {
                            st.tokens.text_primary
                        },
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                } else if let WidgetVisual::PowerToys {
                    installed,
                    awake_on,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let exe = st
                        .powertoys_exe
                        .get_or_insert_with(|| {
                            crate::platform::powertoys::detect_powertoys_exe()
                                .map(|p| p.to_string_lossy().into_owned())
                        })
                        .clone();
                    let icon_r = RectF::new(left + 1.0, cy - 11.0, 22.0, 22.0);
                    if !exe.is_some_and(|e| draw_exe_icon(st, &rt, dc.as_ref(), &e, icon_r)) {
                        draw_glyph(
                            &st.ctx.d2d_factory,
                            &rt,
                            icon_r,
                            GlyphKind::Focus,
                            st.tokens.accent,
                        );
                    }
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    let sec = if *awake_on { "Awake ON" } else { secondary };
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        sec,
                        TextAlign::Leading,
                    );
                    draw_state_dot(
                        &rt,
                        card,
                        if *awake_on || *installed {
                            st.tokens.success
                        } else {
                            st.tokens.warning
                        },
                    );
                } else if let WidgetVisual::Crypto {
                    sym,
                    change_pct,
                    has_data,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let col = if !has_data {
                        st.tokens.warning
                    } else if *change_pct >= 0.0 {
                        st.tokens.success
                    } else {
                        st.tokens.danger
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(col.with_alpha(0.18)), None)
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
                    draw_glyph_or_brand(
                        st,
                        &rt,
                        RectF::new(cx - 7.0, cy - 7.0, 14.0, 14.0),
                        GlyphKind::Coin,
                        crate::render::svg_icon::BrandIcon::for_crypto(sym),
                        col,
                    );
                    let mut text_right = card.right() - W_PAD;
                    if *has_data && change_pct.abs() > 0.001 {
                        let pw = draw_status_pill(
                            st,
                            &rt,
                            &font,
                            card.right() - 6.0,
                            cy,
                            &format!("{:+.1}%", change_pct),
                            col.with_alpha(0.18),
                            col,
                        );
                        text_right = card.right() - 6.0 - pw - 6.0;
                    }
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (text_right - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                } else if let WidgetVisual::Currency { has_rate, .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let col = if *has_rate {
                        st.tokens.accent
                    } else {
                        st.tokens.text_secondary
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(col.with_alpha(0.16)), None)
                    {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(left, cy - 11.5, LEAD_SIZE, 23.0),
                            radiusX: 6.5,
                            radiusY: 6.5,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                    }
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 7.0, cy - 7.0, 14.0, 14.0),
                        GlyphKind::Globe,
                        col,
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                } else if let WidgetVisual::GitHubActivity {
                    connected,
                    push_count,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let col = if *push_count > 0 {
                        st.tokens.success
                    } else if *connected {
                        st.tokens.accent
                    } else {
                        st.tokens.text_secondary
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(col.with_alpha(0.18)), None)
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
                    draw_glyph_or_brand(
                        st,
                        &rt,
                        RectF::new(cx - 7.0, cy - 7.0, 14.0, 14.0),
                        GlyphKind::Chart,
                        Some(crate::render::svg_icon::BrandIcon::GitHub),
                        col,
                    );
                    // "6P" was a cipher; the push count is in the second line.
                    let text_right = card.right() - W_PAD;
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (text_right - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                } else if let WidgetVisual::ColorPicker { swatch, .. } = visual {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let fill = swatch.unwrap_or(st.tokens.accent.with_alpha(0.18));
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(fill), None) {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 11.5,
                                radiusY: 11.5,
                            },
                            &br,
                        );
                        if swatch.is_some() {
                            br.SetColor(&d2d_color(st.tokens.border_rim));
                            rt.DrawEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: cx, y: cy },
                                    radiusX: 11.5,
                                    radiusY: 11.5,
                                },
                                &br,
                                1.2,
                                None,
                            );
                        }
                    }
                    let icon_col = if let Some(s) = swatch {
                        let lum = 0.299 * s.r + 0.587 * s.g + 0.114 * s.b;
                        if lum > 0.6 {
                            ColorRgba::new(0.08, 0.08, 0.10, 1.0)
                        } else {
                            ColorRgba::new(0.98, 0.98, 0.99, 1.0)
                        }
                    } else {
                        st.tokens.accent
                    };
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 6.5, cy - 6.5, 13.0, 13.0),
                        GlyphKind::Eyedropper,
                        icon_col,
                    );
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (card.right() - W_PAD - text_left).max(16.0);
                    draw_two_lines(
                        st,
                        &rt,
                        &font,
                        text_left,
                        card,
                        tw,
                        primary,
                        secondary,
                        TextAlign::Leading,
                    );
                } else if let WidgetVisual::CustomScript {
                    accent,
                    has_error,
                    progress: cprog,
                    ..
                } = visual
                {
                    let left = card.x + W_PAD;
                    let cy = card.y + card.height * 0.5;
                    let cx = left + LEAD_SIZE * 0.5;
                    let col = if *has_error {
                        st.tokens.danger
                    } else {
                        accent.unwrap_or(st.tokens.accent)
                    };
                    if let Some(f) = cprog {
                        draw_ring_meter(
                            &st.ctx.d2d_factory,
                            &rt,
                            cx,
                            cy,
                            LEAD_SIZE * 0.5 - 1.5,
                            2.6,
                            f.clamp(0.0, 1.0),
                            st.tokens.text_secondary.with_alpha(0.22),
                            col,
                        );
                    } else if let Ok(br) =
                        rt.CreateSolidColorBrush(&d2d_color(col.with_alpha(0.18)), None)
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
                    draw_glyph(
                        &st.ctx.d2d_factory,
                        &rt,
                        RectF::new(cx - 6.5, cy - 6.5, 13.0, 13.0),
                        GlyphKind::Terminal,
                        col,
                    );
                    let btn = draw_ai_refresh_btn(st, &rt, card);
                    let text_left = left + LEAD_SIZE + LEAD_GAP;
                    let tw = (btn.x - 6.0 - text_left).max(16.0);
                    let fs = widget_font_scale(st.settings.size);
                    let p_sz = PRIMARY_SIZE * fs;
                    let s_sz = SECONDARY_SIZE * fs;
                    if let Some(f) = cprog {
                        let p_h = p_sz + 4.0;
                        let s_h = s_sz + 3.0;
                        let bar_h = 2.4;
                        let top = card.y + ((card.height - (p_h + s_h + 3.0 + bar_h)) * 0.5).round();
                        draw_text(
                            &mut st.ctx,
                            &rt,
                            primary,
                            RectF::new(text_left, top, tw, p_h),
                            &font,
                            p_sz,
                            TextWeight::SemiBold,
                            TextAlign::Leading,
                            st.tokens.text_primary,
                        );
                        draw_text(
                            &mut st.ctx,
                            &rt,
                            secondary,
                            RectF::new(text_left, top + p_h - 1.0, tw, s_h),
                            &font,
                            s_sz,
                            TextWeight::Normal,
                            TextAlign::Leading,
                            st.tokens.text_secondary,
                        );
                        let by = top + p_h + s_h + 1.0;
                        if let Ok(br) = rt.CreateSolidColorBrush(
                            &d2d_color(st.tokens.text_secondary.with_alpha(0.20)),
                            None,
                        ) {
                            let tr = D2D1_ROUNDED_RECT {
                                rect: d2d_rect(text_left, by, tw, bar_h),
                                radiusX: bar_h * 0.5,
                                radiusY: bar_h * 0.5,
                            };
                            rt.FillRoundedRectangle(&tr, &br);
                            let fv = f.clamp(0.0, 1.0);
                            if fv > 0.005 {
                                br.SetColor(&d2d_color(col));
                                let fr = D2D1_ROUNDED_RECT {
                                    rect: d2d_rect(text_left, by, (tw * fv).max(bar_h), bar_h),
                                    radiusX: bar_h * 0.5,
                                    radiusY: bar_h * 0.5,
                                };
                                rt.FillRoundedRectangle(&fr, &br);
                            }
                        }
                    } else {
                        draw_two_lines(
                            st,
                            &rt,
                            &font,
                            text_left,
                            card,
                            tw,
                            primary,
                            secondary,
                            TextAlign::Leading,
                        );
                    }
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
                                let gcol = if id == "Weather" {
                                    weather_tint(&st.tokens, *gk)
                                } else {
                                    fg
                                };
                                draw_glyph(
                                    &st.ctx.d2d_factory,
                                    &rt,
                                    RectF::new(lead_cx - gs * 0.5, cy - gs * 0.5, gs, gs),
                                    *gk,
                                    gcol,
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

    // Crisp bottom hairline across the full-width top menu bar (macOS separation).
    if st.role == BarRole::TopStatusBar && st.settings.layout == DockLayout::FullWidth && vis {
        if let Ok(br) = rt.CreateSolidColorBrush(
            &d2d_color(st.tokens.border_rim.with_alpha(top_rim_alpha)),
            None,
        ) {
            let y = local_bar.bottom() - 0.5;
            rt.DrawLine(
                D2D_POINT_2F { x: local_bar.x, y },
                D2D_POINT_2F {
                    x: local_bar.right(),
                    y,
                },
                &br,
                1.0,
                None,
            );
        }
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
                    SlotKind::QuickSettingsCluster {
                        battery_pct,
                        battery_charging,
                        ..
                    } => {
                        let base = st.loc.get_or("QuickSettings", "Quick Settings");
                        Some(match battery_pct {
                            Some(p) if *battery_charging => format!("{base} · {p}% ⚡"),
                            Some(p) => format!("{base} · {p}%"),
                            None => base.into(),
                        })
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
                    SlotKind::AppTitle { .. } | SlotKind::TopBarMenu { .. } => None,
                    SlotKind::TopTrayToggle { expanded } => Some(if *expanded {
                        st.loc.get_or("TopBar_TrayCollapse", "Hide tray icons").into()
                    } else {
                        st.loc
                            .get_or("TopBar_TrayExpand", "Show pinned tray icons")
                            .into()
                    }),
                    SlotKind::TopBarStatus {
                        dnd_on,
                        night_light_on,
                        mic_muted,
                    } => {
                        let mut parts: Vec<String> = Vec::with_capacity(3);
                        if *dnd_on {
                            parts.push(
                                st.loc
                                    .get_or("TopMenu_DoNotDisturb", "Do Not Disturb")
                                    .into(),
                            );
                        }
                        if *night_light_on {
                            parts.push(st.loc.get_or("TopMenu_NightLight", "Night Light").into());
                        }
                        if *mic_muted {
                            parts.push(
                                st.loc.get_or("TopBar_MicMuted", "Microphone Muted").into(),
                            );
                        }
                        if parts.is_empty() {
                            None
                        } else {
                            Some(parts.join(" · "))
                        }
                    }
                    SlotKind::Widget { id, visual, .. } => {
                        let compact = st
                            .settings
                            .widget_sizes
                            .get(slot.key.strip_prefix("widget:").unwrap_or(id.as_str()))
                            .is_some_and(|v| v == "small");
                        if compact {
                            let rich = match visual {
                                WidgetVisual::SunriseSunset { tooltip, .. }
                                | WidgetVisual::DayProgress { tooltip, .. }
                                | WidgetVisual::Stopwatch { tooltip, .. }
                                | WidgetVisual::Countdown { tooltip, .. }
                                | WidgetVisual::SystemStats { tooltip, .. }
                                | WidgetVisual::TopCpu { tooltip, .. }
                                | WidgetVisual::TopRam { tooltip, .. }
                                | WidgetVisual::Brightness { tooltip, .. }
                                | WidgetVisual::NetSpeed { tooltip, .. }
                                | WidgetVisual::Battery { tooltip, .. }
                                | WidgetVisual::BluetoothBattery { tooltip, .. }
                                | WidgetVisual::Storage { tooltip, .. }
                                | WidgetVisual::UsbEject { tooltip, .. }
                                | WidgetVisual::OnScreenKeyboard { tooltip, .. }
                                | WidgetVisual::Notifications { tooltip, .. }
                                | WidgetVisual::VirtualDesktops { tooltip, .. }
                                | WidgetVisual::PowerMenu { tooltip, .. }
                                | WidgetVisual::AiLimits { tooltip, .. }
                                | WidgetVisual::AiQuota { tooltip, .. }
                                | WidgetVisual::Media { tooltip, .. }
                                | WidgetVisual::Audio { tooltip, .. }
                                | WidgetVisual::Microphone { tooltip, .. }
                                | WidgetVisual::QuickSettings { tooltip, .. }
                                | WidgetVisual::NightLight { tooltip, .. }
                                | WidgetVisual::DoNotDisturb { tooltip, .. }
                                | WidgetVisual::KeyboardLayout { tooltip, .. }
                                | WidgetVisual::Focus { tooltip, .. }
                                | WidgetVisual::ScreenTime { tooltip, .. }
                                | WidgetVisual::Todos { tooltip, .. }
                                | WidgetVisual::Notes { tooltip, .. }
                                | WidgetVisual::Calendar { tooltip, .. }
                                | WidgetVisual::RecentFiles { tooltip, .. }
                                | WidgetVisual::ActiveWindow { tooltip, .. }
                                | WidgetVisual::ClipboardQuick { tooltip, .. }
                                | WidgetVisual::Screenshot { tooltip, .. }
                                | WidgetVisual::PowerToys { tooltip, .. }
                                | WidgetVisual::Crypto { tooltip, .. }
                                | WidgetVisual::Currency { tooltip, .. }
                                | WidgetVisual::GitHubActivity { tooltip, .. }
                                | WidgetVisual::ColorPicker { tooltip, .. }
                                | WidgetVisual::CustomScript { tooltip, .. } => Some(tooltip.clone()),
                                WidgetVisual::None => None,
                            };
                            Some(rich.unwrap_or_else(|| id.clone()))
                        } else {
                            None
                        }
                    }
                };
                if let Some(label) = tip {
                    if !label.is_empty() {
                        let sz = rt.GetSize();
                        let tw = (st
                            .ctx
                            .measure_text(&label, &font, 11.0, TextWeight::SemiBold)
                            + 16.0)
                            .min(260.0);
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
const SOLAR_LEAD_W: f32 = 34.0;
const TIMER_BTN: f32 = 22.0;
const TIMER_BTN_GAP: f32 = 4.0;
const AI_BTN: f32 = 22.0;

pub(super) fn ai_refresh_rect(card: RectF) -> RectF {
    let y = card.y + (card.height - AI_BTN) * 0.5;
    RectF::new(card.right() - 6.0 - AI_BTN, y, AI_BTN, AI_BTN)
}

pub(super) fn audio_mute_rect(card: RectF) -> RectF {
    ai_refresh_rect(card)
}

unsafe fn draw_calendar_badge(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    font: &str,
    rect: RectF,
    day_num: u32,
    header_col: ColorRgba,
) {
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(st.tokens.widget_card), None) {
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(rect.x, rect.y, rect.width, rect.height),
            radiusX: 4.5,
            radiusY: 4.5,
        };
        rt.FillRoundedRectangle(&rr, &br);
        br.SetColor(&d2d_color(st.tokens.border_rim));
        rt.DrawRoundedRectangle(&rr, &br, 1.0, None);

        let bar_h = (rect.height * 0.28).clamp(5.0, 8.0);
        br.SetColor(&d2d_color(header_col));
        let hrr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(rect.x + 1.0, rect.y + 1.0, rect.width - 2.0, bar_h),
            radiusX: 3.0,
            radiusY: 3.0,
        };
        rt.FillRoundedRectangle(&hrr, &br);
    }
    let top_off = (rect.height * 0.25).clamp(5.0, 8.0);
    draw_text(
        &mut st.ctx,
        rt,
        &day_num.to_string(),
        RectF::new(rect.x, rect.y + top_off, rect.width, rect.height - top_off),
        font,
        (rect.height * 0.44).clamp(9.5, 13.0),
        TextWeight::Bold,
        TextAlign::Center,
        st.tokens.text_primary,
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_focus_buttons(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    card: RectF,
    running: bool,
    is_break: bool,
    dirty: bool,
) -> [RectF; 2] {
    let btns = timer_control_rects(card);
    let hover = st.pointer_pos;
    let b0 = btns[0];
    let hov0 = hover.is_some_and(|(px, py)| b0.contains(px, py));
    let (cx0, cy0) = (b0.x + b0.width * 0.5, b0.y + b0.height * 0.5);
    let base_col = if is_break {
        st.tokens.success
    } else {
        st.tokens.accent
    };
    let bg0 = if running {
        if hov0 {
            lighten(base_col, 0.14)
        } else {
            base_col
        }
    } else if hov0 {
        st.tokens.widget_card_hover
    } else {
        st.tokens.text_secondary.with_alpha(0.14)
    };
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bg0), None) {
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx0, y: cy0 },
                radiusX: 10.0,
                radiusY: 10.0,
            },
            &br,
        );
    }
    let (gk0, fg0) = if running {
        (GlyphKind::Pause, ColorRgba::new(1.0, 1.0, 1.0, 1.0))
    } else {
        (GlyphKind::Play, st.tokens.text_primary)
    };
    let nudge0 = if gk0 == GlyphKind::Play { 0.8 } else { 0.0 };
    draw_glyph(
        &st.ctx.d2d_factory,
        rt,
        RectF::new(cx0 - 5.0 + nudge0, cy0 - 5.0, 10.0, 10.0),
        gk0,
        fg0,
    );

    let b1 = btns[1];
    let hov1 = hover.is_some_and(|(px, py)| b1.contains(px, py));
    let (cx1, cy1) = (b1.x + b1.width * 0.5, b1.y + b1.height * 0.5);
    let bg1 = if hov1 {
        st.tokens.widget_card_hover
    } else {
        st.tokens.text_secondary.with_alpha(0.10)
    };
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bg1), None) {
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx1, y: cy1 },
                radiusX: 10.0,
                radiusY: 10.0,
            },
            &br,
        );
    }
    let gk1 = if running {
        GlyphKind::Next
    } else {
        GlyphKind::Reset
    };
    let fg1 = if running || dirty {
        st.tokens.text_primary
    } else {
        st.tokens.text_secondary.with_alpha(0.45)
    };
    draw_glyph(
        &st.ctx.d2d_factory,
        rt,
        RectF::new(cx1 - 5.0, cy1 - 5.0, 10.0, 10.0),
        gk1,
        fg1,
    );
    btns
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_status_pill(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    font: &str,
    right_x: f32,
    cy: f32,
    label: &str,
    bg: ColorRgba,
    fg: ColorRgba,
) -> f32 {
    let pw = (st
        .ctx
        .measure_text(label, font, 8.5, TextWeight::Bold)
        + 10.0)
        .max(26.0);
    let ph = 15.0;
    let r = RectF::new(right_x - pw, cy - ph * 0.5, pw, ph);
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bg), None) {
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(r.x, r.y, r.width, r.height),
            radiusX: ph * 0.5,
            radiusY: ph * 0.5,
        };
        rt.FillRoundedRectangle(&rr, &br);
    }
    draw_text(
        &mut st.ctx,
        rt,
        label,
        r,
        font,
        8.5,
        TextWeight::Bold,
        TextAlign::Center,
        fg,
    );
    pw
}

unsafe fn draw_dnd_glyph(
    factory: &windows::Win32::Graphics::Direct2D::ID2D1Factory1,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    rect: RectF,
    enabled: bool,
    col: ColorRgba,
) {
    draw_glyph(factory, rt, rect, GlyphKind::Bell, col);
    if enabled {
        if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(col), None) {
            rt.DrawLine(
                D2D_POINT_2F {
                    x: rect.x + 1.5,
                    y: rect.bottom() - 1.5,
                },
                D2D_POINT_2F {
                    x: rect.right() - 1.5,
                    y: rect.y + 1.5,
                },
                &br,
                1.5,
                None,
            );
        }
    }
}

fn ai_ring_color(
    tokens: &ThemeTokens,
    base: ColorRgba,
    configured: bool,
    pct: f32,
) -> ColorRgba {
    if !configured {
        tokens.text_secondary.with_alpha(0.32)
    } else if pct >= 85.0 {
        tokens.danger
    } else if pct >= 65.0 {
        tokens.warning
    } else {
        base
    }
}

unsafe fn draw_ai_refresh_btn(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    card: RectF,
) -> RectF {
    let btn = ai_refresh_rect(card);
    let hov = st.pointer_pos.is_some_and(|(px, py)| btn.contains(px, py));
    let (cx, cy) = (btn.x + btn.width * 0.5, btn.y + btn.height * 0.5);
    let bg = if hov {
        st.tokens.widget_card_hover
    } else {
        st.tokens.text_secondary.with_alpha(0.10)
    };
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bg), None) {
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: 10.0,
                radiusY: 10.0,
            },
            &br,
        );
    }
    draw_glyph(
        &st.ctx.d2d_factory,
        rt,
        RectF::new(cx - 5.5, cy - 5.5, 11.0, 11.0),
        GlyphKind::Reset,
        if hov {
            st.tokens.accent
        } else {
            st.tokens.text_secondary
        },
    );
    btn
}

pub(super) fn timer_control_rects(card: RectF) -> [RectF; 2] {
    let y = card.y + (card.height - TIMER_BTN) * 0.5;
    let right = card.right() - 6.0;
    [
        RectF::new(
            right - TIMER_BTN * 2.0 - TIMER_BTN_GAP,
            y,
            TIMER_BTN,
            TIMER_BTN,
        ),
        RectF::new(right - TIMER_BTN, y, TIMER_BTN, TIMER_BTN),
    ]
}

fn stopwatch_ring_color(tokens: &ThemeTokens, running: bool, elapsed_sec: u32) -> ColorRgba {
    if running {
        tokens.success
    } else if elapsed_sec > 0 {
        tokens.warning
    } else {
        tokens.accent
    }
}

fn countdown_ring_color(
    tokens: &ThemeTokens,
    running: bool,
    finished: bool,
    remaining_sec: u32,
    total_sec: u32,
    remaining_frac: f32,
) -> ColorRgba {
    if finished || (running && remaining_sec <= 10) {
        tokens.danger
    } else if (!running && remaining_sec < total_sec) || (running && remaining_frac <= 0.2) {
        tokens.warning
    } else {
        tokens.accent
    }
}

unsafe fn draw_state_dot(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    card: RectF,
    color: ColorRgba,
) {
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(color), None) {
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: card.right() - 6.5,
                    y: card.y + 6.5,
                },
                radiusX: 2.6,
                radiusY: 2.6,
            },
            &br,
        );
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_timer_buttons(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    font: &str,
    card: RectF,
    running: bool,
    finished: bool,
    dirty: bool,
    is_stopwatch: bool,
) -> [RectF; 2] {
    let btns = timer_control_rects(card);
    let hover = st.pointer_pos;
    // Button 0: Play / Pause / Restart.
    let b0 = btns[0];
    let hov0 = hover.is_some_and(|(px, py)| b0.contains(px, py));
    let (cx0, cy0) = (b0.x + b0.width * 0.5, b0.y + b0.height * 0.5);
    let bg0 = if finished {
        Some(if hov0 {
            lighten(st.tokens.danger, 0.14)
        } else {
            st.tokens.danger
        })
    } else if running {
        Some(if hov0 {
            lighten(st.tokens.accent, 0.14)
        } else {
            st.tokens.accent
        })
    } else if hov0 {
        Some(st.tokens.widget_card_hover)
    } else {
        Some(st.tokens.text_secondary.with_alpha(0.14))
    };
    if let Some(col) = bg0 {
        if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(col), None) {
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx0, y: cy0 },
                    radiusX: 10.0,
                    radiusY: 10.0,
                },
                &br,
            );
        }
    }
    let (gk0, fg0) = if running {
        (GlyphKind::Pause, ColorRgba::new(1.0, 1.0, 1.0, 1.0))
    } else if finished {
        (GlyphKind::Reset, ColorRgba::new(1.0, 1.0, 1.0, 1.0))
    } else {
        (GlyphKind::Play, st.tokens.text_primary)
    };
    let nudge0 = if gk0 == GlyphKind::Play { 0.8 } else { 0.0 };
    draw_glyph(
        &st.ctx.d2d_factory,
        rt,
        RectF::new(cx0 - 5.0 + nudge0, cy0 - 5.0, 10.0, 10.0),
        gk0,
        fg0,
    );

    // Button 1: Stopwatch -> Lap (while running) / Reset (while paused); Countdown -> Reset (when dirty) / +1m (when ready).
    let b1 = btns[1];
    let hov1 = hover.is_some_and(|(px, py)| b1.contains(px, py));
    let (cx1, cy1) = (b1.x + b1.width * 0.5, b1.y + b1.height * 0.5);
    let bg1 = if hov1 {
        st.tokens.widget_card_hover
    } else {
        st.tokens.text_secondary.with_alpha(0.10)
    };
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(bg1), None) {
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx1, y: cy1 },
                radiusX: 10.0,
                radiusY: 10.0,
            },
            &br,
        );
    }
    if is_stopwatch {
        let gk1 = if running {
            GlyphKind::Flag
        } else {
            GlyphKind::Reset
        };
        let fg1 = if running || dirty {
            st.tokens.text_primary
        } else {
            st.tokens.text_secondary.with_alpha(0.40)
        };
        draw_glyph(
            &st.ctx.d2d_factory,
            rt,
            RectF::new(cx1 - 5.0, cy1 - 5.0, 10.0, 10.0),
            gk1,
            fg1,
        );
    } else if dirty {
        draw_glyph(
            &st.ctx.d2d_factory,
            rt,
            RectF::new(cx1 - 5.0, cy1 - 5.0, 10.0, 10.0),
            GlyphKind::Reset,
            st.tokens.text_primary,
        );
    } else {
        draw_text(
            &mut st.ctx,
            rt,
            "+1",
            b1,
            font,
            9.5,
            TextWeight::SemiBold,
            TextAlign::Center,
            st.tokens.text_primary,
        );
    }
    btns
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_day_progress_tile(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    font: &str,
    card: RectF,
    day_frac: f32,
    primary: &str,
    secondary: &str,
) {
    let col = st.tokens.accent;
    paint_ring_bar_tile(
        st,
        rt,
        font,
        card,
        day_frac,
        day_frac,
        GlyphKind::Clock,
        col,
        primary,
        secondary,
    );
}

/// Sky icons carry their weather: amber sun and storm, accent-blue rain and
/// snow, neutral clouds and fog.
fn weather_tint(tokens: &ThemeTokens, gk: GlyphKind) -> ColorRgba {
    match gk {
        GlyphKind::Weather | GlyphKind::CloudSun | GlyphKind::CloudBolt => tokens.warning,
        GlyphKind::CloudRain | GlyphKind::CloudSnow => tokens.accent,
        _ => tokens.text_primary,
    }
}

/// Draws a service's own logo when one is available, else the generic glyph.
unsafe fn draw_glyph_or_brand(
    st: &DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    rect: RectF,
    glyph: GlyphKind,
    brand: Option<crate::render::svg_icon::BrandIcon>,
    color: ColorRgba,
) {
    match brand {
        Some(b) => {
            // Logos are filled shapes and read larger than stroked glyphs.
            let inset = rect.width * 0.08;
            crate::render::svg_icon::draw_brand_icon(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(
                    rect.x + inset,
                    rect.y + inset,
                    rect.width - inset * 2.0,
                    rect.height - inset * 2.0,
                ),
                b,
                color,
            )
        }
        None => draw_glyph(&st.ctx.d2d_factory, rt, rect, glyph, color),
    }
}

/// AI quota badge: the provider's logo if it has a freely licensed one, otherwise
/// its two-letter monogram.
#[allow(clippy::too_many_arguments)]
unsafe fn draw_ai_badge(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    font: &str,
    code: &str,
    cx: f32,
    cy: f32,
    logo: f32,
    text_size: f32,
    color: ColorRgba,
) {
    if let Some(b) = crate::render::svg_icon::BrandIcon::for_ai_badge(code) {
        crate::render::svg_icon::draw_brand_icon(
            &st.ctx.d2d_factory,
            rt,
            RectF::new(cx - logo * 0.5, cy - logo * 0.5, logo, logo),
            b,
            color,
        );
    } else {
        draw_text(
            &mut st.ctx,
            rt,
            code,
            RectF::new(cx - logo, cy - logo * 0.5, logo * 2.0, logo),
            font,
            text_size,
            TextWeight::Bold,
            TextAlign::Center,
            color,
        );
    }
}

fn battery_color(
    tokens: &ThemeTokens,
    pct: Option<u8>,
    charging: bool,
    energy_saver: bool,
) -> ColorRgba {
    if charging {
        tokens.success
    } else if let Some(p) = pct {
        if p <= 10 {
            tokens.danger
        } else if p <= 20 || energy_saver {
            tokens.warning
        } else {
            tokens.success
        }
    } else {
        tokens.accent
    }
}

unsafe fn draw_desktop_dots(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    center_x: f32,
    cy: f32,
    index: u32,
    count: u32,
    accent: ColorRgba,
    muted: ColorRgba,
) {
    let n = count.clamp(1, 6);
    let active = index.clamp(1, n);
    let mut total_w = 0.0f32;
    for i in 1..=n {
        total_w += if i == active { 10.0 } else { 4.0 };
        if i < n {
            total_w += 3.0;
        }
    }
    draw_desktop_dots_leading(
        rt,
        center_x - total_w * 0.5,
        cy,
        index,
        count,
        accent,
        muted,
    );
}

unsafe fn draw_desktop_dots_leading(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    start_x: f32,
    cy: f32,
    index: u32,
    count: u32,
    accent: ColorRgba,
    muted: ColorRgba,
) {
    let n = count.clamp(1, 6);
    let active = index.clamp(1, n);
    let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(muted.with_alpha(0.35)), None) else {
        return;
    };
    let mut x = start_x;
    for i in 1..=n {
        let is_act = i == active;
        let w = if is_act { 10.0 } else { 4.0 };
        let h = 4.0;
        br.SetColor(&d2d_color(if is_act {
            accent
        } else {
            muted.with_alpha(0.35)
        }));
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(x, cy - h * 0.5, w, h),
            radiusX: 2.0,
            radiusY: 2.0,
        };
        rt.FillRoundedRectangle(&rr, &br);
        x += w + 3.0;
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_ring_bar_tile(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    font: &str,
    card: RectF,
    ring_frac: f32,
    bar_frac: f32,
    glyph: GlyphKind,
    ring_col: ColorRgba,
    primary: &str,
    secondary: &str,
) {
    let mut left = card.x + W_PAD;
    let cy = card.y + card.height * 0.5;
    let cx = left + LEAD_SIZE * 0.5;
    draw_ring_meter(
        &st.ctx.d2d_factory,
        rt,
        cx,
        cy,
        LEAD_SIZE * 0.5 - 1.5,
        2.6,
        ring_frac,
        st.tokens.text_secondary.with_alpha(0.22),
        ring_col,
    );
    draw_glyph(
        &st.ctx.d2d_factory,
        rt,
        RectF::new(cx - 6.0, cy - 6.0, 12.0, 12.0),
        glyph,
        st.tokens.text_primary,
    );
    left += LEAD_SIZE + LEAD_GAP;
    let tw = (card.right() - W_PAD - left).max(20.0);
    let fs = widget_font_scale(st.settings.size);
    let p_sz = PRIMARY_SIZE * fs;
    let s_sz = SECONDARY_SIZE * fs;
    if secondary.is_empty() {
        draw_text(
            &mut st.ctx,
            rt,
            primary,
            RectF::new(left, card.y, tw, card.height - 5.0),
            font,
            p_sz,
            TextWeight::SemiBold,
            TextAlign::Leading,
            st.tokens.text_primary,
        );
    } else {
        let p_h = p_sz + 4.0;
        let s_h = s_sz + 3.0;
        let bar_h = 2.5;
        let block_h = p_h + s_h + 3.0 + bar_h;
        let top = card.y + ((card.height - block_h) * 0.5).round();
        draw_text(
            &mut st.ctx,
            rt,
            primary,
            RectF::new(left, top, tw, p_h),
            font,
            p_sz,
            TextWeight::SemiBold,
            TextAlign::Leading,
            st.tokens.text_primary,
        );
        draw_text(
            &mut st.ctx,
            rt,
            secondary,
            RectF::new(left, top + p_h - 1.0, tw, s_h),
            font,
            s_sz,
            TextWeight::Normal,
            TextAlign::Leading,
            st.tokens.text_secondary,
        );
        let by = top + p_h + s_h + 1.0;
        if let Ok(tb) = rt.CreateSolidColorBrush(
            &d2d_color(st.tokens.text_secondary.with_alpha(0.22)),
            None,
        ) {
            let rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(left, by, tw, bar_h),
                radiusX: bar_h * 0.5,
                radiusY: bar_h * 0.5,
            };
            rt.FillRoundedRectangle(&rr, &tb);
            let f = bar_frac.clamp(0.0, 1.0);
            if f > 0.005 {
                tb.SetColor(&d2d_color(ring_col));
                let rr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(left, by, (tw * f).max(bar_h), bar_h),
                    radiusX: bar_h * 0.5,
                    radiusY: bar_h * 0.5,
                };
                rt.FillRoundedRectangle(&rr, &tb);
            }
        }
    }
}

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
            } else if let Some(dev) = crate::widgets::audio_output_device(data.wireless) {
                crate::widgets::wireless_glyph(dev.kind)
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
        "Weather" => data
            .weather
            .map(|w| crate::render::primitives::weather_glyph(w.weather_code))
            .unwrap_or(GlyphKind::Cloud),
        "Brightness" => GlyphKind::Weather,
        "SunriseSunset" => {
            let snap = crate::productivity::sunrise::today_solar_snapshot(
                data.settings.sunrise_lat,
                data.settings.sunrise_lon,
            );
            if snap.is_daytime {
                GlyphKind::Sunrise
            } else {
                GlyphKind::NightLight
            }
        }
        "DayProgress" => GlyphKind::Clock,
        "Stopwatch" | "Focus" => GlyphKind::Timer,
        "Countdown" => GlyphKind::Hourglass,
        "ScreenTime" => GlyphKind::Clock,
        "TopCpu" => GlyphKind::Cpu,
        "TopRam" => GlyphKind::Memory,
        "NetSpeed" => GlyphKind::Network,
        "Battery" => GlyphKind::Battery,
        "BluetoothBattery" => crate::widgets::featured_wireless(data.wireless)
            .map(|d| crate::widgets::wireless_glyph(d.kind))
            .unwrap_or(GlyphKind::Bluetooth),
        "Storage" => GlyphKind::Disk,
        "UsbEject" => GlyphKind::Eject,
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
        "CustomScript" => GlyphKind::Terminal,
        other if other.starts_with("custom:") => GlyphKind::Terminal,
        other if other.starts_with("AiLimits") || other.starts_with("AiUsage") => GlyphKind::Gauge,
        _ => return None,
    })
}

/// Strips decorative symbol prefixes ("⏻ Power", "☀ 40%") when a real glyph is drawn.
fn display_primary(id: &str, primary: &str, has_glyph: bool) -> String {
    if !has_glyph || id == "NetSpeed" || id == "SunriseSunset" {
        return primary.to_string();
    }
    let trimmed = primary.trim_start_matches(|c: char| {
        !(c.is_alphanumeric() || c == '—' || c == '-' || c == '−' || c == '+' || c == '$')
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

pub(super) fn compact_media_play_rect(r: RectF, viz_space: bool) -> RectF {
    let right_reserved = if viz_space { 26.0 } else { 0.0 };
    let btn_sz = (r.height - 6.0).clamp(16.0, 20.0);
    RectF::new(
        r.right() - C_PAD - right_reserved - btn_sz,
        r.y + (r.height - btn_sz) * 0.5,
        btn_sz,
        btn_sz,
    )
}

/// Single-line width for the top status bar: lead, primary and (short) secondary text.
pub(super) fn measure_widget_compact(
    st: &mut DockState,
    tile: &crate::widgets::WidgetRenderText,
    glyph: Option<GlyphKind>,
    columns: &[WidgetColumn],
    media_active: bool,
    viz_active: bool,
    visual: &WidgetVisual,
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
    if tile.id == "NetSpeed" {
        let pw = ctx.measure_text("↓ 000.0 MB/s", &font, C_PRIMARY, TextWeight::SemiBold);
        let sw = ctx.measure_text("↑ 000.0 MB/s", &font, C_SECONDARY, TextWeight::Normal);
        return (C_PAD * 2.0 + C_LEAD + C_LEAD_GAP + pw + 6.0 + sw).ceil();
    }
    if tile.id == "Media" {
        let title_w = ctx
            .measure_text(&tile.primary, &font, C_PRIMARY, TextWeight::SemiBold)
            .clamp(48.0, 132.0);
        let art_w = 18.0 + 6.0;
        let ctrl_w = if media_active { 24.0 } else { 0.0 };
        let viz_w = if viz_active { 26.0 } else { 0.0 };
        return (C_PAD * 2.0 + art_w + title_w + ctrl_w + viz_w).ceil();
    }
    let has_brand_lead = matches!(
        visual,
        WidgetVisual::AiQuota { .. } | WidgetVisual::Crypto { .. } | WidgetVisual::ColorPicker { .. }
    ) || tile.id == "GitHubActivity";
    let lead = if glyph.is_some() || tile.progress_frac.is_some() || has_brand_lead {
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
        let p = display_primary(&tile.id, &tile.primary, glyph.is_some() || has_brand_lead);
        let mut w = ctx.measure_text(&digit_template(&p), &font, C_PRIMARY, TextWeight::SemiBold);
        if p.ends_with('%') {
            w = w.max(ctx.measure_text("100%", &font, C_PRIMARY, TextWeight::SemiBold));
        }
        if let WidgetVisual::Crypto {
            has_data: true,
            change_pct,
            ..
        } = visual
        {
            let delta = format!("{:+.1}%", change_pct);
            w += 6.0 + ctx.measure_text(&delta, &font, C_SECONDARY, TextWeight::SemiBold);
        } else if let WidgetVisual::VirtualDesktops { count, .. } = visual {
            w += 6.0 + (*count).clamp(1, 6) as f32 * 6.0;
        } else if compact_secondary(&tile.id, &tile.secondary) {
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
    dc: Option<&ID2D1DeviceContext>,
    r: RectF,
    hovered: bool,
    id: &str,
    primary: &str,
    secondary: &str,
    progress: Option<f32>,
    glyph: Option<GlyphKind>,
    columns: &[WidgetColumn],
    media_active: bool,
    media_playing: bool,
    viz_active: bool,
    visual: &WidgetVisual,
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
    if id == "Media" {
        let tint = st.media_tint.unwrap_or(st.tokens.accent);
        let art_sz = 18.0;
        let art_rect = RectF::new(r.x + C_PAD, cy - art_sz * 0.5, art_sz, art_sz);
        let art_rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(art_rect.x, art_rect.y, art_rect.width, art_rect.height),
            radiusX: 4.5,
            radiusY: 4.5,
        };
        let mut art_drawn = false;
        if let Some((tw, th, ref rgba)) = st.media_thumb_rgba {
            if let Some(ref mut t) = st.target {
                let bmp = t.get_cached_bitmap("dock_media_art").or_else(|| {
                    let bgra = rgba_to_premul_bgra(rgba);
                    t.upload_bgra_bitmap("dock_media_art", tw, th, &bgra)
                });
                if let Some(bmp) = bmp {
                    let _ = dc;
                    let props = D2D1_BITMAP_BRUSH_PROPERTIES {
                        extendModeX: D2D1_EXTEND_MODE_CLAMP,
                        extendModeY: D2D1_EXTEND_MODE_CLAMP,
                        interpolationMode:
                            windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    };
                    if let Ok(bb) = rt.CreateBitmapBrush(&bmp, Some(&props), None) {
                        let scale =
                            (art_sz / tw.max(1) as f32).max(art_sz / th.max(1) as f32);
                        let dx = art_rect.x + (art_sz - tw as f32 * scale) * 0.5;
                        let dy = art_rect.y + (art_sz - th as f32 * scale) * 0.5;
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
            if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(tint.with_alpha(0.22)), None) {
                rt.FillRoundedRectangle(&art_rr, &br);
            }
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(art_rect.x + 3.5, art_rect.y + 3.5, art_sz - 7.0, art_sz - 7.0),
                GlyphKind::Music,
                tint,
            );
        }
        if media_playing {
            if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(st.tokens.success), None) {
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: art_rect.right() - 1.5,
                            y: art_rect.bottom() - 1.5,
                        },
                        radiusX: 2.5,
                        radiusY: 2.5,
                    },
                    &br,
                );
            }
        }
        let text_left = art_rect.right() + 6.0;
        let mut text_right = r.right() - C_PAD;
        if viz_active {
            let viz_x = r.right() - C_PAD - 22.0;
            text_right = viz_x - 4.0;
            if st.viz_live && media_playing && !st.visualizer_bars.is_empty() {
                let n = st.visualizer_bars.len();
                for bi in 0..5 {
                    let src_idx = (bi * n) / 5;
                    let val = st.visualizer_bars.get(src_idx).copied().unwrap_or(0.0).clamp(0.12, 1.0);
                    let bh = (val * 12.0).max(2.5);
                    let bx = viz_x + bi as f32 * 4.5;
                    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(tint), None) {
                        let rr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(bx, cy - bh * 0.5, 2.5, bh),
                            radiusX: 1.2,
                            radiusY: 1.2,
                        };
                        rt.FillRoundedRectangle(&rr, &br);
                    }
                }
            }
        }
        if media_active {
            let btn = compact_media_play_rect(r, viz_active);
            text_right = text_right.min(btn.x - 4.0);
            let btn_hover = st.pointer_pos.is_some_and(|(px, py)| btn.contains(px, py));
            if btn_hover {
                fill_compact_hover(rt, st, btn);
            }
            let gk = if media_playing {
                GlyphKind::Pause
            } else {
                GlyphKind::Play
            };
            let gcol = if media_playing { tint } else { fg };
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(btn.x + (btn.width - 11.0) * 0.5, cy - 5.5, 11.0, 11.0),
                gk,
                gcol,
            );
        }
        if text_right > text_left + 8.0 {
            draw_text(
                &mut st.ctx,
                rt,
                primary,
                RectF::new(text_left, r.y, text_right - text_left, r.height),
                &font,
                C_PRIMARY,
                TextWeight::SemiBold,
                TextAlign::Leading,
                fg,
            );
        }
        return;
    }

    let mut x = r.x + C_PAD;
    if let (WidgetVisual::SunriseSunset { is_daytime, .. }, Some(gk)) = (visual, glyph) {
        let col = if *is_daytime {
            st.tokens.warning
        } else {
            st.tokens.accent
        };
        draw_glyph(
            &st.ctx.d2d_factory,
            rt,
            RectF::new(x, cy - C_LEAD * 0.5, C_LEAD, C_LEAD),
            gk,
            col,
        );
        x += C_LEAD + C_LEAD_GAP;
    } else if let WidgetVisual::Battery {
        pct,
        charging,
        energy_saver,
        ..
    } = visual
    {
        let col = battery_color(&st.tokens, *pct, *charging, *energy_saver);
        draw_battery_gauge(
            &st.ctx.d2d_factory,
            rt,
            RectF::new(x, cy - 5.5, 20.0, 11.0),
            *pct,
            *charging,
            fg,
            col,
        );
        x += 20.0 + C_LEAD_GAP;
    } else if let WidgetVisual::AiLimits {
        peak_pct, peak_code, ..
    } = visual
    {
        let frac = (*peak_pct / 100.0).clamp(0.0, 1.0);
        let col = load_color(&st.tokens, frac, id);
        draw_ring_meter(
            &st.ctx.d2d_factory,
            rt,
            x + C_LEAD * 0.5,
            cy,
            C_LEAD * 0.5 - 0.5,
            1.8,
            frac,
            fg2.with_alpha(0.25),
            col,
        );
        if let Some(code) = peak_code {
            draw_ai_badge(st, rt, &font, code, x + C_LEAD * 0.5, cy, 8.0, 6.5, fg);
        }
        x += C_LEAD + C_LEAD_GAP;
    } else if let WidgetVisual::AiQuota {
        code,
        brand,
        configured,
        ..
    } = visual
    {
        let col = if *configured { *brand } else { fg2 };
        draw_ai_badge(st, rt, &font, code, x + C_LEAD * 0.5, cy, 13.0, 8.5, col);
        x += C_LEAD + C_LEAD_GAP;
    } else if let WidgetVisual::Crypto { sym, .. } = visual {
        let brand = crate::render::svg_icon::BrandIcon::for_crypto(sym);
        draw_glyph_or_brand(
            st,
            rt,
            RectF::new(x, cy - C_LEAD * 0.5, C_LEAD, C_LEAD),
            glyph.unwrap_or(GlyphKind::Chart),
            brand,
            fg,
        );
        x += C_LEAD + C_LEAD_GAP;
    } else if id == "GitHubActivity" {
        draw_glyph_or_brand(
            st,
            rt,
            RectF::new(x, cy - C_LEAD * 0.5, C_LEAD, C_LEAD),
            GlyphKind::Globe,
            Some(crate::render::svg_icon::BrandIcon::GitHub),
            fg,
        );
        x += C_LEAD + C_LEAD_GAP;
    } else if let WidgetVisual::ColorPicker { swatch, .. } = visual {
        let dot_col = swatch.unwrap_or(st.tokens.accent);
        if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(dot_col), None) {
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: x + C_LEAD * 0.5,
                        y: cy,
                    },
                    radiusX: 5.5,
                    radiusY: 5.5,
                },
                &br,
            );
        }
        if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(fg2.with_alpha(0.45)), None) {
            rt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: x + C_LEAD * 0.5,
                        y: cy,
                    },
                    radiusX: 5.5,
                    radiusY: 5.5,
                },
                &br,
                1.0,
                None,
            );
        }
        x += C_LEAD + C_LEAD_GAP;
    } else {
        match (progress, glyph) {
            (Some(frac), _) => {
                let col = match visual {
                    WidgetVisual::Stopwatch {
                        running,
                        elapsed_sec,
                        ..
                    } => stopwatch_ring_color(&st.tokens, *running, *elapsed_sec),
                    WidgetVisual::Countdown {
                        running,
                        finished,
                        remaining_sec,
                        total_sec,
                        remaining_frac,
                        ..
                    } => countdown_ring_color(
                        &st.tokens,
                        *running,
                        *finished,
                        *remaining_sec,
                        *total_sec,
                        *remaining_frac,
                    ),
                    WidgetVisual::Brightness { .. } => st.tokens.warning,
                    _ if id == "BluetoothBattery" => crate::widgets::wireless_ring_color(
                        &st.tokens,
                        (frac * 100.0).round() as u8,
                        false,
                    ),
                    _ => load_color(&st.tokens, frac, id),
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
                let gcol = match visual {
                    WidgetVisual::UsbEject { count, .. } => {
                        if *count > 0 {
                            st.tokens.accent
                        } else {
                            fg2
                        }
                    }
                    WidgetVisual::OnScreenKeyboard { open, .. } if *open => st.tokens.accent,
                    WidgetVisual::Notifications { dnd_on, .. } if *dnd_on => st.tokens.warning,
                    WidgetVisual::Microphone { muted, .. } => {
                        if *muted {
                            st.tokens.danger
                        } else {
                            st.tokens.success
                        }
                    }
                    WidgetVisual::NightLight { enabled, .. } if *enabled => st.tokens.warning,
                    WidgetVisual::DoNotDisturb { enabled, .. } if *enabled => st.tokens.accent,
                    WidgetVisual::PowerToys { awake_on, .. } if *awake_on => st.tokens.success,
                    _ if id == "Weather" => weather_tint(&st.tokens, gk),
                    _ => fg,
                };
                draw_glyph(
                    &st.ctx.d2d_factory,
                    rt,
                    RectF::new(gx, cy - C_LEAD * 0.5, C_LEAD, C_LEAD),
                    gk,
                    gcol,
                );
                x += C_LEAD + C_LEAD_GAP;
            }
            (None, None) => {}
        }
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

    let has_brand_lead = matches!(
        visual,
        WidgetVisual::AiQuota { .. } | WidgetVisual::Crypto { .. } | WidgetVisual::ColorPicker { .. }
    ) || id == "GitHubActivity";
    let p = display_primary(id, primary, glyph.is_some() || has_brand_lead);
    let mut pw = st
        .ctx
        .measure_text(&p, &font, C_PRIMARY, TextWeight::SemiBold);
    if id == "NetSpeed" {
        pw = pw.max(
            st.ctx
                .measure_text("↓ 000.0 MB/s", &font, C_PRIMARY, TextWeight::SemiBold),
        );
    }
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
    if let WidgetVisual::Crypto {
        has_data: true,
        change_pct,
        ..
    } = visual
    {
        if x < right {
            let delta = format!("{:+.1}%", change_pct);
            let dcol = if *change_pct >= 0.0 {
                st.tokens.success
            } else {
                st.tokens.danger
            };
            draw_text(
                &mut st.ctx,
                rt,
                &delta,
                RectF::new(x, r.y, right - x, r.height),
                &font,
                C_SECONDARY,
                TextWeight::SemiBold,
                TextAlign::Leading,
                dcol,
            );
        }
    } else if let WidgetVisual::VirtualDesktops { index, count, .. } = visual {
        let n = (*count).clamp(1, 6);
        for di in 1..=n {
            if x + 4.0 > right {
                break;
            }
            let active = di == *index;
            let rad = if active { 2.4 } else { 1.8 };
            let dcol = if active {
                st.tokens.accent
            } else {
                fg2.with_alpha(0.45)
            };
            if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(dcol), None) {
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: x + 2.5, y: cy },
                        radiusX: rad,
                        radiusY: rad,
                    },
                    &br,
                );
            }
            x += 6.0;
        }
    } else if compact_secondary(id, secondary) && x < right {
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
            .max(ctx.measure_text(&tile.secondary, &font, s_sz, TextWeight::Normal));
        // Snap to 16px steps: most track changes then leave the dock width (and every
        // icon after the tile) exactly where it was.
        let text = ((text / 16.0).ceil() * 16.0).clamp(MEDIA_TEXT_MIN, MEDIA_TEXT_MAX);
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
    } else if tile.id == "SunriseSunset" {
        let pw = ctx.measure_text(&digit_template(&tile.primary), &font, p_sz, TextWeight::SemiBold);
        let sw = ctx.measure_text(&digit_template(&tile.secondary), &font, s_sz, TextWeight::Normal);
        W_PAD * 2.0 + SOLAR_LEAD_W + LEAD_GAP + pw.max(sw).min(200.0)
    } else if tile.id == "Stopwatch"
        || tile.id == "Countdown"
        || tile.id == "VirtualDesktops"
        || tile.id == "Focus"
    {
        let pw = ctx.measure_text(&digit_template(&tile.primary), &font, p_sz, TextWeight::SemiBold);
        let sw = ctx.measure_text(&digit_template(&tile.secondary), &font, s_sz, TextWeight::Normal);
        let body = pw.max(sw).clamp(66.0, 150.0);
        W_PAD + LEAD_SIZE + LEAD_GAP + body + 8.0 + TIMER_BTN * 2.0 + TIMER_BTN_GAP + 6.0
    } else if tile.id == "Todos" {
        let pw = ctx.measure_text(&digit_template(&tile.primary), &font, p_sz, TextWeight::SemiBold);
        let sw = ctx.measure_text(&digit_template(&tile.secondary), &font, s_sz, TextWeight::Normal);
        let body = pw.max(sw).clamp(64.0, 168.0);
        W_PAD * 2.0 + LEAD_SIZE + LEAD_GAP + body
    } else if tile.id == "Crypto" {
        let pw = ctx.measure_text(&digit_template(&tile.primary), &font, p_sz, TextWeight::SemiBold);
        let sw = ctx.measure_text(&digit_template(&tile.secondary), &font, s_sz, TextWeight::Normal);
        let body = pw.max(sw).clamp(68.0, 152.0);
        W_PAD + LEAD_SIZE + LEAD_GAP + body + 48.0
    } else if tile.id == "GitHubActivity" {
        let pw = ctx.measure_text(&digit_template(&tile.primary), &font, p_sz, TextWeight::SemiBold);
        let sw = ctx.measure_text(&digit_template(&tile.secondary), &font, s_sz, TextWeight::Normal);
        let body = pw.max(sw).clamp(64.0, 148.0);
        W_PAD + LEAD_SIZE + LEAD_GAP + body + 34.0
    } else if tile.id == "CustomScript" {
        let pw = ctx.measure_text(&digit_template(&tile.primary), &font, p_sz, TextWeight::SemiBold);
        let sw = ctx.measure_text(&digit_template(&tile.secondary), &font, s_sz, TextWeight::Normal);
        let body = pw.max(sw).clamp(68.0, 156.0);
        W_PAD + LEAD_SIZE + LEAD_GAP + body + 6.0 + AI_BTN + 6.0
    } else if tile.id == "Battery" {
        let pw = ctx.measure_text(&digit_template(&tile.primary), &font, p_sz, TextWeight::SemiBold);
        let sw = ctx.measure_text(&digit_template(&tile.secondary), &font, s_sz, TextWeight::Normal);
        W_PAD * 2.0 + 28.0 + LEAD_GAP + pw.max(sw).min(196.0)
    } else if tile.id == "AiLimits" || tile.id.starts_with("AiUsage") {
        let pw = ctx.measure_text(&digit_template(&tile.primary), &font, p_sz, TextWeight::SemiBold);
        let sw = ctx.measure_text(&digit_template(&tile.secondary), &font, s_sz, TextWeight::Normal);
        let body = pw.max(sw).clamp(68.0, 152.0);
        W_PAD + LEAD_SIZE + LEAD_GAP + body + 6.0 + AI_BTN + 6.0
    } else if tile.id == "Audio" {
        let pw = ctx.measure_text("100%", &font, p_sz, TextWeight::SemiBold);
        let sw = ctx.measure_text(&digit_template(&tile.secondary), &font, s_sz, TextWeight::Normal);
        let body = pw.max(sw).clamp(48.0, 120.0);
        W_PAD + LEAD_SIZE + LEAD_GAP + body + 6.0 + AI_BTN + 6.0
    } else if tile.id == "Microphone" {
        let pw = ctx.measure_text(&tile.primary, &font, p_sz, TextWeight::SemiBold);
        let sw = ctx.measure_text(&tile.secondary, &font, s_sz, TextWeight::Normal);
        W_PAD * 2.0 + LEAD_SIZE + LEAD_GAP + pw.max(sw).clamp(56.0, 130.0)
    } else if tile.id == "NightLight" || tile.id == "DoNotDisturb" {
        let pw = ctx.measure_text(&digit_template(&tile.primary), &font, p_sz, TextWeight::SemiBold);
        let sw = ctx.measure_text(&digit_template(&tile.secondary), &font, s_sz, TextWeight::Normal);
        let body = pw.max(sw).clamp(56.0, 150.0);
        W_PAD * 2.0 + LEAD_SIZE + LEAD_GAP + body
    } else if tile.id == "KeyboardLayout" {
        let lw = ctx.measure_text(&tile.secondary, &font, p_sz, TextWeight::SemiBold);
        let sw = ctx.measure_text("Layout · Scroll", &font, s_sz, TextWeight::Normal);
        let body = lw.max(sw).clamp(52.0, 118.0);
        W_PAD * 2.0 + 32.0 + LEAD_GAP + body
    } else {
        let p = display_primary(&tile.id, &tile.primary, glyph.is_some());
        let mut pw = ctx.measure_text(&digit_template(&p), &font, p_sz, TextWeight::SemiBold);
        if p.ends_with('%') {
            pw = pw.max(ctx.measure_text("100%", &font, p_sz, TextWeight::SemiBold));
        }
        let mut sw = ctx.measure_text(&digit_template(&tile.secondary), &font, s_sz, TextWeight::Normal);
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
        W_PAD * 2.0 + lead + pw.max(sw).min(196.0)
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
unsafe fn draw_two_lines_tinted(
    st: &mut DockState,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    font: &str,
    left: f32,
    card: RectF,
    tw: f32,
    primary: &str,
    secondary: &str,
    fg: ColorRgba,
    fg2: ColorRgba,
) {
    let fs = widget_font_scale(st.settings.size);
    draw_two_lines_sized_colors(
        st,
        rt,
        font,
        left,
        card,
        tw,
        primary,
        secondary,
        TextAlign::Leading,
        PRIMARY_SIZE * fs,
        fg,
        fg2,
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
    draw_two_lines_sized_colors(
        st,
        rt,
        font,
        left,
        card,
        tw,
        primary,
        secondary,
        align,
        primary_size,
        st.tokens.text_primary,
        st.tokens.text_secondary,
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_two_lines_sized_colors(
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
    fg: ColorRgba,
    fg2: ColorRgba,
) {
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
    progress: Option<f32>,
) {
    let font = st.tokens.interface_font.clone();
    // Album colour ties the spectrum, progress and play button to the cover.
    let tint = st.media_tint.unwrap_or(st.tokens.accent);
    let tint_lum = 0.2126 * tint.r + 0.7152 * tint.g + 0.0722 * tint.b;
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
                let col = if hovered { lighten(tint, 0.15) } else { tint };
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
                    // Pale covers get a dark glyph so play/pause stays legible.
                    if tint_lum > 0.62 {
                        ColorRgba::new(0.07, 0.07, 0.09, 1.0)
                    } else {
                        ColorRgba::new(1.0, 1.0, 1.0, 1.0)
                    },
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
        let viz_rect = RectF::new(
            text_right - viz_w,
            card.y + card.height * 0.28,
            viz_w,
            card.height * 0.44,
        );
        if playing && st.viz_live && !st.visualizer_bars.is_empty() {
            draw_visualizer_bars(rt, viz_rect, &st.visualizer_bars, tint.with_alpha(0.9), false);
        } else if !playing {
            // Paused: a calm row of resting bars instead of a hole in the tile.
            let n = st.visualizer_bars.len().clamp(4, 32);
            draw_visualizer_bars(
                rt,
                viz_rect,
                &vec![0.0; n],
                st.tokens.text_secondary.with_alpha(0.35),
                true,
            );
        }
        text_right -= viz_w + 10.0;
    }
    let tw = (text_right - text_left).max(24.0);
    if media_active && !playing {
        // Paused reads as paused: the title steps back a tone.
        draw_two_lines_tinted(
            st,
            rt,
            &font,
            text_left,
            card,
            tw,
            title,
            artist,
            st.tokens.text_primary.with_alpha(0.72),
            st.tokens.text_secondary,
        );
    } else {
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
    if media_active && playing {
        if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(st.tokens.success), None) {
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: art_rect.right() - 2.0,
                        y: art_rect.bottom() - 2.0,
                    },
                    radiusX: 3.0,
                    radiusY: 3.0,
                },
                &br,
            );
        }
    }
    if media_active {
        if let Some(f) = progress {
            let fv = f.clamp(0.0, 1.0);
            let bar_w = (text_right - text_left).max(20.0);
            let by = card.bottom() - 4.0;
            if let Ok(br) = rt.CreateSolidColorBrush(
                &d2d_color(st.tokens.text_secondary.with_alpha(0.18)),
                None,
            ) {
                let tr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(text_left, by, bar_w, 2.0),
                    radiusX: 1.0,
                    radiusY: 1.0,
                };
                rt.FillRoundedRectangle(&tr, &br);
                if fv > 0.005 {
                    br.SetColor(&d2d_color(if playing {
                        tint
                    } else {
                        tint.with_alpha(0.55)
                    }));
                    let fr = D2D1_ROUNDED_RECT {
                        rect: d2d_rect(text_left, by, (bar_w * fv).max(2.0), 2.0),
                        radiusX: 1.0,
                        radiusY: 1.0,
                    };
                    rt.FillRoundedRectangle(&fr, &br);
                }
            }
        }
    }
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
    visual: &WidgetVisual,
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
        if let WidgetVisual::Media {
            active,
            playing,
            progress: mprog,
            ..
        } = visual
        {
            if *active {
                draw_state_dot(
                    rt,
                    card,
                    if *playing {
                        st.tokens.success
                    } else {
                        st.tokens.warning
                    },
                );
            }
            if let Some(f) = mprog {
                let fv = f.clamp(0.0, 1.0);
                let bx = art.x + 3.0;
                let bw = (art.width - 6.0).max(8.0);
                let by = art.bottom() - 4.0;
                if let Ok(br) = rt.CreateSolidColorBrush(
                    &d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.35)),
                    None,
                ) {
                    let tr = D2D1_ROUNDED_RECT {
                        rect: d2d_rect(bx, by, bw, 2.5),
                        radiusX: 1.25,
                        radiusY: 1.25,
                    };
                    rt.FillRoundedRectangle(&tr, &br);
                    if fv > 0.01 {
                        br.SetColor(&d2d_color(st.tokens.accent));
                        let fr = D2D1_ROUNDED_RECT {
                            rect: d2d_rect(bx, by, (bw * fv).max(2.5), 2.5),
                            radiusX: 1.25,
                            radiusY: 1.25,
                        };
                        rt.FillRoundedRectangle(&fr, &br);
                    }
                }
            }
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

    match visual {
        WidgetVisual::SunriseSunset {
            arc_progress,
            is_daytime,
            next_time,
            ..
        } => {
            draw_solar_arc(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(card.x + 4.0, card.y + 4.0, (card.width - 8.0).max(12.0), 22.0),
                *arc_progress,
                *is_daytime,
                fg2,
                st.tokens.warning,
                st.tokens.accent,
                true,
            );
            draw_text(
                &mut st.ctx,
                rt,
                next_time,
                text_rect(card.y + 27.0, 15.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            return;
        }
        WidgetVisual::DayProgress {
            day_frac,
            pct_label,
            left_short,
            ..
        } => {
            let ring_r = 10.5;
            let cy = card.y + 16.0;
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                ring_r,
                2.2,
                *day_frac,
                fg2.with_alpha(0.22),
                st.tokens.accent,
            );
            draw_text(
                &mut st.ctx,
                rt,
                pct_label,
                RectF::new(cx - ring_r, cy - ring_r, ring_r * 2.0, ring_r * 2.0),
                font,
                8.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            draw_text(
                &mut st.ctx,
                rt,
                left_short,
                text_rect(card.y + 29.0, 15.0),
                font,
                9.0,
                TextWeight::Normal,
                TextAlign::Center,
                fg2,
            );
            return;
        }
        WidgetVisual::Stopwatch {
            running,
            elapsed_sec,
            sweep_frac,
            short_time,
            ..
        } => {
            let lead = 22.0;
            let top = card.y + 5.0;
            let cy = top + lead * 0.5;
            let col = stopwatch_ring_color(&st.tokens, *running, *elapsed_sec);
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                if *elapsed_sec > 0 {
                    (*sweep_frac).max(0.03)
                } else {
                    0.0
                },
                fg2.with_alpha(0.22),
                col,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 5.5, cy - 5.5, 11.0, 11.0),
                GlyphKind::Timer,
                fg,
            );
            draw_text(
                &mut st.ctx,
                rt,
                short_time,
                text_rect(top + lead + 2.0, 15.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            return;
        }
        WidgetVisual::Countdown {
            running,
            finished,
            remaining_sec,
            total_sec,
            remaining_frac,
            short_time,
            ..
        } => {
            let lead = 22.0;
            let top = card.y + 5.0;
            let cy = top + lead * 0.5;
            let col = countdown_ring_color(
                &st.tokens,
                *running,
                *finished,
                *remaining_sec,
                *total_sec,
                *remaining_frac,
            );
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                if *finished { 1.0 } else { *remaining_frac },
                fg2.with_alpha(0.22),
                col,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 5.5, cy - 5.5, 11.0, 11.0),
                GlyphKind::Hourglass,
                if *finished { st.tokens.danger } else { fg },
            );
            draw_text(
                &mut st.ctx,
                rt,
                short_time,
                text_rect(top + lead + 2.0, 15.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                if *finished { st.tokens.danger } else { fg },
            );
            return;
        }
        WidgetVisual::TopCpu { pct, .. } => {
            let lead = 22.0;
            let top = card.y + 5.0;
            let cy = top + lead * 0.5;
            let frac = (*pct / 100.0).clamp(0.0, 1.0);
            let col = load_color(&st.tokens, frac, "TopCpu");
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                frac,
                fg2.with_alpha(0.22),
                col,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 5.5, cy - 5.5, 11.0, 11.0),
                GlyphKind::Cpu,
                fg,
            );
            draw_text(
                &mut st.ctx,
                rt,
                &format!("{:.0}%", pct.clamp(0.0, 100.0)),
                text_rect(top + lead + 2.0, 15.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            return;
        }
        WidgetVisual::TopRam {
            frac, compact_val, ..
        } => {
            let lead = 22.0;
            let top = card.y + 5.0;
            let cy = top + lead * 0.5;
            let col = load_color(&st.tokens, *frac, "TopRam");
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                *frac,
                fg2.with_alpha(0.22),
                col,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 5.5, cy - 5.5, 11.0, 11.0),
                GlyphKind::Memory,
                fg,
            );
            draw_text(
                &mut st.ctx,
                rt,
                compact_val,
                text_rect(top + lead + 2.0, 15.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            return;
        }
        WidgetVisual::Brightness { pct, .. } => {
            let lead = 22.0;
            let top = card.y + 5.0;
            let cy = top + lead * 0.5;
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                *pct as f32 / 100.0,
                fg2.with_alpha(0.22),
                st.tokens.warning,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 5.5, cy - 5.5, 11.0, 11.0),
                GlyphKind::Weather,
                fg,
            );
            draw_text(
                &mut st.ctx,
                rt,
                &format!("{pct}%"),
                text_rect(top + lead + 2.0, 15.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            return;
        }
        WidgetVisual::NetSpeed {
            down_compact,
            up_compact,
            down_active,
            up_active,
            ..
        } => {
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 6.5, card.y + 4.0, 13.0, 13.0),
                GlyphKind::Network,
                if *down_active || *up_active {
                    st.tokens.accent
                } else {
                    fg
                },
            );
            draw_text(
                &mut st.ctx,
                rt,
                &format!("↓{down_compact}"),
                text_rect(card.y + 18.0, 13.0),
                font,
                8.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                if *down_active { st.tokens.accent } else { fg },
            );
            draw_text(
                &mut st.ctx,
                rt,
                &format!("↑{up_compact}"),
                text_rect(card.y + 31.0, 13.0),
                font,
                8.5,
                TextWeight::Normal,
                TextAlign::Center,
                if *up_active { st.tokens.success } else { fg2 },
            );
            return;
        }
        WidgetVisual::Battery {
            pct,
            charging,
            energy_saver,
            ..
        } => {
            let col = battery_color(&st.tokens, *pct, *charging, *energy_saver);
            let gw = (card.width - 10.0).clamp(20.0, 26.0);
            draw_battery_gauge(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - gw * 0.5, card.y + 9.0, gw, 12.0),
                *pct,
                *charging,
                fg,
                col,
            );
            let lbl = pct.map(|p| format!("{p}%")).unwrap_or_else(|| "AC".into());
            draw_text(
                &mut st.ctx,
                rt,
                &lbl,
                text_rect(card.y + 26.0, 15.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            return;
        }
        WidgetVisual::Storage {
            used_frac,
            free_compact,
            ..
        } => {
            let lead = 22.0;
            let top = card.y + 5.0;
            let cy = top + lead * 0.5;
            let col = load_color(&st.tokens, *used_frac, "Storage");
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                *used_frac,
                fg2.with_alpha(0.22),
                col,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 5.5, cy - 5.5, 11.0, 11.0),
                GlyphKind::Disk,
                fg,
            );
            draw_text(
                &mut st.ctx,
                rt,
                free_compact,
                text_rect(top + lead + 2.0, 15.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            return;
        }
        WidgetVisual::UsbEject {
            count,
            first_letter,
            ..
        } => {
            let active = *count > 0;
            let col = if active { st.tokens.accent } else { fg2 };
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 7.5, card.y + 7.0, 15.0, 15.0),
                GlyphKind::Eject,
                col,
            );
            let lbl = if *count > 1 {
                format!("{count}")
            } else if active {
                first_letter.clone()
            } else {
                "USB".into()
            };
            draw_text(
                &mut st.ctx,
                rt,
                &lbl,
                text_rect(card.y + 26.0, 15.0),
                font,
                9.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                if active { fg } else { fg2 },
            );
            return;
        }
        WidgetVisual::OnScreenKeyboard { open, .. } => {
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.5, card.y + 7.0, 17.0, 17.0),
                GlyphKind::Keyboard,
                if *open { st.tokens.accent } else { fg },
            );
            draw_text(
                &mut st.ctx,
                rt,
                if *open { "Open" } else { "OSK" },
                text_rect(card.y + 27.0, 14.0),
                font,
                9.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                if *open { st.tokens.accent } else { fg2 },
            );
            return;
        }
        WidgetVisual::Notifications { dnd_on, .. } => {
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.5, card.y + 7.0, 17.0, 17.0),
                GlyphKind::Bell,
                if *dnd_on { st.tokens.warning } else { fg },
            );
            draw_text(
                &mut st.ctx,
                rt,
                if *dnd_on { "DND" } else { "Alerts" },
                text_rect(card.y + 27.0, 14.0),
                font,
                9.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                if *dnd_on { st.tokens.warning } else { fg2 },
            );
            return;
        }
        WidgetVisual::VirtualDesktops { index, count, .. } => {
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 7.5, card.y + 5.0, 15.0, 15.0),
                GlyphKind::TaskView,
                st.tokens.accent,
            );
            draw_text(
                &mut st.ctx,
                rt,
                &format!("{index}/{count}"),
                text_rect(card.y + 22.0, 14.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            draw_desktop_dots(
                rt,
                cx,
                card.y + 40.0,
                *index,
                *count,
                st.tokens.accent,
                fg2,
            );
            return;
        }
        WidgetVisual::PowerMenu { .. } => {
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                GlyphKind::Power,
                fg,
            );
            draw_text(
                &mut st.ctx,
                rt,
                "Power",
                text_rect(card.y + 27.0, 14.0),
                font,
                9.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg2,
            );
            return;
        }
        WidgetVisual::AiLimits {
            peak_pct,
            active_count,
            ..
        } => {
            let lead = 22.0;
            let top = card.y + 5.0;
            let cy = top + lead * 0.5;
            let col = ai_ring_color(
                &st.tokens,
                st.tokens.accent,
                *active_count > 0,
                *peak_pct,
            );
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                if *active_count > 0 {
                    (*peak_pct / 100.0).clamp(0.0, 1.0)
                } else {
                    0.0
                },
                fg2.with_alpha(0.22),
                col,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 5.5, cy - 5.5, 11.0, 11.0),
                GlyphKind::Gauge,
                fg,
            );
            let lbl = if *active_count > 0 {
                format!("{peak_pct:.0}%")
            } else {
                "AI".into()
            };
            draw_text(
                &mut st.ctx,
                rt,
                &lbl,
                text_rect(top + lead + 2.0, 15.0),
                font,
                10.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            return;
        }
        WidgetVisual::AiQuota {
            code,
            brand,
            configured,
            pct,
            ..
        } => {
            let lead = 22.0;
            let top = card.y + 5.0;
            let cy = top + lead * 0.5;
            let col = ai_ring_color(&st.tokens, *brand, *configured, *pct);
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                if *configured {
                    (*pct / 100.0).clamp(0.0, 1.0)
                } else {
                    0.0
                },
                fg2.with_alpha(0.22),
                col,
            );
            draw_ai_badge(
                st,
                rt,
                font,
                code,
                cx,
                cy,
                11.0,
                7.5,
                if *configured { *brand } else { fg2 },
            );
            let lbl = if *configured {
                format!("{pct:.0}%")
            } else {
                "—".into()
            };
            draw_text(
                &mut st.ctx,
                rt,
                &lbl,
                text_rect(top + lead + 2.0, 15.0),
                font,
                10.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                if *configured { fg } else { fg2 },
            );
            return;
        }
        WidgetVisual::Audio {
            volume,
            muted,
            mic_muted,
            ..
        } => {
            let lead = 22.0;
            let top = card.y + 5.0;
            let cy = top + lead * 0.5;
            let col = if *muted {
                st.tokens.danger
            } else {
                st.tokens.accent
            };
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                if *muted { 0.0 } else { *volume },
                fg2.with_alpha(0.22),
                col,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 5.5, cy - 5.5, 11.0, 11.0),
                if *muted {
                    GlyphKind::Muted
                } else {
                    GlyphKind::Speaker
                },
                if *muted { st.tokens.danger } else { fg },
            );
            let lbl = if *muted {
                "Mute".into()
            } else {
                format!("{:.0}%", (volume * 100.0).round())
            };
            draw_text(
                &mut st.ctx,
                rt,
                &lbl,
                text_rect(top + lead + 2.0, 15.0),
                font,
                10.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                if *muted { st.tokens.danger } else { fg },
            );
            if *mic_muted {
                draw_state_dot(rt, card, st.tokens.warning);
            }
            return;
        }
        WidgetVisual::Microphone { muted, .. } => {
            let col = if *muted {
                st.tokens.danger
            } else {
                st.tokens.success
            };
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                if *muted {
                    GlyphKind::MicOff
                } else {
                    GlyphKind::Mic
                },
                col,
            );
            draw_text(
                &mut st.ctx,
                rt,
                if *muted { "Mute" } else { "Live" },
                text_rect(card.y + 27.0, 14.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                col,
            );
            return;
        }
        WidgetVisual::QuickSettings {
            night_light_on,
            dnd_on,
            master_muted,
            ..
        } => {
            let active = *night_light_on || *dnd_on || *master_muted;
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                GlyphKind::Wifi,
                if active { st.tokens.accent } else { fg },
            );
            draw_text(
                &mut st.ctx,
                rt,
                "Quick",
                text_rect(card.y + 27.0, 14.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg2,
            );
            return;
        }
        WidgetVisual::NightLight { enabled, .. } => {
            let col = if *enabled { st.tokens.warning } else { fg2 };
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                if *enabled {
                    GlyphKind::NightLight
                } else {
                    GlyphKind::Weather
                },
                col,
            );
            draw_text(
                &mut st.ctx,
                rt,
                if *enabled { "Night" } else { "Off" },
                text_rect(card.y + 27.0, 14.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                col,
            );
            return;
        }
        WidgetVisual::DoNotDisturb { enabled, .. } => {
            let col = if *enabled { st.tokens.accent } else { fg2 };
            draw_dnd_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                *enabled,
                col,
            );
            draw_text(
                &mut st.ctx,
                rt,
                if *enabled { "DND" } else { "Alerts" },
                text_rect(card.y + 27.0, 14.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                col,
            );
            return;
        }
        WidgetVisual::KeyboardLayout { code, .. } => {
            let kw = (card.width - 10.0).clamp(24.0, 36.0);
            let kx = cx - kw * 0.5;
            let ky = card.y + (card.height - 20.0) * 0.5;
            if let Ok(br) =
                rt.CreateSolidColorBrush(&d2d_color(st.tokens.accent.with_alpha(0.18)), None)
            {
                let rr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(kx, ky, kw, 20.0),
                    radiusX: 4.5,
                    radiusY: 4.5,
                };
                rt.FillRoundedRectangle(&rr, &br);
                br.SetColor(&d2d_color(st.tokens.accent.with_alpha(0.75)));
                rt.DrawRoundedRectangle(&rr, &br, 1.1, None);
            }
            draw_text(
                &mut st.ctx,
                rt,
                code,
                RectF::new(kx, ky, kw, 20.0),
                font,
                9.5,
                TextWeight::Bold,
                TextAlign::Center,
                fg,
            );
            return;
        }
        WidgetVisual::Focus {
            running,
            is_break,
            progress: fprog,
            short_time,
            ..
        } => {
            let lead = 22.0;
            let top = card.y + 5.0;
            let cy = top + lead * 0.5;
            let col = if *is_break {
                st.tokens.success
            } else if *running {
                st.tokens.accent
            } else if *fprog > 0.01 {
                st.tokens.warning
            } else {
                fg2
            };
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                *fprog,
                fg2.with_alpha(0.22),
                col,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 5.0, cy - 5.0, 10.0, 10.0),
                GlyphKind::Focus,
                col,
            );
            draw_text(
                &mut st.ctx,
                rt,
                short_time,
                text_rect(top + lead + 2.0, 15.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            return;
        }
        WidgetVisual::ScreenTime {
            daily_frac,
            compact_total,
            ..
        } => {
            let lead = 22.0;
            let top = card.y + 5.0;
            let cy = top + lead * 0.5;
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                *daily_frac,
                fg2.with_alpha(0.22),
                st.tokens.accent,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 5.0, cy - 5.0, 10.0, 10.0),
                GlyphKind::Clock,
                fg,
            );
            draw_text(
                &mut st.ctx,
                rt,
                compact_total,
                text_rect(top + lead + 2.0, 15.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            return;
        }
        WidgetVisual::Todos { open, total, frac, .. } => {
            let lead = 22.0;
            let top = card.y + 5.0;
            let cy = top + lead * 0.5;
            let all_done = *total > 0 && *open == 0;
            let col = if all_done {
                st.tokens.success
            } else {
                st.tokens.accent
            };
            draw_ring_meter(
                &st.ctx.d2d_factory,
                rt,
                cx,
                cy,
                lead * 0.5 - 1.5,
                2.4,
                *frac,
                fg2.with_alpha(0.22),
                col,
            );
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 5.0, cy - 5.0, 10.0, 10.0),
                GlyphKind::Check,
                col,
            );
            let lbl = if all_done {
                "Done".into()
            } else {
                format!("{open} todo")
            };
            draw_text(
                &mut st.ctx,
                rt,
                &lbl,
                text_rect(top + lead + 2.0, 15.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg,
            );
            return;
        }
        WidgetVisual::Notes { count, .. } => {
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                GlyphKind::Note,
                st.tokens.warning,
            );
            draw_text(
                &mut st.ctx,
                rt,
                &if *count > 0 {
                    format!("{count} notes")
                } else {
                    "Notes".into()
                },
                text_rect(card.y + 27.0, 14.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg2,
            );
            return;
        }
        WidgetVisual::Calendar {
            happening_now,
            soon,
            day_num,
            ..
        } => {
            let bw = 24.0;
            let bh = 24.0;
            let hcol = if *happening_now {
                st.tokens.success
            } else if *soon {
                st.tokens.warning
            } else {
                st.tokens.danger
            };
            draw_calendar_badge(
                st,
                rt,
                font,
                RectF::new(cx - bw * 0.5, card.y + (card.height - bh) * 0.5, bw, bh),
                *day_num,
                hcol,
            );
            return;
        }
        WidgetVisual::RecentFiles { .. } => {
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                GlyphKind::Folder,
                st.tokens.accent,
            );
            draw_text(
                &mut st.ctx,
                rt,
                "Recent",
                text_rect(card.y + 27.0, 14.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg2,
            );
            return;
        }
        WidgetVisual::ActiveWindow {
            monogram,
            is_desktop,
            ..
        } => {
            if *is_desktop {
                draw_glyph(
                    &st.ctx.d2d_factory,
                    rt,
                    RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                    GlyphKind::ShowDesktop,
                    fg2,
                );
            } else {
                draw_text(
                    &mut st.ctx,
                    rt,
                    monogram,
                    card,
                    font,
                    10.5,
                    TextWeight::Bold,
                    TextAlign::Center,
                    st.tokens.accent,
                );
            }
            return;
        }
        WidgetVisual::ClipboardQuick { has_text, .. } => {
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                GlyphKind::Clipboard,
                if *has_text { st.tokens.accent } else { fg2 },
            );
            draw_text(
                &mut st.ctx,
                rt,
                "Clip",
                text_rect(card.y + 27.0, 14.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg2,
            );
            return;
        }
        WidgetVisual::Screenshot { .. } => {
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                GlyphKind::Camera,
                fg,
            );
            draw_text(
                &mut st.ctx,
                rt,
                "Snip",
                text_rect(card.y + 27.0, 14.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg2,
            );
            return;
        }
        WidgetVisual::PowerToys {
            installed,
            awake_on,
            ..
        } => {
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                GlyphKind::Focus,
                if *awake_on {
                    st.tokens.success
                } else if *installed {
                    st.tokens.accent
                } else {
                    fg2
                },
            );
            draw_text(
                &mut st.ctx,
                rt,
                if *awake_on { "Awake" } else { "PT Hub" },
                text_rect(card.y + 27.0, 14.0),
                font,
                9.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                if *awake_on { st.tokens.success } else { fg2 },
            );
            if *awake_on {
                draw_state_dot(rt, card, st.tokens.success);
            }
            return;
        }
        WidgetVisual::Crypto {
            sym,
            price_short,
            change_pct,
            has_data,
            ..
        } => {
            let col = if !has_data {
                st.tokens.warning
            } else if *change_pct >= 0.0 {
                st.tokens.success
            } else {
                st.tokens.danger
            };
            draw_text(
                &mut st.ctx,
                rt,
                sym,
                text_rect(card.y + 6.0, 14.0),
                font,
                9.5,
                TextWeight::Bold,
                TextAlign::Center,
                fg,
            );
            draw_text(
                &mut st.ctx,
                rt,
                price_short,
                text_rect(card.y + 24.0, 14.0),
                font,
                9.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                col,
            );
            return;
        }
        WidgetVisual::Currency {
            from,
            converted_short,
            has_rate,
            ..
        } => {
            draw_text(
                &mut st.ctx,
                rt,
                from,
                text_rect(card.y + 6.0, 14.0),
                font,
                9.5,
                TextWeight::Bold,
                TextAlign::Center,
                st.tokens.accent,
            );
            draw_text(
                &mut st.ctx,
                rt,
                converted_short,
                text_rect(card.y + 24.0, 14.0),
                font,
                9.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                if *has_rate { fg } else { fg2 },
            );
            return;
        }
        WidgetVisual::GitHubActivity {
            connected,
            push_count,
            ..
        } => {
            let col = if *push_count > 0 {
                st.tokens.success
            } else if *connected {
                st.tokens.accent
            } else {
                fg2
            };
            draw_glyph_or_brand(
                st,
                rt,
                RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                GlyphKind::Chart,
                Some(crate::render::svg_icon::BrandIcon::GitHub),
                col,
            );
            draw_text(
                &mut st.ctx,
                rt,
                &if *push_count > 0 {
                    format!("{push_count}P")
                } else {
                    "GH".into()
                },
                text_rect(card.y + 27.0, 14.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                col,
            );
            return;
        }
        WidgetVisual::ColorPicker { swatch, .. } => {
            draw_glyph(
                &st.ctx.d2d_factory,
                rt,
                RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                GlyphKind::Eyedropper,
                swatch.unwrap_or(st.tokens.accent),
            );
            draw_text(
                &mut st.ctx,
                rt,
                "#HEX",
                text_rect(card.y + 27.0, 14.0),
                font,
                9.0,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg2,
            );
            return;
        }
        WidgetVisual::CustomScript {
            accent,
            has_error,
            progress: cprog,
            ..
        } => {
            let col = if *has_error {
                st.tokens.danger
            } else {
                accent.unwrap_or(st.tokens.accent)
            };
            if let Some(f) = cprog {
                let lead = 22.0;
                let cy = card.y + 5.0 + lead * 0.5;
                draw_ring_meter(
                    &st.ctx.d2d_factory,
                    rt,
                    cx,
                    cy,
                    lead * 0.5 - 1.5,
                    2.4,
                    f.clamp(0.0, 1.0),
                    fg2.with_alpha(0.22),
                    col,
                );
                draw_glyph(
                    &st.ctx.d2d_factory,
                    rt,
                    RectF::new(cx - 5.0, cy - 5.0, 10.0, 10.0),
                    GlyphKind::Terminal,
                    col,
                );
            } else {
                draw_glyph(
                    &st.ctx.d2d_factory,
                    rt,
                    RectF::new(cx - 8.0, card.y + 7.0, 16.0, 16.0),
                    GlyphKind::Terminal,
                    col,
                );
            }
            draw_text(
                &mut st.ctx,
                rt,
                "CLI",
                text_rect(card.y + 27.0, 14.0),
                font,
                9.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                fg2,
            );
            return;
        }
        WidgetVisual::Media { .. } | WidgetVisual::SystemStats { .. } | WidgetVisual::BluetoothBattery { .. } | WidgetVisual::None => {}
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
    let tint = crate::render::liquid_glass::dock_glass_tint(dark, amount);
    st.liquid_glass_cache.truncate(pills.len());
    let mut out = Vec::with_capacity(pills.len());
    for (i, pill) in pills.iter().enumerate() {
        let rect = (
            origin.0 + pill.x * s,
            origin.1 + pill.y * s,
            pill.width * s,
            pill.height * s,
        );
        let params = GlassParams {
            rect,
            radius: radius * s,
            refraction,
            dispersion,
            frost,
            specular: 1.0,
            saturation: crate::render::liquid_glass::DOCK_GLASS_SATURATION,
            tint,
            cursor: None,
            // macOS's measured luminance tone keeps glyphs legible (hue kept, no veil).
            adapt: GlassAdapt::dock(dark),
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
