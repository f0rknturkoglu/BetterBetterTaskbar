// BetterBetterTaskBar (BBTaskbar) — Liquid Glass (vs_4_0 / ps_4_0)
//
// Modelled on measurements of macOS 26/27's own Liquid Glass (SwiftUI `.glassEffect`,
// captured against known test patterns; see emribilemir/liquid-glass-research). What the
// real glass does, and what this shader reproduces:
//   * arc lens     – no magnification across the face. Only the rim bends, inward, along
//                    a circle arc: shift(d) = A * (1 - sqrt((2 - t) * t)), t = d / H, with
//                    A = r and H = r / 2 (r = half the bar's short side). The outermost
//                    pixels mirror content from deep inside (a fold), a band ~r/4 in
//                    magnifies, and the glass is flat from r/2 in. No light from outside.
//   * area sampling – where the arc squeezes the page several taps along the normal
//                    average the pixel's footprint, so the rim is smooth, not stair-stepped.
//   * luminance tone – dark UI: macOS's curve (black -> 32, white -> 185) capped lower
//                    (30 / 155) for white glyphs, hue kept, small colour gain; light UI:
//                    the mirrored lift. Applied in full only where the page would fight
//                    the glyphs, at u_adapt_target elsewhere and halved over the lens, so
//                    the wallpaper and its refraction show through. Not a grey veil.
//   * darken halo  – min(page, wide blur), 45 % on the face easing to 25 % at the rim:
//                    bright fine detail dims, blacks stay, the bent rim keeps its detail.
//   * edge read    – the outermost pixels pick up the page just outside the glass,
//                    blurred, and right under them, like macOS's glass.
//   * highlight    – along the top and bottom edges only (|n_y|^3.5), ~13 % towards 2x
//                    white at the outermost pixel, fading over ~5 px. Hue kept.
//   * hairline     – a one-pixel dark line just *outside* the round ends (|n_x|^3).
//   * frost        – optional extra blur of the face (0 = macOS focused, nearly clear).
//   * dispersion   – optional, confined to the squeezed rim (macOS shows none).
// Output is premultiplied BGRA; the texture has a 2 px margin for the hairline.

cbuffer LiquidGlassParams : register(b0)
{
    float2 u_tex_size;     // output texture size (px)
    float2 u_box_center;   // glass centre in output px
    float2 u_box_half;     // glass half extents (px)
    float  u_radius;       // corner radius (px)
    float  u_thickness;    // lens depth H (px)
    float2 u_band_origin;  // output (0,0) expressed in backdrop px
    float2 u_band_size;    // backdrop texture size (px)
    float  u_refraction;   // 0..1, 0.6 = macOS (A = r)
    float  u_dispersion;   // 0..1
    float  u_frost;        // 0..1
    float  u_specular;     // 0..1
    float2 u_cursor;       // unused (layout kept; no pointer glow)
    float  u_cursor_on;    // unused
    float  u_saturation;   // colour gain (1 = luminance tone only)
    float4 u_tint;         // rgb + mix amount
    float  u_adapt;        // 0 = off, 1 = dark UI tone, 2 = light UI tone
    float  u_adapt_target; // tone strength 0..1
    float2 u_pad;
};

Texture2D    u_sharp   : register(t0);
Texture2D    u_frosted : register(t1);
SamplerState u_sampler : register(s0);

