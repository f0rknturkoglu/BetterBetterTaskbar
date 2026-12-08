//! Widget-specific designs for the macOS-style top bar.
//!
//! The dock tiles carry two lines of text and click hints ("Click to mute",
//! "Win+N"). A menu bar has one short line, so every widget is described here as
//! a [`TopForm`]: a lead (glyph, ring, gauge, logo...) and a body chosen for that
//! widget (a value, two stacked micro lines, labelled meters, numbered desktops,
//! a layout badge). Action widgets are icon-only. Clock and Media keep their own
//! painters in `paint.rs`.

use super::*;
use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;

const LEAD: f32 = 14.0;
const LEAD_GAP: f32 = 6.0;
const PAD: f32 = 8.0;
const VALUE: f32 = 12.0;
const SUB: f32 = 11.0;
const MICRO_LABEL: f32 = 8.5;
const MICRO_VALUE: f32 = 10.5;
const MAX_TEXT_W: f32 = 132.0;
const MAX_TIGHT_TEXT_W: f32 = 72.0;
/// Network speed: two 9 px lines with a small direction triangle.
const STACK_SIZE: f32 = 9.0;
const STACK_ARROW: f32 = 7.0;
const STACK_PAD: f32 = 5.0;

pub(super) enum Lead {
    None,
    Glyph(GlyphKind, ColorRgba),
    Ring(f32, ColorRgba),
    Battery {
        pct: Option<u8>,
        charging: bool,
        color: ColorRgba,
    },
    /// A device glyph followed by a small battery gauge (Bluetooth devices).
    DeviceBattery {
        glyph: GlyphKind,
        pct: Option<u8>,
        color: ColorRgba,
    },
    AiRing {
        frac: f32,
        color: ColorRgba,
        code: Option<&'static str>,
    },
    AiBrand {
        code: &'static str,
        color: ColorRgba,
    },
    Brand {
        glyph: GlyphKind,
        brand: Option<crate::render::svg_icon::BrandIcon>,
    },
    Swatch(ColorRgba),
    /// A short horizontal progress capsule (day progress).
    Capsule(f32, ColorRgba),
}

pub(super) struct Meter {
    label: String,
    value: String,
    template: String,
    frac: Option<f32>,
}

pub(super) enum Body {
    None,
    /// One value, optionally followed by a dimmer note in its own colour.
    Text {
        text: String,
        color: Option<ColorRgba>,
        sub: Option<(String, Option<ColorRgba>)>,
        /// Reserve the width of this template so digits do not make the bar jitter.
        template: Option<String>,
    },
    /// Two micro lines stacked in the bar height (upload over download).
    Stacked {
        top: String,
        bottom: String,
        top_on: bool,
        bottom_on: bool,
    },
    /// Micro meters: caption above value (dropped when tight), thin load bar on the left.
    Meters {
        meters: Vec<Meter>,
        labels: bool,
    },
    /// Inline caption + value pairs (world clocks).
    Pairs(Vec<Meter>),
    /// Numbered desktop pills, the current one filled (only the current one when tight).
    Spaces {
        index: u32,
        count: u32,
        all: bool,
    },
    /// Input-source badge ("TR").
    Badge(String),
}

pub(super) struct TopForm {
    pub(super) lead: Lead,
    pub(super) body: Body,
}

fn first_part(s: &str) -> String {
    s.split(" · ").next().unwrap_or("").trim().to_string()
}

fn pct(v: f32) -> String {
    format!("{:.0}%", v.clamp(0.0, 999.0))
}

fn text(t: impl Into<String>) -> Body {
    let t = t.into();
    if t.trim().is_empty() {
        Body::None
    } else {
        Body::Text {
            text: t,
            color: None,
            sub: None,
            template: None,
        }
    }
}

fn digits(t: impl Into<String>) -> Body {
    let t: String = t.into();
    if t.trim().is_empty() {
        return Body::None;
    }
    Body::Text {
        template: Some(digit_template(&t)),
        text: t,
        color: None,
        sub: None,
    }
}

/// Picks the top-bar design for one widget; `tight` is the narrower form used
/// when the bar runs out of room.
#[allow(clippy::too_many_arguments)]
pub(super) fn top_form(
    tokens: &ThemeTokens,
    id: &str,
    primary: &str,
    secondary: &str,
    progress: Option<f32>,
    glyph: Option<GlyphKind>,
    columns: &[WidgetColumn],
    visual: &WidgetVisual,
    tight: bool,
) -> TopForm {
    let form = full_form(
        tokens, id, primary, secondary, progress, glyph, columns, visual,
    );
    if tight {
        tighten(id, form)
    } else {
        form
    }
}

