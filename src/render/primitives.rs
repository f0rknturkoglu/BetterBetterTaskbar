use crate::layout::RectF;
use crate::render::engine::{d2d_color, d2d_rect};
use crate::theme::icon_pack::FallbackPlateShape;
use crate::theme::ColorRgba;
use std::f32::consts::PI;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Factory, ID2D1Factory1, ID2D1GeometrySink, ID2D1RenderTarget, ID2D1SolidColorBrush,
    ID2D1StrokeStyle, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND,
    D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphKind {
    Start,
    Search,
    TaskView,
    TrayChevron,
    ShowDesktop,
    RecycleBin,
    RecycleBinFull,
    Play,
    Pause,
    Previous,
    Next,
    Shuffle,
    Repeat,
    Speaker,
    SpeakerLow,
    Muted,
    Wifi,
    Bluetooth,
    Cast,
    Airplane,
    NightLight,
    LockOpen,
    LockClosed,
    Cpu,
    Memory,
    Battery,
    Weather,
    /// Overcast cloud.
    Cloud,
    /// Sun peeking behind a cloud (partly cloudy).
    CloudSun,
    CloudRain,
    CloudSnow,
    CloudBolt,
    Fog,
    Focus,
    Close,
    ChevronUp,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Settings,
    Clock,
    Globe,
    Music,
    Folder,
    Download,
    Document,
    Picture,
    Network,
    Calendar,
    Check,
    Note,
    Power,
    Keyboard,
    Mic,
    MicOff,
    Timer,
    Bell,
    Disk,
    Usb,
    Clipboard,
    Coin,
    Chart,
    Spark,
    /// Command prompt: a window with ">_" (custom scripts).
    Terminal,
    /// Half-dial meter with a needle (usage / quota).
    Gauge,
    /// Painter's palette (themes).
    Palette,
    Pin,
    PinFilled,
    Headphones,
    Earbuds,
    Mouse,
    Gamepad,
    Watch,
    Phone,
    SpeakerDevice,
    Drop,
    Camera,
    Eyedropper,
    Sunrise,
    Hourglass,
    Flag,
    Reset,
    Eject,
    Bolt,
}

/// # Safety
/// `rt` must be a valid Direct2D render target on the active UI thread.
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_glass_surface(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    radius: f32,
    top: ColorRgba,
    bottom: ColorRgba,
    border: ColorRgba,
    border_thickness: f32,
    sheen: Option<ColorRgba>,
) {
    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(rect.x, rect.y, rect.width, rect.height),
        radiusX: radius,
        radiusY: radius,
    };
    let solid = rt
        .CreateSolidColorBrush(&d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.12)), None)
        .ok();

    // 2-pass feathered ambient ground shadow behind main bars/flyouts
    if let Some(ref br) = solid {
        if rect.width > 40.0 && rect.height > 20.0 && (top.a > 0.05 || bottom.a > 0.05) {
            for (expand, y_off, alpha) in [(3.5f32, 3.0f32, 0.055f32), (1.5, 1.5, 0.13)] {
                br.SetColor(&d2d_color(ColorRgba::new(0.0, 0.0, 0.0, alpha)));
                let s_rr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(
                        rect.x - expand,
                        rect.y + y_off - expand * 0.4,
                        rect.width + expand * 2.0,
                        rect.height + expand * 1.4,
                    ),
                    radiusX: radius + expand * 0.6,
                    radiusY: radius + expand * 0.6,
                };
                rt.FillRoundedRectangle(&s_rr, br);
            }
        }
    }

    if top.a > 0.001 || bottom.a > 0.001 {
        let mid = ColorRgba::new(
            (top.r * 0.90 + 0.08).min(1.0),
            (top.g * 0.90 + 0.08).min(1.0),
            (top.b * 0.90 + 0.08).min(1.0),
            top.a,
        );
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: d2d_color(top),
            },
            D2D1_GRADIENT_STOP {
                position: 0.18,
                color: d2d_color(mid),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: d2d_color(bottom),
            },
        ];
        if let Ok(sc) =
            rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: rect.x,
                    y: rect.y,
                },
                endPoint: D2D_POINT_2F {
                    x: rect.x,
                    y: rect.bottom(),
                },
            };
            if let Ok(brush) = rt.CreateLinearGradientBrush(&props, None, &sc) {
                rt.FillRoundedRectangle(&rr, &brush);
            }
        }
    }

    if let Some(ref br) = solid {
        // Soft tapered horizontal top specular sheen (reuses single solid brush)
        if let Some(sh) = sheen {
            if sh.a > 0.01 && rect.width > radius * 2.0 + 4.0 {
                let inset = (radius * 0.55).max(4.0);
                br.SetColor(&d2d_color(sh.with_alpha(sh.a * 0.45)));
                rt.DrawLine(
                    D2D_POINT_2F {
                        x: rect.x + inset,
                        y: rect.y + 1.0,
                    },
                    D2D_POINT_2F {
                        x: rect.right() - inset,
                        y: rect.y + 1.0,
                    },
                    br,
                    1.0,
                    None,
                );
                let inner_span = (rect.width - inset * 2.0) * 0.175;
                br.SetColor(&d2d_color(sh.with_alpha((sh.a * 1.1).min(1.0))));
                rt.DrawLine(
                    D2D_POINT_2F {
                        x: rect.x + inset + inner_span,
                        y: rect.y + 1.0,
                    },
                    D2D_POINT_2F {
                        x: rect.right() - inset - inner_span,
                        y: rect.y + 1.0,
                    },
                    br,
                    1.2,
                    None,
                );
            }
        }

        // Subtle tactile inner bevel rim for liquid-glass depth
        if rect.width > 12.0 && rect.height > 12.0 && (top.a > 0.04 || bottom.a > 0.04) {
            br.SetColor(&d2d_color(ColorRgba::new(1.0, 1.0, 1.0, 0.10)));
            let inner_r = (radius - 1.25).max(1.0);
            let inner_rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(
                    rect.x + 1.25,
                    rect.y + 1.25,
                    rect.width - 2.5,
                    rect.height - 2.5,
                ),
                radiusX: inner_r,
                radiusY: inner_r,
            };
            rt.DrawRoundedRectangle(&inner_rr, br, 0.9, None);
        }

        if border_thickness > 0.05 && border.a > 0.001 {
            br.SetColor(&d2d_color(border));
            rt.DrawRoundedRectangle(&rr, br, border_thickness, None);
        }
    }
}

/// # Safety
/// `rt` must be a valid Direct2D render target on the active UI thread.
pub unsafe fn draw_radial_spotlight(
    rt: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    color: ColorRgba,
) {
    if color.a <= 0.001 || rx <= 1.0 || ry <= 1.0 {
        return;
    }
    let stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: d2d_color(color),
        },
        D2D1_GRADIENT_STOP {
            position: 0.55,
            color: d2d_color(color.with_alpha(color.a * 0.35)),
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: d2d_color(color.with_alpha(0.0)),
        },
    ];
    if let Ok(sc) = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
    {
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: D2D_POINT_2F { x: cx, y: cy },
            gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
            radiusX: rx,
            radiusY: ry,
        };
        if let Ok(br) = rt.CreateRadialGradientBrush(&props, None, &sc) {
            let ell = D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: rx,
                radiusY: ry,
            };
            rt.FillEllipse(&ell, &br);
        }
    }
}

/// # Safety
/// `rt` must be a valid Direct2D render target on the active UI thread.
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_analog_clock(
    rt: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    radius: f32,
    hour: u32,
    minute: u32,
    second: u32,
    ring: ColorRgba,
    hand: ColorRgba,
    accent: ColorRgba,
) {
    let ell = D2D1_ELLIPSE {
        point: D2D_POINT_2F { x: cx, y: cy },
        radiusX: radius,
        radiusY: radius,
    };
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(ring), None) {
        rt.DrawEllipse(&ell, &br, 1.4, None);
    }
    if let Ok(hand_br) = rt.CreateSolidColorBrush(&d2d_color(hand), None) {
        let h_ang = (((hour % 12) as f32 + minute as f32 / 60.0) / 12.0) * 2.0 * PI - PI * 0.5;
        let m_ang = ((minute as f32 + second as f32 / 60.0) / 60.0) * 2.0 * PI - PI * 0.5;
        rt.DrawLine(
            D2D_POINT_2F { x: cx, y: cy },
            D2D_POINT_2F {
                x: cx + h_ang.cos() * (radius * 0.52),
                y: cy + h_ang.sin() * (radius * 0.52),
            },
            &hand_br,
            2.0,
            None,
        );
        rt.DrawLine(
            D2D_POINT_2F { x: cx, y: cy },
            D2D_POINT_2F {
                x: cx + m_ang.cos() * (radius * 0.78),
                y: cy + m_ang.sin() * (radius * 0.78),
            },
            &hand_br,
            1.4,
            None,
        );
    }
    if let Ok(sec_br) = rt.CreateSolidColorBrush(&d2d_color(accent), None) {
        let s_ang = (second as f32 / 60.0) * 2.0 * PI - PI * 0.5;
        rt.DrawLine(
            D2D_POINT_2F { x: cx, y: cy },
            D2D_POINT_2F {
                x: cx + s_ang.cos() * (radius * 0.85),
                y: cy + s_ang.sin() * (radius * 0.85),
            },
            &sec_br,
            1.0,
            None,
        );
        let dot = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: 1.6,
            radiusY: 1.6,
        };
        rt.FillEllipse(&dot, &sec_br);
    }
}

/// # Safety
/// `rt` must be a valid Direct2D render target on the active UI thread.
pub unsafe fn draw_fallback_plate(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    shape: FallbackPlateShape,
    corner_fraction: f32,
    bg: ColorRgba,
) {
    if shape == FallbackPlateShape::None {
        return;
    }
    let Ok(brush) = rt.CreateSolidColorBrush(&d2d_color(bg), None) else {
        return;
    };
    let r = match shape {
        FallbackPlateShape::Circle => rect.width.min(rect.height) * 0.5,
        FallbackPlateShape::Squircle => rect.width.min(rect.height) * 0.28,
        FallbackPlateShape::Rounded | FallbackPlateShape::Leaf | FallbackPlateShape::Petal => {
            rect.width.min(rect.height) * corner_fraction.clamp(0.1, 0.5)
        }
        FallbackPlateShape::None => 0.0,
    };
    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(rect.x, rect.y, rect.width, rect.height),
        radiusX: r,
        radiusY: r,
    };
    rt.FillRoundedRectangle(&rr, &brush);
}