struct VSOut
{
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

// Single full-screen triangle, no vertex buffer required.
VSOut vs_main(uint id : SV_VertexID)
{
    VSOut o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.uv = uv;
    o.pos = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}

static const float3 LUMA = float3(0.2126, 0.7152, 0.0722);

// Highlight strength every 0.5 px from the edge (fitted to Apple Music's frames).
static const float HL[15] = { 0.13, 0.085, 0.032, 0.019, 0.014, 0.011, 0.009, 0.007,
                              0.005, 0.004, 0.003, 0.002, 0.001, 0.0005, 0.0 };

float sdRoundedBox(float2 p, float2 b, float r)
{
    float2 q = abs(p) - b + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

float3 sampleSharp(float2 px)
{
    return u_sharp.SampleLevel(u_sampler, (px + u_band_origin) / u_band_size, 0).rgb;
}

float3 sampleFrost(float2 px)
{
    return u_frosted.SampleLevel(u_sampler, (px + u_band_origin) / u_band_size, 0).rgb;
}

float highlightAt(float d)
{
    float f = d / 0.5;
    if (f >= 14.0) return 0.0;
    int i = (int)floor(f);
    float a = HL[i];
    float b = HL[min(i + 1, 14)];
    return lerp(a, b, f - i);
}

// macOS's measured tone shape, applied to luminance only (hue kept). macOS maps
// 0 -> 32, 255 -> 185 and then recolours its glyphs; our glyphs stay white in a dark
// UI, so the top is capped lower (0 -> 30, 255 -> 155). Light UI: the mirrored lift.
float toneOf(float l, float mode)
{
    l = saturate(l);
    if (mode < 1.5)
        return (30.0 + 125.0 * pow(l, 0.70)) / 255.0;
    return (80.0 + 168.0 * pow(l, 0.80)) / 255.0;
}

// How much of the tone a pixel of luminance `l` gets: 1 where it would fight the glyphs,
// `target` where it would not.
float toneStrength(float l, float mode, float target)
{
    float risk = mode < 1.5 ? saturate(l) : 1.0 - saturate(l);
    return lerp(saturate(target), 1.0, risk);
}

float4 ps_main(VSOut input) : SV_TARGET
{
    float2 frag = input.pos.xy;
    float2 p = frag - u_box_center;
    float r = min(u_radius, min(u_box_half.x, u_box_half.y));
    float sd = sdRoundedBox(p, u_box_half, r);

    float glassCov = saturate(0.5 - sd);
    float ringCov = saturate(1.5 - sd) - glassCov;   // the device pixel just outside

    // Outward surface normal from the SDF gradient (central differences).
    const float e = 0.5;
    float2 grad = float2(
        sdRoundedBox(p + float2(e, 0.0), u_box_half, r) - sdRoundedBox(p - float2(e, 0.0), u_box_half, r),
        sdRoundedBox(p + float2(0.0, e), u_box_half, r) - sdRoundedBox(p - float2(0.0, e), u_box_half, r));
    float glen = length(grad);
    float2 n = glen > 1e-4 ? grad / glen : float2(0.0, -1.0);

    // Dark hairline just outside the round ends: page * (1 - 0.55 |n_x|^3).
    float nx3 = pow(abs(n.x), 3.0);
    float lineA = ringCov * 0.55 * nx3 * saturate(u_specular + 0.25);
    if (glassCov <= 0.0)
    {
        return float4(0.0, 0.0, 0.0, lineA);
    }

    float R = min(u_box_half.x, u_box_half.y);
    float H = max(u_thickness, 1.0);
    float A = 1.01 * R * (u_refraction / 0.6);
    float d = max(-sd, 0.0);
    float t = saturate(d / H);
    float shift = A * (1.0 - sqrt(max((2.0 - t) * t, 0.0)));
    // How much the bend squeezes the page here (ds/dd); > 1 squeezes.
    float tt = max(t * (2.0 - t), 1e-3);
    float squeeze = t >= 1.0 ? 1.0 : abs(1.0 - (A / H) * (1.0 - t) / sqrt(tt));

    float2 src = frag - n * shift;
    float rimW = saturate(1.0 - t);

    // Area sampling along the normal across the squeezed footprint; optional dispersion.
    float span = clamp(squeeze - 1.0, 0.0, 24.0);
    float k = u_dispersion * 0.35 * rimW * rimW;
    float3 sharp = 0.0;
    float3 frosted = 0.0;
    [unroll] for (int j = 0; j < 4; j++)
    {
        float o = ((j + 0.5) / 4.0 - 0.5) * span;
        float2 q = src - n * o;
        float2 dq = n * shift * k;
        sharp += float3(sampleSharp(q + dq).r, sampleSharp(q).g, sampleSharp(q - dq).b);
        frosted += sampleFrost(q);
    }
    sharp *= 0.25;
    frosted *= 0.25;

    // Face: nearly clear; frost adds the diffuse look of an unfocused macOS window.
    float3 col = lerp(sharp, frosted, u_frost * 0.85);

    // Darken halo: dims bright fine detail behind the glyphs on the face, eased over the
    // lens so the bent wallpaper keeps its detail.
    float rimFade = 1.0 - smoothstep(0.0, H * 0.9, d);
    float3 dk = min(col, frosted);
    col = lerp(col, dk, 0.45 - 0.20 * rimFade);

    // Edge read: the outermost pixels see the page beyond the edge (blurred) and under them.
    float edgeW = 1.0 - smoothstep(0.0, 2.1, d);
    float3 beyond = sampleFrost(frag + n * (R * 0.42));
    col = lerp(col, beyond, 0.55 * edgeW * lerp(0.75, 1.0, abs(n.y)));
    col = lerp(col, sampleSharp(frag), 0.45 * saturate(1.0 - d / 1.6));

    // Luminance tone with a colour gain; hue kept.
    float l = dot(col, LUMA);
    if (u_adapt > 0.5)
    {
        // Legibility-weighted: the tone is applied in full only where the page would fight
        // the glyphs (bright page under white glyphs, dark page under dark glyphs) and only
        // at u_adapt_target elsewhere, so the wallpaper shows through. Halved over the lens
        // rim so the refraction keeps the wallpaper's own contrast.
        float toneK = toneStrength(l, u_adapt, u_adapt_target) * lerp(1.0, 0.5, rimW);
        float tl = lerp(l, toneOf(l, u_adapt), toneK);
        col = (col - l) * u_saturation + tl;
    }
    else
    {
        col = (col - l) * u_saturation + l;
    }
    col = max(col, 0.0);
    col = lerp(col, u_tint.rgb, u_tint.a);

    // Highlight along the top and bottom edges, towards 2x white, keeping the hue.
    float hl = highlightAt(d) * pow(abs(n.y), 3.5) * u_specular;
    float lh = max(dot(col, LUMA), 1e-3);
    col *= 1.0 + min(hl * (2.0 - lh) / lh, 6.0);

    col = saturate(col);
    return float4(col * glassCov, glassCov + lineA);
}