/// Narrower form: drop notes and captions, keep the number that matters.
fn tighten(id: &str, form: TopForm) -> TopForm {
    let TopForm { lead, body } = form;
    let body = match body {
        Body::Text {
            text,
            color,
            sub,
            template,
        } => match (id, sub) {
            // The process name goes; its share stays next to the ring.
            ("TopCpu" | "TopRam" | "Calendar", Some((s, scol))) => Body::Text {
                text: s,
                color: scol.or(color),
                sub: None,
                template: None,
            },
            ("ActiveWindow", _) => Body::None,
            (_, _) => Body::Text {
                text,
                color,
                sub: None,
                template,
            },
        },
        Body::Meters { meters, .. } => Body::Meters {
            meters,
            labels: false,
        },
        Body::Pairs(mut ps) => {
            ps.truncate(1);
            Body::Pairs(ps)
        }
        Body::Spaces { index, count, .. } => Body::Spaces {
            index,
            count,
            all: false,
        },
        other => other,
    };
    TopForm { lead, body }
}

#[allow(clippy::too_many_arguments)]
fn full_form(
    tokens: &ThemeTokens,
    id: &str,
    primary: &str,
    secondary: &str,
    progress: Option<f32>,
    glyph: Option<GlyphKind>,
    columns: &[WidgetColumn],
    visual: &WidgetVisual,
) -> TopForm {
    let fg = tokens.text_primary;
    let fg2 = tokens.text_secondary;
    let g = |gk: GlyphKind| Lead::Glyph(gk, fg);
    let glyph_or = |fallback: GlyphKind| glyph.unwrap_or(fallback);
    let icon_only = |gk: GlyphKind, col: ColorRgba| TopForm {
        lead: Lead::Glyph(gk, col),
        body: Body::None,
    };
    match visual {
        WidgetVisual::SystemStats { .. } if !columns.is_empty() => TopForm {
            lead: Lead::None,
            body: Body::Meters {
                meters: columns
                    .iter()
                    .map(|c| Meter {
                        label: c.label.clone(),
                        value: c.value.clone(),
                        template: c.template.clone(),
                        frac: c.frac,
                    })
                    .collect(),
                labels: true,
            },
        },
        WidgetVisual::NetSpeed {
            down_compact,
            up_compact,
            down_active,
            up_active,
            ..
        } => TopForm {
            lead: Lead::None,
            body: Body::Stacked {
                top: up_compact.clone(),
                bottom: down_compact.clone(),
                top_on: *up_active,
                bottom_on: *down_active,
            },
        },
        WidgetVisual::SunriseSunset {
            is_daytime,
            next_time,
            ..
        } => TopForm {
            lead: Lead::Glyph(
                glyph_or(GlyphKind::Sunrise),
                if *is_daytime {
                    tokens.warning
                } else {
                    tokens.accent
                },
            ),
            body: digits(if next_time.is_empty() {
                display_primary(id, primary, true)
            } else {
                next_time.clone()
            }),
        },
        WidgetVisual::DayProgress {
            day_frac,
            pct_label,
            ..
        } => TopForm {
            lead: Lead::Capsule(*day_frac, tokens.accent),
            body: digits(pct_label.clone()),
        },
        WidgetVisual::Stopwatch {
            running,
            elapsed_sec,
            sweep_frac,
            short_time,
            ..
        } => TopForm {
            lead: Lead::Ring(
                *sweep_frac,
                stopwatch_ring_color(tokens, *running, *elapsed_sec),
            ),
            body: digits(short_time.clone()),
        },
        WidgetVisual::Countdown {
            running,
            finished,
            remaining_sec,
            total_sec,
            remaining_frac,
            short_time,
            ..
        } => TopForm {
            lead: Lead::Ring(
                *remaining_frac,
                countdown_ring_color(
                    tokens,
                    *running,
                    *finished,
                    *remaining_sec,
                    *total_sec,
                    *remaining_frac,
                ),
            ),
            body: digits(short_time.clone()),
        },
        WidgetVisual::Focus {
            is_break,
            progress,
            short_time,
            ..
        } => TopForm {
            lead: Lead::Ring(
                *progress,
                if *is_break {
                    tokens.success
                } else {
                    tokens.danger
                },
            ),
            body: digits(short_time.clone()),
        },
        WidgetVisual::TopCpu { pct: p, .. } => TopForm {
            lead: Lead::Ring(
                (p / 100.0).clamp(0.0, 1.0),
                load_color(tokens, p / 100.0, "TopCpu"),
            ),
            body: Body::Text {
                text: primary.to_string(),
                color: None,
                sub: Some((first_part(secondary), None)).filter(|(s, _)| !s.is_empty()),
                template: None,
            },
        },
        WidgetVisual::TopRam { frac, .. } => TopForm {
            lead: Lead::Ring(*frac, load_color(tokens, *frac, "SystemStats")),
            body: Body::Text {
                text: primary.to_string(),
                color: None,
                sub: Some((first_part(secondary), None)).filter(|(s, _)| !s.is_empty()),
                template: None,
            },
        },
        WidgetVisual::Brightness { pct: p, .. } => TopForm {
            lead: Lead::Glyph(GlyphKind::Weather, tokens.warning),
            body: digits(format!("{p}%")),
        },
        WidgetVisual::Battery {
            pct: p,
            charging,
            energy_saver,
            ..
        } => TopForm {
            lead: Lead::Battery {
                pct: *p,
                charging: *charging,
                color: battery_color(tokens, *p, *charging, *energy_saver),
            },
            body: p.map_or(Body::None, |p| digits(format!("{p}%"))),
        },
        WidgetVisual::BluetoothBattery {
            pct: p,
            is_low,
            kind_glyph,
            ..
        } => TopForm {
            lead: Lead::DeviceBattery {
                glyph: *kind_glyph,
                pct: *p,
                color: if *is_low {
                    tokens.danger
                } else {
                    tokens.success
                },
            },
            body: p.map_or(Body::None, |p| digits(format!("{p}%"))),
        },
        WidgetVisual::Storage {
            used_frac,
            free_compact,
            ..
        } => TopForm {
            lead: Lead::Ring(*used_frac, load_color(tokens, *used_frac, "Storage")),
            body: Body::Text {
                text: free_compact.clone(),
                color: None,
                sub: Some(("free".into(), None)),
                template: None,
            },
        },
        WidgetVisual::UsbEject {
            count,
            first_letter,
            ..
        } => {
            if *count == 0 {
                icon_only(GlyphKind::Eject, fg2)
            } else {
                TopForm {
                    lead: Lead::Glyph(GlyphKind::Eject, tokens.accent),
                    body: text(if *count > 1 {
                        format!("{first_letter} +{}", count - 1)
                    } else {
                        first_letter.clone()
                    }),
                }
            }
        }
        WidgetVisual::OnScreenKeyboard { open, .. } => {
            icon_only(GlyphKind::Keyboard, if *open { tokens.accent } else { fg })
        }
        WidgetVisual::Notifications { dnd_on, .. } => {
            icon_only(GlyphKind::Bell, if *dnd_on { tokens.warning } else { fg })
        }
        WidgetVisual::VirtualDesktops { index, count, .. } => TopForm {
            lead: Lead::None,
            body: Body::Spaces {
                index: *index,
                count: *count,
                all: true,
            },
        },
        WidgetVisual::PowerMenu { .. } => icon_only(GlyphKind::Power, fg),
        WidgetVisual::AiLimits {
            peak_pct,
            peak_code,
            ..
        } => {
            let frac = (*peak_pct / 100.0).clamp(0.0, 1.0);
            TopForm {
                lead: Lead::AiRing {
                    frac,
                    color: load_color(tokens, frac, id),
                    code: *peak_code,
                },
                body: digits(pct(*peak_pct)),
            }
        }
        WidgetVisual::AiQuota {
            code,
            brand,
            configured,
            pct: p,
            ..
        } => {
            if *configured {
                let frac = (p / 100.0).clamp(0.0, 1.0);
                TopForm {
                    lead: Lead::AiBrand {
                        code,
                        color: *brand,
                    },
                    body: Body::Text {
                        text: pct(*p),
                        color: (frac >= 0.85).then_some(tokens.danger),
                        sub: None,
                        template: Some("100%".into()),
                    },
                }
            } else {
                TopForm {
                    lead: Lead::AiBrand { code, color: fg2 },
                    body: Body::None,
                }
            }
        }
        WidgetVisual::Audio { volume, muted, .. } => TopForm {
            lead: g(glyph_or(GlyphKind::Speaker)),
            body: if *muted {
                Body::None
            } else {
                digits(pct(volume * 100.0))
            },
        },
        WidgetVisual::Microphone { muted, .. } => icon_only(
            if *muted {
                GlyphKind::MicOff
            } else {
                GlyphKind::Mic
            },
            if *muted { tokens.danger } else { fg },
        ),
        WidgetVisual::QuickSettings { .. } => icon_only(GlyphKind::Settings, fg),
        WidgetVisual::NightLight { enabled, .. } => icon_only(
            if *enabled {
                GlyphKind::NightLight
            } else {
                GlyphKind::Weather
            },
            if *enabled { tokens.warning } else { fg },
        ),
        WidgetVisual::DoNotDisturb { enabled, .. } => {
            icon_only(GlyphKind::Bell, if *enabled { tokens.accent } else { fg2 })
        }
        WidgetVisual::KeyboardLayout { code, .. } => TopForm {
            lead: Lead::None,
            body: Body::Badge(code.clone()),
        },
        WidgetVisual::ScreenTime { compact_total, .. } => TopForm {
            lead: g(GlyphKind::Hourglass),
            body: digits(compact_total.clone()),
        },
        WidgetVisual::Todos { open, .. } => TopForm {
            lead: Lead::Glyph(
                GlyphKind::Check,
                if *open > 0 { tokens.accent } else { fg2 },
            ),
            body: if *open > 0 {
                text(open.to_string())
            } else {
                Body::None
            },
        },
        WidgetVisual::Notes { count, .. } => TopForm {
            lead: g(GlyphKind::Note),
            body: if *count > 0 {
                text(count.to_string())
            } else {
                Body::None
            },
        },
        WidgetVisual::Calendar {
            has_event,
            happening_now,
            soon,
            ..
        } => {
            if !*has_event {
                icon_only(GlyphKind::Calendar, fg)
            } else {
                let note_col = if *happening_now {
                    Some(tokens.success)
                } else if *soon {
                    Some(tokens.warning)
                } else {
                    None
                };
                TopForm {
                    lead: Lead::Glyph(GlyphKind::Calendar, note_col.unwrap_or(fg)),
                    body: Body::Text {
                        text: primary.to_string(),
                        color: None,
                        sub: Some((first_part(secondary), note_col)).filter(|(s, _)| !s.is_empty()),
                        template: None,
                    },
                }
            }
        }
        WidgetVisual::RecentFiles { .. } => icon_only(GlyphKind::Document, fg),
        WidgetVisual::ActiveWindow { is_desktop, .. } => TopForm {
            lead: g(GlyphKind::ShowDesktop),
            body: if *is_desktop {
                Body::None
            } else {
                text(primary)
            },
        },
        WidgetVisual::ClipboardQuick { has_text, .. } => {
            icon_only(GlyphKind::Clipboard, if *has_text { fg } else { fg2 })
        }
        WidgetVisual::Screenshot { .. } => icon_only(GlyphKind::Camera, fg),
        WidgetVisual::PowerToys { awake_on, .. } => icon_only(
            GlyphKind::Focus,
            if *awake_on { tokens.success } else { fg },
        ),
        WidgetVisual::Crypto {
            sym,
            price_short,
            change_pct,
            has_data,
            ..
        } => TopForm {
            lead: Lead::Brand {
                glyph: GlyphKind::Coin,
                brand: crate::render::svg_icon::BrandIcon::for_crypto(sym),
            },
            body: if *has_data {
                Body::Text {
                    text: price_short.clone(),
                    color: None,
                    sub: Some((
                        format!(
                            "{}{:.1}%",
                            if *change_pct >= 0.0 { "▲" } else { "▼" },
                            change_pct.abs()
                        ),
                        Some(if *change_pct >= 0.0 {
                            tokens.success
                        } else {
                            tokens.danger
                        }),
                    )),
                    template: None,
                }
            } else {
                text(sym.clone())
            },
        },
        WidgetVisual::Currency {
            from,
            converted_short,
            has_rate,
            ..
        } => TopForm {
            lead: Lead::None,
            body: if *has_rate {
                // "1 USD → TRY" → "USD/TRY"
                let to = primary.split('→').nth(1).map(str::trim).unwrap_or("");
                Body::Pairs(vec![Meter {
                    label: if to.is_empty() {
                        from.clone()
                    } else {
                        format!("{from}/{to}")
                    },
                    value: converted_short.clone(),
                    template: digit_template(converted_short),
                    frac: None,
                }])
            } else {
                text(from.clone())
            },
        },
        WidgetVisual::GitHubActivity {
            connected,
            push_count,
            ..
        } => TopForm {
            lead: Lead::Brand {
                glyph: GlyphKind::Globe,
                brand: Some(crate::render::svg_icon::BrandIcon::GitHub),
            },
            body: if *connected && *push_count > 0 {
                text(push_count.to_string())
            } else {
                Body::None
            },
        },
        WidgetVisual::ColorPicker { swatch, .. } => TopForm {
            lead: Lead::Swatch(swatch.unwrap_or(tokens.accent)),
            body: Body::None,
        },
        WidgetVisual::CustomScript {
            accent,
            has_error,
            progress: p,
            ..
        } => {
            let col = if *has_error {
                tokens.danger
            } else {
                accent.unwrap_or(tokens.accent)
            };
            TopForm {
                lead: match p {
                    Some(f) => Lead::Ring(*f, col),
                    None => Lead::Glyph(
                        glyph_or(GlyphKind::Terminal),
                        if *has_error { col } else { fg },
                    ),
                },
                body: text(display_primary(id, primary, true)),
            }
        }
        _ => {
            // Widgets without a dedicated visual: inline pairs, then glyph/ring + value.
            if !columns.is_empty() {
                return TopForm {
                    lead: Lead::None,
                    body: Body::Pairs(
                        columns
                            .iter()
                            .map(|c| Meter {
                                label: c.label.clone(),
                                value: c.value.clone(),
                                template: c.template.clone(),
                                frac: c.frac,
                            })
                            .collect(),
                    ),
                };
            }
            let lead = match (progress, glyph) {
                (Some(f), _) => Lead::Ring(f, load_color(tokens, f, id)),
                (None, Some(gk)) if id == "Weather" => Lead::Glyph(gk, weather_tint(tokens, gk)),
                (None, Some(gk)) => g(gk),
                (None, None) => Lead::None,
            };
            TopForm {
                lead,
                body: text(display_primary(id, primary, glyph.is_some())),
            }
        }
    }
}