/// # Safety
/// `factory` and `rt` must be valid Direct2D objects on the active UI thread.
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_ring_meter(
    factory: &ID2D1Factory1,
    rt: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    fraction: f32,
    track_color: ColorRgba,
    fill_color: ColorRgba,
) {
    if let Ok(track_brush) = rt.CreateSolidColorBrush(&d2d_color(track_color), None) {
        let ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: radius,
            radiusY: radius,
        };
        rt.DrawEllipse(&ell, &track_brush, thickness, None);
    }

    let frac = fraction.clamp(0.0, 1.0);
    if frac <= 0.01 {
        return;
    }
    let Ok(fill_brush) = rt.CreateSolidColorBrush(&d2d_color(fill_color), None) else {
        return;
    };
    if frac >= 0.995 {
        let ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: radius,
            radiusY: radius,
        };
        rt.DrawEllipse(&ell, &fill_brush, thickness, None);
        return;
    }

    if let Ok(geo) = factory.CreatePathGeometry() {
        if let Ok(sink) = geo.Open() {
            let start_ang = -PI * 0.5;
            let sweep_ang = 2.0 * PI * frac;
            let end_ang = start_ang + sweep_ang;
            let start = D2D_POINT_2F {
                x: cx + radius * start_ang.cos(),
                y: cy + radius * start_ang.sin(),
            };
            let end = D2D_POINT_2F {
                x: cx + radius * end_ang.cos(),
                y: cy + radius * end_ang.sin(),
            };
            sink.BeginFigure(start, D2D1_FIGURE_BEGIN_HOLLOW);
            let seg = D2D1_ARC_SEGMENT {
                point: end,
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if frac > 0.5 {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            };
            sink.AddArc(&seg);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            if sink.Close().is_ok() {
                let stroke = round_stroke_style(factory);
                rt.DrawGeometry(&geo, &fill_brush, thickness, stroke.as_ref());
            }
        }
    }
}

/// # Safety
/// `rt` must be a valid Direct2D render target on the active UI thread.
pub unsafe fn draw_sparkline(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    values: &[f32],
    color: ColorRgba,
) {
    if values.len() < 2 {
        return;
    }
    let Ok(brush) = rt.CreateSolidColorBrush(&d2d_color(color), None) else {
        return;
    };
    let step_x = rect.width / (values.len() - 1) as f32;
    for i in 0..values.len() - 1 {
        let v0 = (values[i] / 100.0).clamp(0.0, 1.0);
        let v1 = (values[i + 1] / 100.0).clamp(0.0, 1.0);
        let p0 = D2D_POINT_2F {
            x: rect.x + i as f32 * step_x,
            y: rect.bottom() - v0 * rect.height,
        };
        let p1 = D2D_POINT_2F {
            x: rect.x + (i + 1) as f32 * step_x,
            y: rect.bottom() - v1 * rect.height,
        };
        rt.DrawLine(p0, p1, &brush, 1.5, None);
    }
}

/// # Safety
/// `rt` must be a valid Direct2D render target on the active UI thread.
pub unsafe fn draw_visualizer_bars(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    bars: &[f32],
    color: ColorRgba,
    show_baseline: bool,
) {
    if bars.is_empty() {
        return;
    }
    // Near-silence renders as a row of specks; draw nothing instead.
    if !show_baseline && bars.iter().all(|&b| b < 0.05) {
        return;
    }
    let Ok(brush) = rt.CreateSolidColorBrush(&d2d_color(color), None) else {
        return;
    };
    let n = bars.len() as f32;
    let gap = 2.0f32;
    let bar_w = ((rect.width - gap * (n - 1.0)) / n).max(2.0);
    for (i, &lvl) in bars.iter().enumerate() {
        let min_h = if show_baseline { 2.5 } else { 0.0 };
        let bh = (lvl.clamp(0.0, 1.0) * rect.height).max(min_h);
        if bh < 1.5 {
            continue;
        }
        let bx = rect.x + i as f32 * (bar_w + gap);
        let by = rect.y + (rect.height - bh) * 0.5;
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(bx, by, bar_w, bh),
            radiusX: bar_w * 0.45,
            radiusY: bar_w * 0.45,
        };
        rt.FillRoundedRectangle(&rr, &brush);
    }
}

/// Fluent-style slider: 4px rounded track, accent fill and a two-tone thumb
/// (`thumb` outer disc with an accent core). The track is inset by the thumb radius
/// so the knob never spills outside `rect`.
///
/// # Safety
/// `rt` must be a valid Direct2D render target on the active UI thread.
pub unsafe fn draw_slider(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    fraction: f32,
    track: ColorRgba,
    fill: ColorRgba,
    thumb: ColorRgba,
) {
    let f = fraction.clamp(0.0, 1.0);
    let cy = rect.y + rect.height * 0.5;
    let kr = (rect.height * 0.5).clamp(6.0, 10.0);
    let x0 = rect.x + kr;
    let w = (rect.width - kr * 2.0).max(1.0);
    let h = 4.0f32;
    let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(track), None) else {
        return;
    };
    let pill = |x: f32, width: f32| D2D1_ROUNDED_RECT {
        rect: d2d_rect(x, cy - h * 0.5, width, h),
        radiusX: h * 0.5,
        radiusY: h * 0.5,
    };
    rt.FillRoundedRectangle(&pill(x0, w), &br);
    br.SetColor(&d2d_color(fill));
    rt.FillRoundedRectangle(&pill(x0, (w * f).max(h)), &br);
    let kx = x0 + w * f;
    // Hairline shadow ring keeps the light thumb visible on light surfaces.
    br.SetColor(&d2d_color(ColorRgba::new(0.0, 0.0, 0.0, 0.14)));
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: kx, y: cy + 0.5 },
            radiusX: kr + 0.8,
            radiusY: kr + 0.8,
        },
        &br,
    );
    br.SetColor(&d2d_color(thumb));
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: kx, y: cy },
            radiusX: kr,
            radiusY: kr,
        },
        &br,
    );
    br.SetColor(&d2d_color(fill));
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: kx, y: cy },
            radiusX: kr * 0.5,
            radiusY: kr * 0.5,
        },
        &br,
    );
}

/// Outer thumb colour for sliders on the current theme.
pub fn slider_thumb_color(is_dark: bool) -> ColorRgba {
    if is_dark {
        ColorRgba::new(0.27, 0.28, 0.31, 1.0)
    } else {
        ColorRgba::new(1.0, 1.0, 1.0, 1.0)
    }
}

/// Fluent toggle switch. On: accent track with a white knob. Off: outlined track with
/// a knob in `knob` colour (pass the secondary text colour). `track_off` fills the
/// off-state track subtly.
///
/// # Safety
/// `rt` must be a valid Direct2D render target on the active UI thread.
pub unsafe fn draw_toggle(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    on: bool,
    accent: ColorRgba,
    track_off: ColorRgba,
    knob: ColorRgba,
) {
    let r = rect.height * 0.5;
    let Ok(b) = rt.CreateSolidColorBrush(&d2d_color(if on { accent } else { track_off }), None)
    else {
        return;
    };
    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(rect.x, rect.y, rect.width, rect.height),
        radiusX: r,
        radiusY: r,
    };
    rt.FillRoundedRectangle(&rr, &b);
    if !on {
        b.SetColor(&d2d_color(knob.with_alpha(0.75)));
        let inner = D2D1_ROUNDED_RECT {
            rect: d2d_rect(
                rect.x + 0.5,
                rect.y + 0.5,
                rect.width - 1.0,
                rect.height - 1.0,
            ),
            radiusX: r - 0.5,
            radiusY: r - 0.5,
        };
        rt.DrawRoundedRectangle(&inner, &b, 1.0, None);
    }
    let kr = rect.height * if on { 0.32 } else { 0.26 };
    let kx = if on { rect.right() - r } else { rect.x + r };
    b.SetColor(&d2d_color(if on {
        ColorRgba::new(1.0, 1.0, 1.0, 1.0)
    } else {
        knob
    }));
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                x: kx,
                y: rect.y + r,
            },
            radiusX: kr,
            radiusY: kr,
        },
        &b,
    );
}

// ---------------------------------------------------------------------------------------
// Vector glyph set
//
// Every glyph is authored on a 24x24 design grid (the same grid Fluent System Icons use)
// and stroked with round caps / round joins so that all icons share one visual language:
// consistent 1.5-unit strokes, softened corners and optical centring.
// ---------------------------------------------------------------------------------------

/// Stroke/fill helper that maps 24-unit design coordinates into the destination rect.
struct Pen<'a> {
    factory: &'a ID2D1Factory1,
    rt: &'a ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    stroke: Option<ID2D1StrokeStyle>,
    k: f32,
    ox: f32,
    oy: f32,
    sw: f32,
}

fn round_stroke_style(factory: &ID2D1Factory1) -> Option<ID2D1StrokeStyle> {
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 10.0,
        dashStyle: D2D1_DASH_STYLE_SOLID,
        dashOffset: 0.0,
    };
    let base: &ID2D1Factory = factory;
    unsafe { base.CreateStrokeStyle(&props, None).ok() }
}

/// Builds path figures in design-grid units.
struct PathBuilder<'a> {
    sink: &'a ID2D1GeometrySink,
    k: f32,
    ox: f32,
    oy: f32,
    open: bool,
}

