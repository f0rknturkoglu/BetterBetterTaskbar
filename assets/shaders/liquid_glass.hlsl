// BetterBetterTaskBar (BBTaskbar) — Refractive Liquid Glass Pixel Shader (ps_4_0)
cbuffer LiquidGlassParams : register(b0)
{
    float2 u_size;
    float  u_radius;
    float  u_refraction;
    float  u_dispersion;
    float2 u_cursor_uv;
    float  u_time;
    float4 u_tint;
    float4 u_border_col;
};

Texture2D    u_backdrop : register(t0);
SamplerState u_sampler  : register(s0);

struct PSInput
{
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

float sdRoundedBox(float2 p, float2 b, float r)
{
    float2 q = abs(p) - b + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

float4 main(PSInput input) : SV_TARGET
{
    float2 half_size = u_size * 0.5;
    float2 px = input.uv * u_size - half_size;
    float dist = sdRoundedBox(px, half_size, u_radius);

    if (dist > 0.5)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }

    // Smooth anti-aliased edge mask & analytical SDF rim normal
    float mask = saturate(0.5 - dist);
    float eps = 1.5;
    float2 grad = float2(
        sdRoundedBox(px + float2(eps, 0.0), half_size, u_radius) - sdRoundedBox(px - float2(eps, 0.0), half_size, u_radius),
        sdRoundedBox(px + float2(0.0, eps), half_size, u_radius) - sdRoundedBox(px - float2(0.0, eps), half_size, u_radius)
    );
    float2 n = length(grad) > 0.0001 ? normalize(grad) : float2(0.0, 0.0);

    // Bend UV more strongly near the glass bevel rim (Snell approximation)
    float bevel = exp(-max(0.0, -dist) * 0.14);
    float2 refract_offset = n * (u_refraction * bevel * 0.032);
    float2 disp_offset = n * (u_dispersion * bevel * 0.008);

    float2 base_uv = saturate(input.uv - refract_offset);
    float2 blur_dx = float2(2.0 / max(u_size.x, 1.0), 0.0);
    float2 blur_dy = float2(0.0, 2.0 / max(u_size.y, 1.0));

    float3 refracted;
    refracted.r = u_backdrop.Sample(u_sampler, saturate(base_uv + disp_offset)).r;
    refracted.g = (
        u_backdrop.Sample(u_sampler, base_uv).g * 2.0 +
        u_backdrop.Sample(u_sampler, saturate(base_uv + blur_dx)).g +
        u_backdrop.Sample(u_sampler, saturate(base_uv - blur_dx)).g +
        u_backdrop.Sample(u_sampler, saturate(base_uv + blur_dy)).g +
        u_backdrop.Sample(u_sampler, saturate(base_uv - blur_dy)).g
    ) / 6.0;
    refracted.b = u_backdrop.Sample(u_sampler, saturate(base_uv - disp_offset)).b;

    // Cursor-tracking Fresnel specular highlight
    float cursor_d = distance(input.uv, u_cursor_uv);
    float fresnel = pow(bevel, 1.8) * 0.24 + exp(-cursor_d * 4.5) * 0.14;
    float3 glass_rgb = lerp(refracted, u_tint.rgb, u_tint.a * 0.65) + fresnel;

    // Inner hairline specular rim
    float rim_band = saturate(1.0 - abs(dist + 1.0));
    glass_rgb = lerp(glass_rgb, u_border_col.rgb, rim_band * u_border_col.a * 0.75);

    return float4(glass_rgb * mask, mask);
}