fn lead_width(lead: &Lead) -> f32 {
    match lead {
        Lead::None => 0.0,
        Lead::Battery { .. } => 20.0,
        Lead::DeviceBattery { .. } => LEAD + 3.0 + 14.0,
        Lead::Capsule(..) => 24.0,
        _ => LEAD,
    }
}

fn text_w(st: &mut DockState, font: &str, t: &str, size: f32, w: TextWeight) -> f32 {
    st.ctx.measure_text(t, font, size, w)
}

const SPACE_W: f32 = 15.0;
const SPACE_GAP: f32 = 3.0;

fn form_pad(form: &TopForm) -> f32 {
    if matches!(form.body, Body::Stacked { .. }) {
        STACK_PAD
    } else {
        PAD
    }
}

/// Width of the body alone (no lead, no padding).
fn body_width(st: &mut DockState, body: &Body, tight: bool) -> f32 {
    let font = st.tokens.interface_font.clone();
    let max_text = if tight { MAX_TIGHT_TEXT_W } else { MAX_TEXT_W };
    match body {
        Body::None => 0.0,
        Body::Text {
            text,
            sub,
            template,
            ..
        } => {
            let mut w = text_w(st, &font, text, VALUE, TextWeight::SemiBold);
            if let Some(t) = template {
                w = w.max(text_w(st, &font, t, VALUE, TextWeight::SemiBold));
            }
            w = w.min(max_text);
            if let Some((s, _)) = sub {
                w += 5.0 + text_w(st, &font, s, SUB, TextWeight::Normal).min(90.0);
            }
            w
        }
        Body::Stacked { top, bottom, .. } => {
            let tw = text_w(st, &font, top, STACK_SIZE, TextWeight::SemiBold)
                .max(text_w(st, &font, bottom, STACK_SIZE, TextWeight::SemiBold))
                .max(text_w(st, &font, "000K", STACK_SIZE, TextWeight::SemiBold));
            STACK_ARROW + 3.0 + tw
        }
        Body::Meters { meters, labels } => {
            let mut w = 0.0;
            for (i, m) in meters.iter().enumerate() {
                if i > 0 {
                    w += if *labels { 9.0 } else { 7.0 };
                }
                let size = if *labels { MICRO_VALUE } else { SUB };
                let mut cw = text_w(st, &font, &m.value, size, TextWeight::SemiBold).max(text_w(
                    st,
                    &font,
                    &m.template,
                    size,
                    TextWeight::SemiBold,
                ));
                if *labels {
                    cw = cw.max(text_w(st, &font, &m.label, MICRO_LABEL, TextWeight::Bold));
                }
                w += 3.0 + 4.0 + cw;
            }
            w
        }
        Body::Pairs(ps) => {
            let mut w = 0.0;
            for (i, m) in ps.iter().enumerate() {
                if i > 0 {
                    w += 10.0;
                }
                w += text_w(st, &font, &m.label, SUB, TextWeight::Normal) + 4.0;
                w += text_w(st, &font, &m.value, VALUE, TextWeight::SemiBold).max(text_w(
                    st,
                    &font,
                    &m.template,
                    VALUE,
                    TextWeight::SemiBold,
                ));
            }
            w
        }
        Body::Spaces { count, all, .. } => {
            let n = if *all {
                (*count).clamp(1, 9) as f32
            } else {
                1.0
            };
            n * SPACE_W + (n - 1.0) * SPACE_GAP
        }
        Body::Badge(code) => text_w(st, &font, code, 9.5, TextWeight::Bold) + 10.0,
    }
}