impl PathBuilder<'_> {
    fn pt(&self, x: f32, y: f32) -> D2D_POINT_2F {
        D2D_POINT_2F {
            x: self.ox + x * self.k,
            y: self.oy + y * self.k,
        }
    }
    fn m(&mut self, x: f32, y: f32, filled: bool) {
        unsafe {
            if self.open {
                self.sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
            self.sink.BeginFigure(
                self.pt(x, y),
                if filled {
                    D2D1_FIGURE_BEGIN_FILLED
                } else {
                    D2D1_FIGURE_BEGIN_HOLLOW
                },
            );
        }
        self.open = true;
    }
    fn l(&mut self, x: f32, y: f32) {
        unsafe { self.sink.AddLine(self.pt(x, y)) }
    }
    fn q(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        unsafe {
            self.sink
                .AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: self.pt(cx, cy),
                    point2: self.pt(x, y),
                })
        }
    }
    /// Circular arc to (x, y) with radius r; `cw` = clockwise on screen.
    fn a(&mut self, x: f32, y: f32, r: f32, cw: bool, large: bool) {
        unsafe {
            self.sink.AddArc(&D2D1_ARC_SEGMENT {
                point: self.pt(x, y),
                size: D2D_SIZE_F {
                    width: r * self.k,
                    height: r * self.k,
                },
                rotationAngle: 0.0,
                sweepDirection: if cw {
                    D2D1_SWEEP_DIRECTION_CLOCKWISE
                } else {
                    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                },
                arcSize: if large {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            })
        }
    }
    fn close(&mut self) {
        if self.open {
            unsafe { self.sink.EndFigure(D2D1_FIGURE_END_CLOSED) };
            self.open = false;
        }
    }
    /// Polyline / polygon with every interior corner rounded by radius `r`.
    fn rounded(&mut self, pts: &[(f32, f32)], r: f32, closed: bool, filled: bool) {
        let n = pts.len();
        if n < 2 {
            return;
        }
        let corner = |i: usize| -> ((f32, f32), (f32, f32)) {
            let p = pts[i];
            let prev = pts[(i + n - 1) % n];
            let next = pts[(i + 1) % n];
            let (dx0, dy0) = (prev.0 - p.0, prev.1 - p.1);
            let (dx1, dy1) = (next.0 - p.0, next.1 - p.1);
            let l0 = (dx0 * dx0 + dy0 * dy0).sqrt().max(0.0001);
            let l1 = (dx1 * dx1 + dy1 * dy1).sqrt().max(0.0001);
            let rr = r.min(l0 * 0.5).min(l1 * 0.5);
            (
                (p.0 + dx0 / l0 * rr, p.1 + dy0 / l0 * rr),
                (p.0 + dx1 / l1 * rr, p.1 + dy1 / l1 * rr),
            )
        };
        if closed {
            let (_, start) = corner(0);
            self.m(start.0, start.1, filled);
            for i in 1..=n {
                let idx = i % n;
                let (a, b) = corner(idx);
                self.l(a.0, a.1);
                self.q(pts[idx].0, pts[idx].1, b.0, b.1);
            }
            self.close();
        } else {
            self.m(pts[0].0, pts[0].1, filled);
            for (i, &(px, py)) in pts.iter().enumerate().take(n - 1).skip(1) {
                let (a, b) = corner(i);
                self.l(a.0, a.1);
                self.q(px, py, b.0, b.1);
            }
            self.l(pts[n - 1].0, pts[n - 1].1);
        }
    }
}

impl<'a> Pen<'a> {
    fn new(
        factory: &'a ID2D1Factory1,
        rt: &'a ID2D1RenderTarget,
        rect: RectF,
        color: ColorRgba,
    ) -> Option<Self> {
        let s = rect.width.min(rect.height);
        let k = s / 24.0;
        let brush = unsafe { rt.CreateSolidColorBrush(&d2d_color(color), None).ok()? };
        Some(Self {
            factory,
            rt,
            brush,
            stroke: round_stroke_style(factory),
            k,
            ox: rect.x + (rect.width - s) * 0.5,
            oy: rect.y + (rect.height - s) * 0.5,
            // 1.5 design units, never thinner than ~1.25px so tiny glyphs stay legible.
            sw: (1.5 * k).clamp(1.25, 2.6),
        })
    }
    fn p(&self, x: f32, y: f32) -> D2D_POINT_2F {
        D2D_POINT_2F {
            x: self.ox + x * self.k,
            y: self.oy + y * self.k,
        }
    }
    fn set_color(&self, c: ColorRgba) {
        unsafe { self.brush.SetColor(&d2d_color(c)) }
    }
    fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.line_w(x0, y0, x1, y1, self.sw);
    }
    fn line_w(&self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32) {
        unsafe {
            self.rt.DrawLine(
                self.p(x0, y0),
                self.p(x1, y1),
                &self.brush,
                w,
                self.stroke.as_ref(),
            )
        }
    }
    fn rrect_raw(&self, x: f32, y: f32, w: f32, h: f32, r: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT {
            rect: d2d_rect(
                self.ox + x * self.k,
                self.oy + y * self.k,
                w * self.k,
                h * self.k,
            ),
            radiusX: r * self.k,
            radiusY: r * self.k,
        }
    }
    fn rrect(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let rr = self.rrect_raw(x, y, w, h, r);
        unsafe {
            self.rt
                .DrawRoundedRectangle(&rr, &self.brush, self.sw, self.stroke.as_ref())
        }
    }
    fn fill_rrect(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let rr = self.rrect_raw(x, y, w, h, r);
        unsafe { self.rt.FillRoundedRectangle(&rr, &self.brush) }
    }
    fn ellipse_raw(&self, cx: f32, cy: f32, rx: f32, ry: f32) -> D2D1_ELLIPSE {
        D2D1_ELLIPSE {
            point: self.p(cx, cy),
            radiusX: rx * self.k,
            radiusY: ry * self.k,
        }
    }
    fn circle(&self, cx: f32, cy: f32, r: f32) {
        self.ellipse(cx, cy, r, r);
    }
    fn ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32) {
        let e = self.ellipse_raw(cx, cy, rx, ry);
        unsafe {
            self.rt
                .DrawEllipse(&e, &self.brush, self.sw, self.stroke.as_ref())
        }
    }
    fn fill_circle(&self, cx: f32, cy: f32, r: f32) {
        let e = self.ellipse_raw(cx, cy, r, r);
        unsafe { self.rt.FillEllipse(&e, &self.brush) }
    }
    /// Builds a path, then fills and/or strokes it.
    fn path(&self, fill: bool, stroke: bool, build: impl FnOnce(&mut PathBuilder)) {
        unsafe {
            let Ok(geo) = self.factory.CreatePathGeometry() else {
                return;
            };
            let Ok(sink) = geo.Open() else {
                return;
            };
            let mut b = PathBuilder {
                sink: &sink,
                k: self.k,
                ox: self.ox,
                oy: self.oy,
                open: false,
            };
            build(&mut b);
            if b.open {
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
            if sink.Close().is_err() {
                return;
            }
            if fill {
                self.rt.FillGeometry(&geo, &self.brush, None);
            }
            if stroke {
                self.rt
                    .DrawGeometry(&geo, &self.brush, self.sw, self.stroke.as_ref());
            }
        }
    }
    fn poly(&self, pts: &[(f32, f32)], r: f32, closed: bool) {
        self.path(false, true, |b| b.rounded(pts, r, closed, false));
    }
    fn fill_poly(&self, pts: &[(f32, f32)], r: f32) {
        self.path(true, false, |b| b.rounded(pts, r, true, true));
    }
    /// Arc on circle (cx, cy, r) from angle a0 to a1 (degrees, 0 = east, clockwise).
    fn arc(&self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) {
        let (s0, c0) = a0.to_radians().sin_cos();
        let (s1, c1) = a1.to_radians().sin_cos();
        let large = (a1 - a0).abs() > 180.0;
        self.path(false, true, |b| {
            b.m(cx + r * c0, cy + r * s0, false);
            b.a(cx + r * c1, cy + r * s1, r, a1 > a0, large);
        });
    }
}

/// Three-lobed cloud outline on the 24-unit glyph grid, shifted by (dx, dy).
fn cloud_outline(pen: &Pen<'_>, dx: f32, dy: f32) {
    pen.path(false, true, |b| {
        b.m(7.0 + dx, 18.0 + dy, false);
        b.a(7.0 + dx, 11.0 + dy, 3.5, true, false);
        b.a(16.5 + dx, 10.0 + dy, 5.0, true, false);
        b.a(16.5 + dx, 18.0 + dy, 4.0, true, false);
        b.close();
    });
}

/// Glyph for a WMO weather code (Open-Meteo): 0 clear, 1-2 partly cloudy,
/// 3 overcast, 45/48 fog, drizzle/rain/showers, snow, thunderstorm.
pub fn weather_glyph(code: i32) -> GlyphKind {
    match code {
        0 | 1 => GlyphKind::Weather,
        2 => GlyphKind::CloudSun,
        3 => GlyphKind::Cloud,
        45 | 48 => GlyphKind::Fog,
        51..=67 | 80..=82 => GlyphKind::CloudRain,
        71..=77 | 85 | 86 => GlyphKind::CloudSnow,
        95..=99 => GlyphKind::CloudBolt,
        _ => GlyphKind::Cloud,
    }
}

/// True for drizzle / rain / shower / thunderstorm codes.
pub fn weather_is_wet(code: i32) -> bool {
    matches!(code, 51..=67 | 80..=82 | 95..=99)
}

pub fn lighten(c: ColorRgba, t: f32) -> ColorRgba {
    ColorRgba::new(
        c.r + (1.0 - c.r) * t,
        c.g + (1.0 - c.g) * t,
        c.b + (1.0 - c.b) * t,
        c.a,
    )
}

/// Draws a vector glyph centred inside `rect` (square area = min(width, height)).
///
/// # Safety
/// `factory` and `rt` must be valid Direct2D objects on the active UI thread.
pub unsafe fn draw_glyph(
    factory: &ID2D1Factory1,
    rt: &ID2D1RenderTarget,
    rect: RectF,
    kind: GlyphKind,
    color: ColorRgba,
) {
    let Some(pen) = Pen::new(factory, rt, rect, color) else {
        return;
    };
    let sw = pen.sw;

    match kind {
        GlyphKind::Start => {
            // Four soft tiles with a vertical luminance gradient.
            let s = rect.width.min(rect.height);
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: d2d_color(lighten(color, 0.12)),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: d2d_color(ColorRgba::new(
                        color.r * 0.82,
                        color.g * 0.82,
                        color.b * 0.82,
                        color.a,
                    )),
                },
            ];
            let oy = rect.y + (rect.height - s) * 0.5;
            let grad = rt
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .ok()
                .and_then(|sc| {
                    rt.CreateLinearGradientBrush(
                        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: D2D_POINT_2F { x: 0.0, y: oy },
                            endPoint: D2D_POINT_2F { x: 0.0, y: oy + s },
                        },
                        None,
                        &sc,
                    )
                    .ok()
                });
            for (x, y) in [(3.0, 3.0), (12.5, 3.0), (3.0, 12.5), (12.5, 12.5)] {
                let rr = pen.rrect_raw(x, y, 8.5, 8.5, 1.6);
                match grad {
                    Some(ref g) => rt.FillRoundedRectangle(&rr, g),
                    None => rt.FillRoundedRectangle(&rr, &pen.brush),
                }
            }
        }
        GlyphKind::Search => {
            pen.circle(10.5, 10.5, 6.5);
            pen.line_w(15.4, 15.4, 20.0, 20.0, sw * 1.2);
        }
        GlyphKind::TaskView => {
            pen.rrect(3.0, 8.5, 13.5, 11.5, 2.4);
            pen.poly(
                &[
                    (7.5, 8.5),
                    (7.5, 4.0),
                    (21.0, 4.0),
                    (21.0, 15.5),
                    (16.5, 15.5),
                ],
                2.4,
                false,
            );
        }
        GlyphKind::TrayChevron | GlyphKind::ChevronUp => {
            pen.poly(&[(6.5, 15.0), (12.0, 9.5), (17.5, 15.0)], 1.0, false);
        }
        GlyphKind::ChevronDown => {
            pen.poly(&[(6.5, 9.5), (12.0, 15.0), (17.5, 9.5)], 1.0, false);
        }
        GlyphKind::ChevronLeft => {
            pen.poly(&[(15.0, 6.5), (9.5, 12.0), (15.0, 17.5)], 1.0, false);
        }
        GlyphKind::ChevronRight => {
            pen.poly(&[(9.0, 6.5), (14.5, 12.0), (9.0, 17.5)], 1.0, false);
        }
        GlyphKind::ShowDesktop => {
            pen.rrect(3.0, 4.5, 18.0, 12.5, 2.4);
            pen.line(12.0, 17.0, 12.0, 20.0);
            pen.line(8.0, 20.0, 16.0, 20.0);
        }
        GlyphKind::RecycleBin | GlyphKind::RecycleBinFull => {
            if kind == GlyphKind::RecycleBinFull {
                pen.set_color(color.with_alpha(0.28));
                pen.fill_poly(&[(6.0, 7.0), (7.2, 19.6), (16.8, 19.6), (18.0, 7.0)], 1.6);
                pen.set_color(color);
            }
            pen.line(4.0, 6.5, 20.0, 6.5);
            pen.poly(
                &[(9.0, 6.5), (9.6, 3.8), (14.4, 3.8), (15.0, 6.5)],
                1.0,
                false,
            );
            pen.poly(
                &[(5.8, 6.5), (7.1, 20.0), (16.9, 20.0), (18.2, 6.5)],
                2.0,
                false,
            );
            pen.line(10.0, 10.5, 10.0, 16.0);
            pen.line(14.0, 10.5, 14.0, 16.0);
        }
        GlyphKind::Play => {
            pen.fill_poly(&[(7.5, 4.5), (19.5, 12.0), (7.5, 19.5)], 2.2);
        }
        GlyphKind::Pause => {
            pen.fill_rrect(6.0, 4.5, 4.4, 15.0, 1.6);
            pen.fill_rrect(13.6, 4.5, 4.4, 15.0, 1.6);
        }
        GlyphKind::Previous => {
            pen.fill_rrect(4.5, 5.0, 3.0, 14.0, 1.4);
            pen.fill_poly(&[(19.5, 5.0), (9.0, 12.0), (19.5, 19.0)], 1.8);
        }
        GlyphKind::Next => {
            pen.fill_rrect(16.5, 5.0, 3.0, 14.0, 1.4);
            pen.fill_poly(&[(4.5, 5.0), (15.0, 12.0), (4.5, 19.0)], 1.8);
        }
        GlyphKind::Shuffle => {
            pen.poly(
                &[(3.0, 7.0), (7.0, 7.0), (15.0, 17.0), (20.0, 17.0)],
                2.0,
                false,
            );
            pen.poly(
                &[(3.0, 17.0), (7.0, 17.0), (15.0, 7.0), (20.0, 7.0)],
                2.0,
                false,
            );
            pen.poly(&[(17.5, 4.5), (20.0, 7.0), (17.5, 9.5)], 0.5, false);
            pen.poly(&[(17.5, 14.5), (20.0, 17.0), (17.5, 19.5)], 0.5, false);
        }
        GlyphKind::Repeat => {
            pen.poly(&[(4.0, 12.5), (4.0, 7.0), (20.0, 7.0)], 3.0, false);
            pen.poly(&[(20.0, 11.5), (20.0, 17.0), (4.0, 17.0)], 3.0, false);
            pen.poly(&[(17.5, 4.5), (20.0, 7.0), (17.5, 9.5)], 0.5, false);
            pen.poly(&[(6.5, 14.5), (4.0, 17.0), (6.5, 19.5)], 0.5, false);
        }
        GlyphKind::Speaker | GlyphKind::SpeakerLow | GlyphKind::Muted => {
            pen.fill_poly(
                &[
                    (3.0, 9.0),
                    (6.8, 9.0),
                    (11.5, 5.0),
                    (11.5, 19.0),
                    (6.8, 15.0),
                    (3.0, 15.0),
                ],
                1.2,
            );
            match kind {
                GlyphKind::Muted => {
                    pen.line(15.5, 9.5, 20.5, 14.5);
                    pen.line(20.5, 9.5, 15.5, 14.5);
                }
                GlyphKind::SpeakerLow => {
                    pen.arc(12.0, 12.0, 4.2, -48.0, 48.0);
                }
                _ => {
                    pen.arc(12.0, 12.0, 4.2, -48.0, 48.0);
                    pen.arc(12.0, 12.0, 8.2, -52.0, 52.0);
                }
            }
        }
        GlyphKind::Wifi => {
            pen.arc(12.0, 19.0, 4.5, -135.0, -45.0);
            pen.arc(12.0, 19.0, 9.0, -135.0, -45.0);
            pen.arc(12.0, 19.0, 13.5, -132.0, -48.0);
            pen.fill_circle(12.0, 19.0, 1.4);
        }
        GlyphKind::Headphones => {
            // Over-ear headphones: headband arc and two cushions.
            pen.path(false, true, |b| {
                b.m(4.5, 15.0, false);
                b.l(4.5, 12.0);
                b.a(19.5, 12.0, 7.5, true, false);
                b.l(19.5, 15.0);
            });
            pen.fill_rrect(3.2, 13.0, 4.6, 7.4, 2.0);
            pen.fill_rrect(16.2, 13.0, 4.6, 7.4, 2.0);
        }
        GlyphKind::Earbuds => {
            // Two earbuds with stems (AirPods-like silhouette).
            for (cx, dir) in [(8.3f32, -1.0f32), (15.7, 1.0)] {
                pen.fill_circle(cx, 8.6, 3.2);
                pen.fill_rrect(cx - 1.2 + dir * 0.9, 8.6, 2.4, 11.4, 1.2);
            }
        }
        GlyphKind::Mouse => {
            pen.rrect(7.0, 3.0, 10.0, 18.0, 5.0);
            pen.line(12.0, 4.0, 12.0, 9.0);
        }
        GlyphKind::Gamepad => {
            pen.path(false, true, |b| {
                b.m(7.5, 7.5, false);
                b.l(16.5, 7.5);
                b.q(20.8, 7.5, 21.3, 12.5);
                b.q(22.0, 18.2, 18.9, 18.4);
                b.q(17.0, 18.5, 15.6, 15.5);
                b.l(8.4, 15.5);
                b.q(7.0, 18.5, 5.1, 18.4);
                b.q(2.0, 18.2, 2.7, 12.5);
                b.q(3.2, 7.5, 7.5, 7.5);
                b.close();
            });
            pen.line(6.0, 11.5, 9.5, 11.5);
            pen.line(7.75, 9.75, 7.75, 13.25);
            pen.fill_circle(15.6, 10.6, 0.95);
            pen.fill_circle(17.6, 12.6, 0.95);
        }
        GlyphKind::Watch => {
            pen.rrect(7.0, 6.5, 10.0, 11.0, 2.6);
            pen.line(9.0, 6.5, 9.6, 3.0);
            pen.line(15.0, 6.5, 14.4, 3.0);
            pen.line(9.0, 17.5, 9.6, 21.0);
            pen.line(15.0, 17.5, 14.4, 21.0);
            pen.line(9.6, 3.0, 14.4, 3.0);
            pen.line(9.6, 21.0, 14.4, 21.0);
        }
        GlyphKind::Phone => {
            pen.rrect(7.0, 2.5, 10.0, 19.0, 2.6);
            pen.line(10.5, 18.5, 13.5, 18.5);
        }
        GlyphKind::SpeakerDevice => {
            // Portable speaker: rounded body with a large driver.
            pen.rrect(6.0, 2.5, 12.0, 19.0, 3.4);
            pen.circle(12.0, 14.0, 3.6);
            pen.fill_circle(12.0, 7.0, 1.2);
        }
        GlyphKind::Bluetooth => {
            pen.poly(
                &[
                    (7.0, 7.5),
                    (16.5, 16.0),
                    (12.0, 20.5),
                    (12.0, 3.5),
                    (16.5, 8.0),
                    (7.0, 16.5),
                ],
                1.0,
                false,
            );
        }
        GlyphKind::NightLight => {
            pen.path(false, true, |b| {
                b.m(14.5, 3.8, false);
                b.a(19.6, 15.6, 8.6, false, true);
                b.a(14.5, 3.8, 8.2, true, false);
            });
        }
        GlyphKind::LockOpen | GlyphKind::LockClosed => {
            pen.fill_rrect(5.0, 10.5, 14.0, 10.5, 2.6);
            let leg_end = if kind == GlyphKind::LockClosed {
                10.5
            } else {
                7.5
            };
            let top = if kind == GlyphKind::LockClosed {
                7.5
            } else {
                6.5
            };
            pen.path(false, true, |b| {
                b.m(8.0, 10.5, false);
                b.l(8.0, top);
                b.a(16.0, top, 4.0, true, false);
                b.l(16.0, leg_end);
            });
        }
        GlyphKind::Cpu => {
            pen.rrect(6.0, 6.0, 12.0, 12.0, 2.4);
            pen.fill_rrect(9.5, 9.5, 5.0, 5.0, 1.0);
            for v in [10.0f32, 14.0] {
                pen.line(v, 3.0, v, 6.0);
                pen.line(v, 18.0, v, 21.0);
                pen.line(3.0, v, 6.0, v);
                pen.line(18.0, v, 21.0, v);
            }
        }
        GlyphKind::Memory => {
            pen.rrect(3.0, 6.5, 18.0, 9.5, 1.8);
            for x in [6.5f32, 10.75, 15.0] {
                pen.fill_rrect(x, 9.0, 2.5, 4.5, 0.6);
            }
            for x in [6.0f32, 9.0, 12.0, 15.0, 18.0] {
                pen.line(x, 16.0, x, 18.5);
            }
        }
        GlyphKind::Battery => {
            pen.rrect(2.5, 7.0, 17.0, 10.0, 2.4);
            pen.fill_rrect(20.6, 10.0, 1.8, 4.0, 0.9);
            pen.fill_rrect(5.0, 9.5, 8.0, 5.0, 1.0);
        }
        GlyphKind::Weather => {
            pen.circle(12.0, 12.0, 4.0);
            for i in 0..8 {
                let (s, c) = (i as f32 * 45.0).to_radians().sin_cos();
                pen.line(
                    12.0 + c * 7.0,
                    12.0 + s * 7.0,
                    12.0 + c * 9.0,
                    12.0 + s * 9.0,
                );
            }
        }
        GlyphKind::Cloud => cloud_outline(&pen, 0.0, 0.5),
        GlyphKind::CloudSun => {
            // Sun up-left, partly hidden by the cloud's top lobe.
            pen.arc(9.0, 9.0, 3.2, 100.0, 350.0);
            for deg in [180.0f32, 225.0, 270.0, 315.0] {
                let (sn, c) = deg.to_radians().sin_cos();
                pen.line(9.0 + c * 5.4, 9.0 + sn * 5.4, 9.0 + c * 7.0, 9.0 + sn * 7.0);
            }
            cloud_outline(&pen, 1.2, 2.2);
        }
        GlyphKind::CloudRain => {
            cloud_outline(&pen, 0.0, -2.5);
            for x in [8.5f32, 12.0, 15.5] {
                pen.line(x, 18.0, x - 1.2, 21.0);
            }
        }
        GlyphKind::CloudSnow => {
            cloud_outline(&pen, 0.0, -2.5);
            for (x, y) in [(8.5f32, 19.2f32), (12.0, 21.0), (15.5, 19.2)] {
                pen.fill_circle(x, y, 1.15);
            }
        }
        GlyphKind::CloudBolt => {
            cloud_outline(&pen, 0.0, -2.5);
            pen.poly(
                &[(13.0, 16.0), (10.6, 19.4), (13.2, 19.4), (11.2, 22.4)],
                0.4,
                false,
            );
        }
        GlyphKind::Fog => {
            pen.line(5.0, 8.0, 17.0, 8.0);
            pen.line(4.0, 12.0, 20.0, 12.0);
            pen.line(7.0, 16.0, 19.0, 16.0);
            pen.line(5.0, 20.0, 14.0, 20.0);
        }
        GlyphKind::Terminal => {
            pen.rrect(3.0, 4.5, 18.0, 15.0, 2.6);
            pen.poly(&[(7.0, 9.5), (10.2, 12.2), (7.0, 14.9)], 0.4, false);
            pen.line(12.2, 15.0, 17.0, 15.0);
        }
        GlyphKind::Gauge => {
            pen.arc(12.0, 15.0, 8.5, 180.0, 360.0);
            for deg in [200.0f32, 240.0, 300.0, 340.0] {
                let (sn, c) = deg.to_radians().sin_cos();
                pen.line(12.0 + c * 6.0, 15.0 + sn * 6.0, 12.0 + c * 7.4, 15.0 + sn * 7.4);
            }
            pen.line(12.0, 15.0, 15.6, 10.2);
            pen.fill_circle(12.0, 15.0, 1.7);
            pen.line(3.5, 18.5, 20.5, 18.5);
        }
        GlyphKind::Palette => {
            pen.path(false, true, |b| {
                b.m(12.0, 3.5, false);
                b.a(20.5, 12.0, 8.5, true, false);
                b.q(20.5, 15.6, 16.8, 15.6);
                b.l(14.8, 15.6);
                b.q(13.0, 15.6, 13.0, 17.4);
                b.q(13.0, 18.6, 13.8, 19.4);
                b.q(14.4, 20.5, 12.0, 20.5);
                b.a(12.0, 3.5, 8.5, true, true);
                b.close();
            });
            pen.fill_circle(8.0, 10.0, 1.35);
            pen.fill_circle(11.6, 7.6, 1.35);
            pen.fill_circle(15.4, 9.2, 1.35);
            pen.fill_circle(7.6, 14.2, 1.35);
        }
        GlyphKind::Focus => {
            pen.circle(12.0, 12.0, 8.5);
            pen.fill_circle(12.0, 12.0, 3.4);
        }
        GlyphKind::Close => {
            pen.line(6.5, 6.5, 17.5, 17.5);
            pen.line(17.5, 6.5, 6.5, 17.5);
        }
        GlyphKind::Settings => {
            let mut pts = Vec::with_capacity(16);
            for i in 0..16 {
                let r = if (i / 2) % 2 == 0 { 9.0 } else { 7.0 };
                let (s, c) = (i as f32 * 22.5 - 11.25).to_radians().sin_cos();
                pts.push((12.0 + c * r, 12.0 + s * r));
            }
            pen.poly(&pts, 0.8, true);
            pen.circle(12.0, 12.0, 3.0);
        }
        GlyphKind::Clock => {
            pen.circle(12.0, 12.0, 8.5);
            pen.poly(&[(12.0, 7.5), (12.0, 12.0), (15.0, 14.0)], 0.5, false);
        }
        GlyphKind::Globe => {
            pen.circle(12.0, 12.0, 8.5);
            pen.ellipse(12.0, 12.0, 3.6, 8.5);
            pen.line(3.5, 12.0, 20.5, 12.0);
        }
        GlyphKind::Music => {
            pen.fill_circle(7.8, 17.4, 2.7);
            pen.fill_circle(17.2, 15.4, 2.7);
            pen.poly(
                &[(10.4, 17.4), (10.4, 6.2), (19.8, 4.2), (19.8, 15.4)],
                1.0,
                false,
            );
        }
        GlyphKind::Folder => {
            pen.poly(
                &[
                    (2.5, 5.0),
                    (9.0, 5.0),
                    (11.0, 7.5),
                    (21.5, 7.5),
                    (21.5, 19.0),
                    (2.5, 19.0),
                ],
                2.0,
                true,
            );
        }
        GlyphKind::Download => {
            pen.line(12.0, 4.0, 12.0, 15.0);
            pen.poly(&[(7.5, 10.5), (12.0, 15.0), (16.5, 10.5)], 0.6, false);
            pen.line(5.5, 19.5, 18.5, 19.5);
        }
        GlyphKind::Document => {
            pen.poly(
                &[
                    (6.0, 3.0),
                    (13.5, 3.0),
                    (19.0, 8.5),
                    (19.0, 21.0),
                    (6.0, 21.0),
                ],
                2.0,
                true,
            );
            pen.line(9.5, 13.0, 15.5, 13.0);
            pen.line(9.5, 16.5, 15.5, 16.5);
        }
        GlyphKind::Picture => {
            pen.rrect(3.5, 5.0, 17.0, 14.0, 2.6);
            pen.fill_circle(9.0, 10.0, 1.7);
            pen.poly(
                &[
                    (4.0, 17.5),
                    (9.5, 13.0),
                    (13.0, 16.0),
                    (15.8, 13.8),
                    (20.0, 17.5),
                ],
                1.0,
                false,
            );
        }
        GlyphKind::Network => {
            pen.line(8.0, 19.0, 8.0, 5.0);
            pen.poly(&[(4.5, 8.5), (8.0, 5.0), (11.5, 8.5)], 0.5, false);
            pen.line(16.0, 5.0, 16.0, 19.0);
            pen.poly(&[(12.5, 15.5), (16.0, 19.0), (19.5, 15.5)], 0.5, false);
        }
        GlyphKind::Calendar => {
            pen.rrect(3.5, 5.0, 17.0, 15.5, 2.6);
            pen.line(3.5, 10.0, 20.5, 10.0);
            pen.line(8.5, 3.0, 8.5, 6.5);
            pen.line(15.5, 3.0, 15.5, 6.5);
        }
        GlyphKind::Check => {
            pen.rrect(3.5, 3.5, 17.0, 17.0, 4.0);
            pen.poly(&[(8.0, 12.3), (11.0, 15.2), (16.5, 9.0)], 0.6, false);
        }
        GlyphKind::Note => {
            pen.poly(
                &[
                    (4.5, 4.0),
                    (19.5, 4.0),
                    (19.5, 14.5),
                    (14.0, 20.0),
                    (4.5, 20.0),
                ],
                2.0,
                true,
            );
            pen.line(8.0, 9.0, 16.0, 9.0);
            pen.line(8.0, 12.5, 13.0, 12.5);
        }
        GlyphKind::Power => {
            pen.arc(12.0, 13.0, 7.8, -58.0, 238.0);
            pen.line(12.0, 3.5, 12.0, 11.5);
        }
        GlyphKind::Keyboard => {
            pen.rrect(2.5, 6.0, 19.0, 12.0, 2.4);
            for x in [6.5f32, 10.0, 13.5, 17.0] {
                pen.fill_circle(x, 10.0, 0.95);
            }
            pen.line(8.0, 14.5, 16.0, 14.5);
        }
        GlyphKind::Mic | GlyphKind::MicOff => {
            pen.rrect(9.0, 3.0, 6.0, 11.0, 3.0);
            pen.arc(12.0, 10.5, 6.5, 0.0, 180.0);
            pen.line(12.0, 17.0, 12.0, 20.5);
            if kind == GlyphKind::MicOff {
                pen.line(4.0, 4.0, 20.0, 20.0);
            }
        }
        GlyphKind::Timer => {
            pen.circle(12.0, 13.5, 7.5);
            pen.line(12.0, 13.5, 12.0, 9.5);
            pen.line(9.5, 2.8, 14.5, 2.8);
            pen.line(18.0, 7.0, 19.3, 5.7);
        }
        GlyphKind::Bell => {
            pen.path(false, true, |b| {
                b.m(4.5, 17.0, false);
                b.l(6.5, 14.5);
                b.l(6.5, 10.0);
                b.a(17.5, 10.0, 5.5, true, false);
                b.l(17.5, 14.5);
                b.l(19.5, 17.0);
                b.close();
            });
            pen.line(10.0, 20.2, 14.0, 20.2);
        }
        GlyphKind::Disk => {
            pen.rrect(3.0, 6.0, 18.0, 12.0, 2.6);
            pen.line(6.5, 14.0, 11.0, 14.0);
            pen.fill_circle(16.5, 14.0, 1.2);
        }
        GlyphKind::Usb => {
            pen.poly(&[(5.5, 13.5), (12.0, 6.0), (18.5, 13.5)], 1.2, true);
            pen.line(5.5, 18.0, 18.5, 18.0);
        }
        GlyphKind::Clipboard => {
            pen.rrect(5.0, 4.5, 14.0, 17.0, 2.6);
            pen.fill_rrect(8.5, 2.6, 7.0, 4.0, 1.4);
        }
        GlyphKind::Coin => {
            pen.circle(12.0, 12.0, 8.5);
            pen.circle(12.0, 12.0, 4.5);
        }
        GlyphKind::Chart => {
            pen.poly(
                &[(3.5, 17.0), (9.0, 11.0), (13.0, 14.5), (20.5, 6.5)],
                1.6,
                false,
            );
            pen.line(3.5, 20.5, 20.5, 20.5);
        }
        GlyphKind::Drop => {
            pen.path(true, false, |b| {
                b.m(12.0, 3.0, true);
                b.l(17.3, 11.6);
                b.a(6.7, 11.6, 6.0, true, true);
                b.close();
            });
        }
        GlyphKind::Pin | GlyphKind::PinFilled => {
            let body = [
                (9.0, 3.5),
                (15.0, 3.5),
                (14.2, 9.5),
                (17.5, 13.5),
                (6.5, 13.5),
                (9.8, 9.5),
            ];
            if kind == GlyphKind::PinFilled {
                pen.fill_poly(&body, 1.0);
            } else {
                pen.poly(&body, 1.0, true);
            }
            pen.line(12.0, 13.5, 12.0, 20.5);
        }
        GlyphKind::Spark => {
            pen.fill_poly(
                &[
                    (12.0, 2.5),
                    (14.2, 9.8),
                    (21.5, 12.0),
                    (14.2, 14.2),
                    (12.0, 21.5),
                    (9.8, 14.2),
                    (2.5, 12.0),
                    (9.8, 9.8),
                ],
                0.8,
            );
        }
        GlyphKind::Cast => {
            pen.rrect(3.0, 4.5, 18.0, 14.0, 2.2);
            pen.fill_circle(5.5, 17.5, 1.2);
            pen.arc(5.5, 17.5, 4.2, -90.0, 0.0);
            pen.arc(5.5, 17.5, 7.2, -90.0, 0.0);
        }
        GlyphKind::Airplane => {
            // Top-down airliner: fuselage, swept wings, tail fins (it read as a
            // plus sign before).
            pen.path(false, true, |b| {
                b.m(12.0, 2.8, false);
                b.q(13.4, 3.6, 13.4, 6.5);
                b.l(13.4, 9.6);
                b.l(20.5, 13.6);
                b.l(20.5, 15.2);
                b.l(13.4, 13.2);
                b.l(13.4, 17.6);
                b.l(15.8, 19.4);
                b.l(15.8, 20.8);
                b.l(12.0, 19.8);
                b.l(8.2, 20.8);
                b.l(8.2, 19.4);
                b.l(10.6, 17.6);
                b.l(10.6, 13.2);
                b.l(3.5, 15.2);
                b.l(3.5, 13.6);
                b.l(10.6, 9.6);
                b.l(10.6, 6.5);
                b.q(10.6, 3.6, 12.0, 2.8);
                b.close();
            });
        }
        GlyphKind::Camera => {
            pen.rrect(3.0, 6.5, 18.0, 13.0, 2.5);
            pen.line(8.5, 6.5, 10.0, 4.0);
            pen.line(10.0, 4.0, 14.0, 4.0);
            pen.line(14.0, 4.0, 15.5, 6.5);
            pen.circle(12.0, 13.0, 3.5);
        }
        GlyphKind::Eyedropper => {
            pen.line(14.5, 4.5, 19.5, 9.5);
            pen.line(13.0, 6.0, 18.0, 11.0);
            pen.line(14.5, 7.5, 6.0, 16.0);
            pen.line(6.0, 16.0, 4.0, 20.0);
            pen.line(4.0, 20.0, 8.0, 18.0);
            pen.line(8.0, 18.0, 16.5, 9.5);
        }
        GlyphKind::Sunrise => {
            pen.line(3.5, 17.2, 20.5, 17.2);
            pen.arc(12.0, 17.2, 4.6, 180.0, 360.0);
            pen.line(12.0, 6.2, 12.0, 9.4);
            pen.line(6.2, 11.4, 8.0, 13.2);
            pen.line(17.8, 11.4, 16.0, 13.2);
            pen.line(7.5, 20.2, 16.5, 20.2);
        }
        GlyphKind::Hourglass => {
            pen.line(6.5, 3.8, 17.5, 3.8);
            pen.line(6.5, 20.2, 17.5, 20.2);
            pen.poly(
                &[
                    (7.8, 4.2),
                    (16.2, 4.2),
                    (12.6, 11.8),
                    (16.2, 19.8),
                    (7.8, 19.8),
                    (11.4, 11.8),
                ],
                0.7,
                true,
            );
            pen.set_color(color.with_alpha(0.42));
            pen.fill_poly(&[(9.3, 19.2), (12.0, 15.2), (14.7, 19.2)], 0.4);
        }
        GlyphKind::Flag => {
            pen.line(6.5, 4.0, 6.5, 20.5);
            pen.poly(
                &[
                    (6.5, 4.6),
                    (18.5, 4.6),
                    (15.6, 8.8),
                    (18.5, 13.0),
                    (6.5, 13.0),
                ],
                0.9,
                true,
            );
        }
        GlyphKind::Reset => {
            pen.arc(12.0, 12.5, 6.6, 55.0, 320.0);
            pen.poly(&[(17.3, 4.9), (17.4, 8.6), (13.6, 8.6)], 0.5, false);
        }
        GlyphKind::Eject => {
            pen.fill_poly(&[(12.0, 5.0), (19.0, 13.5), (5.0, 13.5)], 1.0);
            pen.fill_rrect(5.0, 16.5, 14.0, 2.8, 1.2);
        }
        GlyphKind::Bolt => {
            pen.fill_poly(
                &[
                    (13.5, 2.5),
                    (6.5, 13.0),
                    (11.5, 13.0),
                    (10.5, 21.5),
                    (17.5, 11.0),
                    (12.5, 11.0),
                ],
                0.6,
            );
        }
    }
}