/// Width of a form in the bar, padding included.
pub(super) fn measure_form(st: &mut DockState, form: &TopForm, tight: bool) -> f32 {
    let lead = lead_width(&form.lead);
    let body = body_width(st, &form.body, tight);
    let gap = if lead > 0.0 && body > 0.0 {
        LEAD_GAP
    } else {
        0.0
    };
    let pad = form_pad(form);
    // Icon-only items get a square-ish hit target like macOS menu extras.
    let min_w = if matches!(form.body, Body::Stacked { .. }) {
        0.0
    } else {
        30.0
    };
    (pad * 2.0 + lead + gap + body).ceil().max(min_w)
}

unsafe fn fill_round(rt: &ID2D1RenderTarget, r: RectF, radius: f32, col: ColorRgba) {
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(col), None) {
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: d2d_rect(r.x, r.y, r.width, r.height),
                radiusX: radius,
                radiusY: radius,
            },
            &br,
        );
    }
}

unsafe fn stroke_round(rt: &ID2D1RenderTarget, r: RectF, radius: f32, col: ColorRgba, w: f32) {
    if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(col), None) {
        rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: d2d_rect(r.x, r.y, r.width, r.height),
                radiusX: radius,
                radiusY: radius,
            },
            &br,
            w,
            None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn text_at(
    st: &mut DockState,
    rt: &ID2D1RenderTarget,
    t: &str,
    r: RectF,
    size: f32,
    weight: TextWeight,
    align: TextAlign,
    col: ColorRgba,
) {
    let font = st.tokens.interface_font.clone();
    draw_text(&mut st.ctx, rt, t, r, &font, size, weight, align, col);
}