/// Draws a sleek horizontal battery gauge with terminal nub, proportional fill, and
/// optional charging lightning bolt or AC plug indicator.
///
/// # Safety
/// `factory` and `rt` must be valid Direct2D objects on the active UI thread.
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_battery_gauge(
    factory: &ID2D1Factory1,
    rt: &ID2D1RenderTarget,
    rect: RectF,
    percent: Option<u8>,
    charging: bool,
    frame_color: ColorRgba,
    fill_color: ColorRgba,
) {
    if rect.width < 14.0 || rect.height < 8.0 {
        return;
    }
    let nub_w = (rect.width * 0.11).clamp(2.0, 3.5);
    let body_w = (rect.width - nub_w - 1.5).max(10.0);
    let body_h = rect.height;
    let r = (body_h * 0.28).clamp(2.5, 5.0);
    let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(frame_color.with_alpha(0.55)), None) else {
        return;
    };
    let body_rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(rect.x, rect.y, body_w, body_h),
        radiusX: r,
        radiusY: r,
    };
    rt.DrawRoundedRectangle(&body_rr, &br, 1.35, None);

    // Positive terminal nub on the right.
    let nub_h = (body_h * 0.42).clamp(4.0, 8.0);
    let nub_rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(
            rect.x + body_w + 1.0,
            rect.y + (body_h - nub_h) * 0.5,
            nub_w,
            nub_h,
        ),
        radiusX: 1.0,
        radiusY: 1.0,
    };
    rt.FillRoundedRectangle(&nub_rr, &br);

    // Inner fill bar.
    let pad = 2.4;
    let inner_w = (body_w - pad * 2.0).max(2.0);
    let inner_h = (body_h - pad * 2.0).max(2.0);
    let frac = percent
        .map(|p| (p as f32 / 100.0).clamp(0.0, 1.0))
        .unwrap_or(1.0);
    let fill_w = (inner_w * frac).max(if frac > 0.01 { 3.0 } else { 0.0 });
    if fill_w > 0.5 {
        br.SetColor(&d2d_color(fill_color.with_alpha(if percent.is_none() {
            0.35
        } else {
            0.92
        })));
        let inner_rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(rect.x + pad, rect.y + pad, fill_w, inner_h),
            radiusX: (r - 1.2).max(1.2),
            radiusY: (r - 1.2).max(1.2),
        };
        rt.FillRoundedRectangle(&inner_rr, &br);
    }

    if charging {
        let gs = (body_h * 0.72).clamp(8.0, 14.0);
        let bolt_r = RectF::new(
            rect.x + (body_w - gs) * 0.5,
            rect.y + (body_h - gs) * 0.5,
            gs,
            gs,
        );
        draw_glyph(
            factory,
            rt,
            bolt_r,
            GlyphKind::Bolt,
            // The bolt sits mid-body: over the fill it is white, over the empty
            // part it takes the frame colour (white on a light theme vanished).
            if frac >= 0.62 {
                ColorRgba::new(1.0, 1.0, 1.0, 0.96)
            } else {
                frame_color.with_alpha(0.92)
            },
        );
    }
}

/// Draws a solar trajectory arc above a horizon line with a live glowing sun/moon orb.
///
/// # Safety
/// `factory` and `rt` must be valid Direct2D objects on the active UI thread.
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_solar_arc(
    factory: &ID2D1Factory1,
    rt: &ID2D1RenderTarget,
    rect: RectF,
    arc_progress: f32,
    is_daytime: bool,
    horizon_color: ColorRgba,
    day_color: ColorRgba,
    night_color: ColorRgba,
    show_fill: bool,
) {
    if rect.width < 12.0 || rect.height < 10.0 {
        return;
    }
    let hy = rect.y + rect.height * 0.78;
    let cx = rect.x + rect.width * 0.5;
    let rx = (rect.width * 0.5 - 4.0).max(4.0);
    let ry = (hy - rect.y - 4.0).max(4.0);
    let p = arc_progress.clamp(0.0, 1.0);
    let active_col = if is_daytime { day_color } else { night_color };
    let stroke = round_stroke_style(factory);
    let stroke_w = (rect.height * 0.06).clamp(1.6, 2.6);

    let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(horizon_color.with_alpha(0.38)), None)
    else {
        return;
    };

    // Soft translucent dome tint under the solar arch.
    if show_fill {
        if let Ok(geo) = factory.CreatePathGeometry() {
            if let Ok(sink) = geo.Open() {
                sink.BeginFigure(
                    D2D_POINT_2F { x: cx - rx, y: hy },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F { x: cx + rx, y: hy },
                    size: D2D_SIZE_F {
                        width: rx,
                        height: ry,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    let fill_alpha = if is_daytime { 0.14 } else { 0.10 };
                    br.SetColor(&d2d_color(active_col.with_alpha(fill_alpha)));
                    rt.FillGeometry(&geo, &br, None);
                }
            }
        }
    }

    // Horizon baseline.
    br.SetColor(&d2d_color(horizon_color.with_alpha(0.45)));
    rt.DrawLine(
        D2D_POINT_2F {
            x: rect.x + 2.0,
            y: hy,
        },
        D2D_POINT_2F {
            x: rect.right() - 2.0,
            y: hy,
        },
        &br,
        1.1,
        stroke.as_ref(),
    );

    // Full background arch track.
    if let Ok(geo) = factory.CreatePathGeometry() {
        if let Ok(sink) = geo.Open() {
            sink.BeginFigure(
                D2D_POINT_2F { x: cx - rx, y: hy },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F { x: cx + rx, y: hy },
                size: D2D_SIZE_F {
                    width: rx,
                    height: ry,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            if sink.Close().is_ok() {
                br.SetColor(&d2d_color(horizon_color.with_alpha(0.32)));
                rt.DrawGeometry(&geo, &br, stroke_w, stroke.as_ref());
            }
        }
    }

    // Progressed arch portion up to the sun/moon position.
    let angle = PI * (1.0 - p);
    let sun_x = cx + rx * angle.cos();
    let sun_y = hy - ry * angle.sin();
    if p > 0.01 {
        if let Ok(geo) = factory.CreatePathGeometry() {
            if let Ok(sink) = geo.Open() {
                sink.BeginFigure(
                    D2D_POINT_2F { x: cx - rx, y: hy },
                    D2D1_FIGURE_BEGIN_HOLLOW,
                );
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F { x: sun_x, y: sun_y },
                    size: D2D_SIZE_F {
                        width: rx,
                        height: ry,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                if sink.Close().is_ok() {
                    br.SetColor(&d2d_color(active_col));
                    rt.DrawGeometry(&geo, &br, stroke_w, stroke.as_ref());
                }
            }
        }
    }

    // Sunrise / sunset horizon anchor dots.
    br.SetColor(&d2d_color(horizon_color.with_alpha(0.65)));
    for ax in [cx - rx, cx + rx] {
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: ax, y: hy },
                radiusX: 1.5,
                radiusY: 1.5,
            },
            &br,
        );
    }

    // Live Sun / Moon orb with soft halo.
    let halo_r = (rect.height * 0.16).clamp(3.8, 7.5);
    let core_r = (rect.height * 0.095).clamp(2.2, 4.2);
    br.SetColor(&d2d_color(active_col.with_alpha(0.28)));
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: sun_x, y: sun_y },
            radiusX: halo_r,
            radiusY: halo_r,
        },
        &br,
    );
    br.SetColor(&d2d_color(active_col));
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: sun_x, y: sun_y },
            radiusX: core_r,
            radiusY: core_r,
        },
        &br,
    );
}