/// Paints a form into its slot.
pub(super) unsafe fn paint_form(
    st: &mut DockState,
    rt: &ID2D1RenderTarget,
    r: RectF,
    hovered: bool,
    form: &TopForm,
    tight: bool,
) {
    if hovered {
        fill_compact_hover(rt, st, r);
    }
    let fg = st.tokens.text_primary;
    let fg2 = st.tokens.text_secondary;
    let track = fg2.with_alpha(0.25);
    let cy = r.y + r.height * 0.5;
    let lead_w = lead_width(&form.lead);
    let body_w = body_width(st, &form.body, tight);
    let pad = form_pad(form);
    let gap = if lead_w > 0.0 && body_w > 0.0 {
        LEAD_GAP
    } else {
        0.0
    };
    // Content is centred so icon-only items sit in the middle of their hit target.
    let inner = lead_w + gap + body_w;
    let mut x = r.x + ((r.width - inner) * 0.5).max(pad);
    let max_text = if tight { MAX_TIGHT_TEXT_W } else { MAX_TEXT_W };
    let fac = st.ctx.d2d_factory.clone();
    match &form.lead {
        Lead::None => {}
        Lead::Glyph(gk, col) => {
            draw_glyph(
                &fac,
                rt,
                RectF::new(x, cy - LEAD * 0.5, LEAD, LEAD),
                *gk,
                *col,
            );
        }
        Lead::Ring(frac, col) => {
            draw_ring_meter(
                &fac,
                rt,
                x + LEAD * 0.5,
                cy,
                LEAD * 0.5 - 1.0,
                1.8,
                *frac,
                track,
                *col,
            );
        }
        Lead::Battery {
            pct,
            charging,
            color,
        } => {
            draw_battery_gauge(
                &fac,
                rt,
                RectF::new(x, cy - 5.5, 20.0, 11.0),
                *pct,
                *charging,
                fg,
                *color,
            );
        }
        Lead::DeviceBattery { glyph, pct, color } => {
            draw_glyph(
                &fac,
                rt,
                RectF::new(x, cy - LEAD * 0.5, LEAD, LEAD),
                *glyph,
                fg,
            );
            draw_battery_gauge(
                &fac,
                rt,
                RectF::new(x + LEAD + 3.0, cy - 4.0, 14.0, 8.0),
                *pct,
                false,
                fg,
                *color,
            );
        }
        Lead::AiRing { frac, color, code } => {
            draw_ring_meter(
                &fac,
                rt,
                x + LEAD * 0.5,
                cy,
                LEAD * 0.5 - 0.5,
                1.8,
                *frac,
                track,
                *color,
            );
            if let Some(code) = code {
                let font = st.tokens.interface_font.clone();
                draw_ai_badge(st, rt, &font, code, x + LEAD * 0.5, cy, 8.0, 6.5, fg);
            }
        }
        Lead::AiBrand { code, color } => {
            let font = st.tokens.interface_font.clone();
            draw_ai_badge(st, rt, &font, code, x + LEAD * 0.5, cy, 13.0, 8.5, *color);
        }
        Lead::Brand { glyph, brand } => {
            draw_glyph_or_brand(
                st,
                rt,
                RectF::new(x, cy - LEAD * 0.5, LEAD, LEAD),
                *glyph,
                *brand,
                fg,
            );
        }
        Lead::Swatch(col) => {
            let e = D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: x + LEAD * 0.5,
                    y: cy,
                },
                radiusX: 5.5,
                radiusY: 5.5,
            };
            if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(*col), None) {
                rt.FillEllipse(&e, &br);
            }
            if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(fg2.with_alpha(0.45)), None) {
                rt.DrawEllipse(&e, &br, 1.0, None);
            }
        }
        Lead::Capsule(frac, col) => {
            let cap = RectF::new(x, cy - 3.0, 24.0, 6.0);
            fill_round(rt, cap, 3.0, track);
            let f = frac.clamp(0.0, 1.0);
            if f > 0.0 {
                fill_round(
                    rt,
                    RectF::new(cap.x, cap.y, (cap.width * f).max(6.0), cap.height),
                    3.0,
                    *col,
                );
            }
        }
    }
    if lead_w > 0.0 {
        x += lead_w + LEAD_GAP;
    }
    let right = r.right() - pad;
    match &form.body {
        Body::None => {}
        Body::Text {
            text,
            color,
            sub,
            template,
        } => {
            let font = st.tokens.interface_font.clone();
            let mut tw = st
                .ctx
                .measure_text(text, &font, VALUE, TextWeight::SemiBold);
            if let Some(t) = template {
                tw = tw.max(st.ctx.measure_text(t, &font, VALUE, TextWeight::SemiBold));
            }
            let tw = tw.min(max_text).min(right - x);
            text_at(
                st,
                rt,
                text,
                RectF::new(x, r.y, tw + 1.0, r.height),
                VALUE,
                TextWeight::SemiBold,
                TextAlign::Leading,
                color.unwrap_or(fg),
            );
            x += tw + 5.0;
            if let Some((s, scol)) = sub {
                if x < right {
                    text_at(
                        st,
                        rt,
                        s,
                        RectF::new(x, r.y, right - x, r.height),
                        SUB,
                        TextWeight::Normal,
                        TextAlign::Leading,
                        scol.unwrap_or(fg2),
                    );
                }
            }
        }
        Body::Stacked {
            top,
            bottom,
            top_on,
            bottom_on,
        } => {
            let line_h = 10.0;
            let top_r = RectF::new(x, cy - line_h, right - x, line_h);
            let bot_r = RectF::new(x, cy, right - x, line_h);
            let up_col = if *top_on { st.tokens.success } else { fg2 };
            let down_col = if *bottom_on { st.tokens.accent } else { fg2 };
            // Small direction triangles instead of arrow characters.
            let tri = |rt: &ID2D1RenderTarget, cy: f32, up: bool, col: ColorRgba| {
                let (x0, x1, xm) = (x, x + STACK_ARROW, x + STACK_ARROW * 0.5);
                let (yb, yt) = if up {
                    (cy + 2.5, cy - 2.5)
                } else {
                    (cy - 2.5, cy + 2.5)
                };
                if let Ok(geo) = fac.CreatePathGeometry() {
                    if let Ok(sink) = geo.Open() {
                        sink.BeginFigure(
                            D2D_POINT_2F { x: x0, y: yb },
                            windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
                        );
                        sink.AddLine(D2D_POINT_2F { x: x1, y: yb });
                        sink.AddLine(D2D_POINT_2F { x: xm, y: yt });
                        sink.EndFigure(
                            windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED,
                        );
                        let _ = sink.Close();
                        if let Ok(br) = rt.CreateSolidColorBrush(&d2d_color(col), None) {
                            rt.FillGeometry(&geo, &br, None);
                        }
                    }
                }
            };
            tri(rt, top_r.y + line_h * 0.5, true, up_col);
            tri(rt, bot_r.y + line_h * 0.5, false, down_col);
            let tx = x + STACK_ARROW + 3.0;
            let top_r = RectF::new(tx, top_r.y, right - tx, line_h);
            let bot_r = RectF::new(tx, bot_r.y, right - tx, line_h);
            let fgc = if *top_on { fg } else { fg2 };
            let fgd = if *bottom_on { fg } else { fg2 };
            text_at(
                st,
                rt,
                top,
                top_r,
                STACK_SIZE,
                TextWeight::SemiBold,
                TextAlign::Trailing,
                fgc,
            );
            text_at(
                st,
                rt,
                bottom,
                bot_r,
                STACK_SIZE,
                TextWeight::SemiBold,
                TextAlign::Trailing,
                fgd,
            );
        }
        Body::Meters { meters, labels } => {
            let font = st.tokens.interface_font.clone();
            let size = if *labels { MICRO_VALUE } else { SUB };
            for (i, m) in meters.iter().enumerate() {
                if i > 0 {
                    x += if *labels { 9.0 } else { 7.0 };
                }
                let vw = st
                    .ctx
                    .measure_text(&m.value, &font, size, TextWeight::SemiBold)
                    .max(
                        st.ctx
                            .measure_text(&m.template, &font, size, TextWeight::SemiBold),
                    );
                let lw = if *labels {
                    st.ctx
                        .measure_text(&m.label, &font, MICRO_LABEL, TextWeight::Bold)
                } else {
                    0.0
                };
                let col_w = vw.max(lw);
                // Thin vertical load bar, filled from the bottom.
                let bar = RectF::new(x, cy - 9.0, 3.0, 18.0);
                fill_round(rt, bar, 1.5, track);
                if let Some(f) = m.frac {
                    let f = f.clamp(0.0, 1.0);
                    let h = (bar.height * f).max(2.0);
                    fill_round(
                        rt,
                        RectF::new(bar.x, bar.bottom() - h, bar.width, h),
                        1.5,
                        load_color(&st.tokens, f, "SystemStats"),
                    );
                }
                x += 3.0 + 4.0;
                if *labels {
                    text_at(
                        st,
                        rt,
                        &m.label,
                        RectF::new(x, cy - 10.5, col_w + 1.0, 10.0),
                        MICRO_LABEL,
                        TextWeight::Bold,
                        TextAlign::Leading,
                        fg2,
                    );
                }
                let vcol = m
                    .frac
                    .filter(|f| *f >= 0.85)
                    .map(|f| load_color(&st.tokens, f, "SystemStats"))
                    .unwrap_or(fg);
                text_at(
                    st,
                    rt,
                    &m.value,
                    if *labels {
                        RectF::new(x, cy - 0.5, col_w + 1.0, 11.5)
                    } else {
                        RectF::new(x, r.y, col_w + 1.0, r.height)
                    },
                    size,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    vcol,
                );
                x += col_w;
            }
        }
        Body::Pairs(ps) => {
            let font = st.tokens.interface_font.clone();
            for (i, m) in ps.iter().enumerate() {
                if i > 0 {
                    x += 10.0;
                }
                let lw = st
                    .ctx
                    .measure_text(&m.label, &font, SUB, TextWeight::Normal);
                text_at(
                    st,
                    rt,
                    &m.label,
                    RectF::new(x, r.y, lw + 1.0, r.height),
                    SUB,
                    TextWeight::Normal,
                    TextAlign::Leading,
                    fg2,
                );
                x += lw + 4.0;
                let vw = st
                    .ctx
                    .measure_text(&m.value, &font, VALUE, TextWeight::SemiBold)
                    .max(
                        st.ctx
                            .measure_text(&m.template, &font, VALUE, TextWeight::SemiBold),
                    );
                text_at(
                    st,
                    rt,
                    &m.value,
                    RectF::new(x, r.y, (vw + 1.0).min(right - x), r.height),
                    VALUE,
                    TextWeight::SemiBold,
                    TextAlign::Leading,
                    fg,
                );
                x += vw;
            }
        }
        Body::Spaces { index, count, all } => {
            let n = (*count).clamp(1, 9);
            let accent = st.tokens.accent;
            let range = if *all { 1..=n } else { *index..=*index };
            for di in range {
                let pr = RectF::new(x, cy - 7.5, SPACE_W, 15.0);
                let current = di == *index;
                if current {
                    fill_round(rt, pr, 4.0, accent);
                } else {
                    stroke_round(
                        rt,
                        RectF::new(pr.x + 0.5, pr.y + 0.5, pr.width - 1.0, pr.height - 1.0),
                        4.0,
                        fg2.with_alpha(0.55),
                        1.0,
                    );
                }
                let tcol = if current {
                    ColorRgba::new(1.0, 1.0, 1.0, 1.0)
                } else {
                    fg2
                };
                text_at(
                    st,
                    rt,
                    &di.to_string(),
                    pr,
                    9.5,
                    TextWeight::Bold,
                    TextAlign::Center,
                    tcol,
                );
                x += SPACE_W + SPACE_GAP;
            }
        }
        Body::Badge(code) => {
            let font = st.tokens.interface_font.clone();
            let w = st.ctx.measure_text(code, &font, 9.5, TextWeight::Bold) + 10.0;
            let br = RectF::new(x, cy - 7.5, w, 15.0);
            stroke_round(
                rt,
                RectF::new(br.x + 0.6, br.y + 0.6, br.width - 1.2, br.height - 1.2),
                3.5,
                fg.with_alpha(0.85),
                1.2,
            );
            text_at(
                st,
                rt,
                code,
                br,
                9.5,
                TextWeight::Bold,
                TextAlign::Center,
                fg,
            );
        }
    }
}