/// Fallback folder tile used when the shell cannot provide a folder icon.
///
/// # Safety
/// `factory` and `rt` must be a valid Direct2D objects on the active UI thread.
pub unsafe fn draw_folder_tile(
    factory: &ID2D1Factory1,
    rt: &ID2D1RenderTarget,
    rect: RectF,
    base: ColorRgba,
    overlay: Option<GlyphKind>,
) {
    let Some(pen) = Pen::new(factory, rt, rect, base) else {
        return;
    };
    pen.set_color(ColorRgba::new(
        base.r * 0.78,
        base.g * 0.78,
        base.b * 0.78,
        1.0,
    ));
    pen.fill_poly(
        &[
            (2.0, 4.5),
            (9.2, 4.5),
            (11.4, 7.0),
            (22.0, 7.0),
            (22.0, 19.5),
            (2.0, 19.5),
        ],
        1.8,
    );
    pen.set_color(lighten(base, 0.18));
    pen.fill_rrect(2.0, 9.0, 20.0, 11.0, 2.0);
    if let Some(g) = overlay {
        let s = rect.width.min(rect.height);
        let gs = s * 0.36;
        let cx = rect.x + rect.width * 0.5;
        let cy = pen.oy + 14.5 * pen.k;
        draw_glyph(
            factory,
            rt,
            RectF::new(cx - gs * 0.5, cy - gs * 0.5, gs, gs),
            g,
            ColorRgba::new(1.0, 1.0, 1.0, 0.95),
        );
    }
}

// ---------------------------------------------------------------------------------------
// Flyout chrome
// ---------------------------------------------------------------------------------------

/// Corner radius (in physical pixels) that DWM uses for `DWMWCP_ROUND` windows: 8 epx
/// scaled by the window's DPI. Flyout surfaces must use exactly this radius, otherwise
/// the DWM backdrop peeks out around our own rounded shape as a ghost frame.
pub fn dwm_round_radius(hwnd: windows::Win32::Foundation::HWND) -> f32 {
    let dpi = crate::platform::monitors::dpi_override()
        .unwrap_or_else(|| unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) });
    let dpi = if dpi == 0 { 96 } else { dpi };
    8.0 * dpi as f32 / 96.0
}

/// Full-bleed flyout surface that lines up 1:1 with the DWM rounded window clip.
/// No painted drop shadow (DWM already shadows rounded popups); a gradient tint over
/// the system backdrop, a soft top sheen and a hairline rim drawn just inside the edge.
///
/// # Safety
/// `rt` must be a valid Direct2D render target on the active UI thread.
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_flyout_surface(
    rt: &ID2D1RenderTarget,
    width: f32,
    height: f32,
    top: ColorRgba,
    bottom: ColorRgba,
    border: ColorRgba,
    border_thickness: f32,
    sheen: Option<ColorRgba>,
) {
    let radius = windows::core::Interface::cast::<windows::Win32::Graphics::Direct2D::ID2D1HwndRenderTarget>(rt)
        .ok()
        .map(|h| dwm_round_radius(h.GetHwnd()))
        .unwrap_or(10.0);
    let base = rt;
    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(0.0, 0.0, width, height),
        radiusX: radius,
        radiusY: radius,
    };
    if top.a > 0.001 || bottom.a > 0.001 {
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: d2d_color(top),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: d2d_color(bottom),
            },
        ];
        if let Ok(sc) =
            base.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: 0.0, y: 0.0 },
                endPoint: D2D_POINT_2F { x: 0.0, y: height },
            };
            if let Ok(brush) = base.CreateLinearGradientBrush(&props, None, &sc) {
                base.FillRoundedRectangle(&rr, &brush);
            }
        }
    }
    let Ok(br) = base.CreateSolidColorBrush(&d2d_color(border), None) else {
        return;
    };
    if let Some(sh) = sheen {
        if sh.a > 0.01 && width > radius * 2.0 + 8.0 {
            br.SetColor(&d2d_color(sh.with_alpha(0.7)));
            base.DrawLine(
                D2D_POINT_2F { x: radius, y: 1.0 },
                D2D_POINT_2F {
                    x: width - radius,
                    y: 1.0,
                },
                &br,
                1.0,
                None,
            );
        }
    }
    let t = border_thickness.clamp(0.0, 2.0);
    if t > 0.05 && border.a > 0.001 {
        br.SetColor(&d2d_color(border));
        let inner = D2D1_ROUNDED_RECT {
            rect: d2d_rect(t * 0.5, t * 0.5, width - t, height - t),
            radiusX: (radius - t * 0.5).max(0.0),
            radiusY: (radius - t * 0.5).max(0.0),
        };
        base.DrawRoundedRectangle(&inner, &br, t, None);
    }
}

/// Soft circular hover / pressed background behind an icon button.
///
/// # Safety
/// `rt` must be a valid Direct2D render target on the active UI thread.
pub unsafe fn draw_button_bg(rt: &ID2D1RenderTarget, rect: RectF, color: ColorRgba, round: bool) {
    if color.a <= 0.001 {
        return;
    }
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(color), None) {
        let r = if round {
            rect.width.min(rect.height) * 0.5
        } else {
            6.0
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(rect.x, rect.y, rect.width, rect.height),
            radiusX: r,
            radiusY: r,
        };
        rt.FillRoundedRectangle(&rr, &br);
    }
}

// ---------------------------------------------------------------------------------------
// Media source brand badges
//
// Small circular badges that identify where media is playing (Spotify, YouTube, ...).
// They are simplified vector marks drawn on the same 24-unit grid as the glyphs above,
// so they stay crisp at every DPI without bundling bitmap assets.
// ---------------------------------------------------------------------------------------

/// A recognisable media source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrandMark {
    Spotify,
    AppleMusic,
    YouTube,
    YouTubeMusic,
    X,
    Facebook,
    Instagram,
    SoundCloud,
    Twitch,
    Netflix,
    Deezer,
    Tidal,
    AmazonMusic,
    Vlc,
    Limusic,
}

impl BrandMark {
    pub fn label(self) -> &'static str {
        match self {
            BrandMark::Spotify => "Spotify",
            BrandMark::AppleMusic => "Apple Music",
            BrandMark::YouTube => "YouTube",
            BrandMark::YouTubeMusic => "YouTube Music",
            BrandMark::X => "X",
            BrandMark::Facebook => "Facebook",
            BrandMark::Instagram => "Instagram",
            BrandMark::SoundCloud => "SoundCloud",
            BrandMark::Twitch => "Twitch",
            BrandMark::Netflix => "Netflix",
            BrandMark::Deezer => "Deezer",
            BrandMark::Tidal => "TIDAL",
            BrandMark::AmazonMusic => "Amazon Music",
            BrandMark::Vlc => "VLC",
            BrandMark::Limusic => "limusic",
        }
    }

    /// Badge background colour.
    pub fn color(self) -> ColorRgba {
        let hex = match self {
            BrandMark::Spotify => "#FF1ED760",
            BrandMark::AppleMusic => "#FFFA2D48",
            BrandMark::YouTube | BrandMark::YouTubeMusic => "#FFFF0033",
            BrandMark::X | BrandMark::Netflix | BrandMark::Tidal => "#FF0F0F0F",
            BrandMark::Facebook => "#FF0866FF",
            BrandMark::Instagram => "#FFE4405F",
            BrandMark::SoundCloud => "#FFFF5500",
            BrandMark::Twitch => "#FF9146FF",
            BrandMark::Deezer => "#FFA238FF",
            BrandMark::AmazonMusic => "#FF1C2A3A",
            BrandMark::Vlc => "#FFFF8800",
            BrandMark::Limusic => "#FF171A1F",
        };
        ColorRgba::from_hex(hex).unwrap_or(ColorRgba::new(0.4, 0.4, 0.4, 1.0))
    }
}

/// Draws a round brand badge centred in `rect`.
///
/// # Safety
/// `factory` and `rt` must be valid Direct2D objects on the active UI thread.
pub unsafe fn draw_brand_badge(
    factory: &ID2D1Factory1,
    rt: &ID2D1RenderTarget,
    rect: RectF,
    mark: BrandMark,
) {
    let Some(mut p) = Pen::new(factory, rt, rect, mark.color()) else {
        return;
    };
    p.fill_circle(12.0, 12.0, 12.0);
    let white = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
    p.set_color(white);
    match mark {
        BrandMark::Spotify => {
            p.set_color(ColorRgba::new(0.07, 0.07, 0.07, 1.0));
            for (y0, y1, x0, x1, w) in [
                (9.4f32, 10.4f32, 6.0f32, 18.0f32, 2.3f32),
                (12.7, 13.5, 6.9, 17.1, 1.9),
                (15.8, 16.4, 7.7, 16.0, 1.6),
            ] {
                p.sw = w * p.k;
                let mid = (x0 + x1) * 0.5;
                p.path(false, true, |b| {
                    b.m(x0, y0, false);
                    b.q(mid, y0 - 2.6, x1, y1);
                });
            }
        }
        BrandMark::AppleMusic => {
            p.fill_circle(9.2, 16.4, 2.3);
            p.fill_circle(15.6, 15.0, 2.3);
            p.sw = 1.6 * p.k;
            p.line(11.3, 16.2, 11.3, 7.9);
            p.line(17.7, 14.8, 17.7, 6.4);
            p.fill_poly(&[(10.5, 7.6), (18.5, 5.8), (18.5, 8.6), (10.5, 10.4)], 0.4);
        }
        BrandMark::YouTube => {
            // The badge is the red "screen"; a white rounded rect reads too heavy at
            // 16px, so only the play triangle is knocked out in white.
            p.fill_poly(&[(9.6, 7.6), (17.0, 12.0), (9.6, 16.4)], 1.0);
        }
        BrandMark::YouTubeMusic => {
            p.sw = 1.5 * p.k;
            p.circle(12.0, 12.0, 6.4);
            p.fill_poly(&[(10.3, 9.2), (15.0, 12.0), (10.3, 14.8)], 0.6);
        }
        BrandMark::X => {
            p.sw = 2.0 * p.k;
            p.line(7.4, 6.8, 16.6, 17.2);
            p.sw = 1.2 * p.k;
            p.line(16.6, 6.8, 7.4, 17.2);
        }
        BrandMark::Facebook => {
            p.sw = 2.4 * p.k;
            p.path(false, true, |b| {
                b.m(13.2, 24.0, false);
                b.l(13.2, 10.6);
                b.q(13.2, 7.4, 16.6, 7.4);
            });
            p.sw = 2.0 * p.k;
            p.line(10.0, 12.6, 16.4, 12.6);
        }
        BrandMark::Instagram => {
            p.sw = 1.6 * p.k;
            p.rrect(6.4, 6.4, 11.2, 11.2, 3.6);
            p.circle(12.0, 12.0, 2.7);
            p.fill_circle(15.4, 8.6, 0.85);
        }
        BrandMark::SoundCloud => {
            p.fill_circle(14.6, 12.6, 3.4);
            p.fill_circle(11.3, 13.4, 2.4);
            p.fill_rrect(9.4, 13.0, 9.6, 3.2, 1.6);
            p.sw = 1.1 * p.k;
            for x in [5.2f32, 6.6, 8.0] {
                p.line(x, 12.6, x, 16.0);
            }
        }
        BrandMark::Twitch => {
            p.sw = 1.5 * p.k;
            p.poly(
                &[
                    (7.2, 6.2),
                    (17.6, 6.2),
                    (17.6, 13.2),
                    (14.6, 16.2),
                    (11.8, 16.2),
                    (9.8, 18.2),
                    (9.8, 16.2),
                    (7.2, 16.2),
                ],
                0.6,
                true,
            );
            p.line(11.6, 9.2, 11.6, 12.2);
            p.line(14.4, 9.2, 14.4, 12.2);
        }
        BrandMark::Netflix => {
            p.set_color(ColorRgba::from_hex("#FFE50914").unwrap_or(white));
            p.fill_poly(&[(8.6, 6.4), (10.9, 6.4), (10.9, 17.6), (8.6, 17.6)], 0.2);
            p.fill_poly(&[(13.1, 6.4), (15.4, 6.4), (15.4, 17.6), (13.1, 17.6)], 0.2);
            p.fill_poly(&[(8.6, 6.4), (10.9, 6.4), (15.4, 17.6), (13.1, 17.6)], 0.2);
        }
        BrandMark::Deezer => {
            for (i, h) in [3.0f32, 5.0, 8.0, 6.0, 4.0].iter().enumerate() {
                let x = 5.6 + i as f32 * 2.7;
                p.fill_rrect(x, 17.0 - h, 2.0, *h, 0.6);
            }
        }
        BrandMark::Tidal => {
            for (cx, cy) in [(8.4f32, 10.0f32), (12.0, 10.0), (15.6, 10.0), (12.0, 13.6)] {
                p.fill_poly(
                    &[
                        (cx, cy - 1.8),
                        (cx + 1.8, cy),
                        (cx, cy + 1.8),
                        (cx - 1.8, cy),
                    ],
                    0.2,
                );
            }
        }
        BrandMark::AmazonMusic => {
            p.set_color(ColorRgba::from_hex("#FF25D1DA").unwrap_or(white));
            p.fill_circle(10.0, 14.0, 2.1);
            p.sw = 1.5 * p.k;
            p.line(11.9, 14.0, 11.9, 6.8);
            p.line(11.9, 6.8, 15.2, 8.2);
            p.set_color(ColorRgba::from_hex("#FFFF9900").unwrap_or(white));
            p.path(false, true, |b| {
                b.m(6.6, 17.6, false);
                b.q(12.0, 20.4, 17.4, 17.4);
            });
        }
        BrandMark::Limusic => {
            // Lime open ring with play arrows around a red note (the limusic logo).
            let lime = ColorRgba::from_hex("#FF72E02A").unwrap_or(white);
            let red = ColorRgba::from_hex("#FFF2234B").unwrap_or(white);
            p.set_color(lime);
            p.sw = 1.7 * p.k;
            p.arc(12.0, 12.4, 7.6, 30.0, 255.0);
            p.fill_poly(&[(6.9, 8.4), (10.6, 10.0), (7.4, 12.0)], 0.5);
            p.fill_poly(&[(14.2, 15.4), (17.6, 13.2), (17.4, 16.9)], 0.5);
            p.set_color(red);
            p.fill_circle(11.4, 14.3, 2.7);
            p.sw = 1.6 * p.k;
            p.line(13.4, 14.0, 13.4, 6.4);
            p.fill_poly(&[(13.0, 5.8), (17.2, 7.6), (17.2, 10.0), (13.0, 8.4)], 0.6);
        }
        BrandMark::Vlc => {
            p.fill_poly(&[(12.0, 5.6), (16.4, 16.4), (7.6, 16.4)], 1.0);
            p.fill_rrect(6.4, 16.0, 11.2, 2.4, 1.0);
            p.set_color(mark.color());
            p.sw = 1.3 * p.k;
            p.line(10.0, 11.0, 14.0, 11.0);
        }
    }
}
