//! Refractive Liquid Glass.
//!
//! The dock surface is rendered by a real HLSL pixel shader
//! (`assets/shaders/liquid_glass.hlsl`) on a private D3D11 device:
//!
//! 1. A background worker resolves the desktop wallpaper for the dock's monitor
//!    (`IDesktopWallpaper`: per-monitor image, fill / fit / stretch / center / tile /
//!    span, background colour), decodes it once and keeps only the *band* of screen
//!    behind the bar, plus a pre-blurred copy for frost. It re-checks every few seconds
//!    so wallpaper and slideshow changes follow automatically.
//! 2. On paint, the shader bends that band through an SDF rounded-rect rim with the
//!    arc lens measured on macOS's own Liquid Glass (A = r, H = r/2, inward only, no
//!    magnification across the face), area-samples the squeezed rim, applies macOS's
//!    luminance tone and darken halo, reads the page just beyond the edge and adds the
//!    top/bottom highlight and the dark hairline outside the round ends.
//! 3. The texture is read back (only when an input changed: geometry,
//!    wallpaper, parameters) and drawn by Direct2D as a premultiplied bitmap.
//!
//! Sampling the wallpaper (instead of a screen capture) keeps the effect free of
//! feedback loops, lets screenshots and recordings include the dock, and costs nothing
//! while idle. When a window actually sits behind the bar the dock falls back to the
//! regular Direct2D glass, so the refraction never shows a stale image.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use windows::core::PCSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_DRIVER_TYPE_HARDWARE,
    D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
};

pub const LIQUID_GLASS_HLSL: &str = include_str!("../../assets/shaders/liquid_glass.hlsl");

// ---------------------------------------------------------------------------------------
// Pure helpers (shared with the unit tests)
// ---------------------------------------------------------------------------------------

/// Signed distance from `p` (relative to the box centre) to a rounded box with half
/// extents `half` and corner radius `r`. Negative inside.
pub fn sd_rounded_box(p: (f32, f32), half: (f32, f32), r: f32) -> f32 {
    let qx = p.0.abs() - half.0 + r;
    let qy = p.1.abs() - half.1 + r;
    qx.max(qy).min(0.0) + (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() - r
}

/// CPU reference of the shader's refraction: returns the normalized backdrop UV that
/// a point at `uv` (0..1 across a glass of `size` px with corner `radius`) sees.
/// The face is undisplaced; within `lens_depth` of the rim the sample moves *inward*
/// along the surface normal by the arc lens [`arc_lens_shift`].
pub fn compute_sdf_refraction_uv(
    uv: (f32, f32),
    size: (f32, f32),
    radius: f32,
    strength: f32,
) -> (f32, f32) {
    let w = size.0.max(2.0);
    let h = size.1.max(2.0);
    let half = (w * 0.5, h * 0.5);
    let px = uv.0.clamp(0.0, 1.0) * w - half.0;
    let py = uv.1.clamp(0.0, 1.0) * h - half.1;
    let r = radius.clamp(0.0, half.0.min(half.1));
    let d = sd_rounded_box((px, py), half, r);
    let clamp_uv = (uv.0.clamp(0.0, 1.0), uv.1.clamp(0.0, 1.0));
    if d >= 0.0 {
        return clamp_uv;
    }
    let e = 0.5;
    let gx = sd_rounded_box((px + e, py), half, r) - sd_rounded_box((px - e, py), half, r);
    let gy = sd_rounded_box((px, py + e), half, r) - sd_rounded_box((px, py - e), half, r);
    let len = (gx * gx + gy * gy).sqrt();
    if len <= 1e-4 {
        return clamp_uv;
    }
    let short = half.0.min(half.1);
    let shift = arc_lens_shift(-d, lens_amount(short, strength), lens_depth(short));
    (
        ((px - gx / len * shift + half.0) / w).clamp(0.0, 1.0),
        ((py - gy / len * shift + half.1) / h).clamp(0.0, 1.0),
    )
}

/// Inward shift (px) of the arc lens at `d` px from the rim: `a * (1 - sqrt((2-t)t))`,
/// `t = d / depth`. Fitted to macOS's glass to 0.2 pt rms.
pub fn arc_lens_shift(d: f32, a: f32, depth: f32) -> f32 {
    let t = (d / depth.max(1e-3)).clamp(0.0, 1.0);
    a * (1.0 - ((2.0 - t) * t).max(0.0).sqrt())
}

/// Lens depth `H` for a glass whose short half-extent is `short_half` px (macOS: r / 2).
pub fn lens_depth(short_half: f32) -> f32 {
    (0.495 * short_half).max(1.0)
}

/// Lens amplitude `A` (macOS: r at the default strength 0.6).
pub fn lens_amount(short_half: f32, strength: f32) -> f32 {
    1.01 * short_half * strength.clamp(0.0, 1.0) / 0.6
}

/// Luminance tone for glass under light glyphs (`dark` = true) or dark glyphs. The dark
/// curve has macOS's shape (measured 0 -> 32, 255 -> 185) with its top capped at 155,
/// because our glyphs stay white where macOS recolours them. Input/output 0..1.
pub fn glass_tone(l: f32, dark: bool) -> f32 {
    let l = l.clamp(0.0, 1.0);
    if dark {
        (30.0 + 125.0 * l.powf(0.70)) / 255.0
    } else {
        (80.0 + 168.0 * l.powf(0.80)) / 255.0
    }
}

/// Colour gain the dock applies to the glass (macOS: 1.05 on the player, 1.15 on buttons).
pub const DOCK_GLASS_SATURATION: f32 = 1.12;

/// White tint the dock mixes over the glass for "Dock Surface Opacity" `amount` (0..1).
/// Liquid glass never gets a dark veil; this is only a whisper of luminous white.
/// Kept low so the wallpaper (and the lens bending it) shows through the glass.
pub fn dock_glass_tint(dark: bool, amount: f32) -> [f32; 4] {
    let amount = amount.clamp(0.0, 1.0);
    let a = if dark {
        0.015 * amount
    } else {
        0.01 + 0.03 * amount
    };
    [1.0, 1.0, 1.0, a]
}

/// Strength of the luminance tone under light glyphs (dark UI). Below 1 the glass keeps
/// more of the wallpaper's own contrast; the shader eases it further over the lens rim.
pub const DOCK_GLASS_TONE_DARK: f32 = 0.55;
/// Strength of the lifted tone under dark glyphs (light UI).
pub const DOCK_GLASS_TONE_LIGHT: f32 = 0.45;

/// Share of [`glass_tone`] a pixel of luminance `l` receives (shader `toneStrength`): all
/// of it where the page would fight the glyphs (bright under light glyphs, dark under dark
/// glyphs), `target` where it would not, so the wallpaper shows through the glass.
pub fn glass_tone_strength(l: f32, dark: bool, target: f32) -> f32 {
    let l = l.clamp(0.0, 1.0);
    let risk = if dark { l } else { 1.0 - l };
    let t = target.clamp(0.0, 1.0);
    t + (1.0 - t) * risk
}

/// Windows wallpaper layout (`DESKTOP_WALLPAPER_POSITION`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperFit {
    Center,
    Tile,
    Stretch,
    Fit,
    Fill,
    Span,
}

impl WallpaperFit {
    pub fn from_dwpos(v: i32) -> Self {
        match v {
            0 => Self::Center,
            1 => Self::Tile,
            2 => Self::Stretch,
            3 => Self::Fit,
            5 => Self::Span,
            _ => Self::Fill,
        }
    }

    /// Classic registry `WallpaperStyle` / `TileWallpaper` pair.
    pub fn from_registry(style: u32, tile: bool) -> Self {
        if tile {
            return Self::Tile;
        }
        match style {
            0 => Self::Center,
            2 => Self::Stretch,
            6 => Self::Fit,
            22 => Self::Span,
            _ => Self::Fill,
        }
    }
}

/// Where the wallpaper image lands on screen, in physical pixels: `(x, y, w, h)`.
/// `monitor` is the monitor rect; `virtual_screen` is used for `Span`.
pub fn wallpaper_display_rect(
    fit: WallpaperFit,
    img: (u32, u32),
    monitor: (f32, f32, f32, f32),
    virtual_screen: (f32, f32, f32, f32),
) -> (f32, f32, f32, f32) {
    let (iw, ih) = (img.0.max(1) as f32, img.1.max(1) as f32);
    let area = if fit == WallpaperFit::Span {
        virtual_screen
    } else {
        monitor
    };
    let (ax, ay, aw, ah) = area;
    match fit {
        WallpaperFit::Stretch => area,
        WallpaperFit::Center | WallpaperFit::Tile => {
            (ax + (aw - iw) * 0.5, ay + (ah - ih) * 0.5, iw, ih)
        }
        WallpaperFit::Fit => {
            let s = (aw / iw).min(ah / ih);
            let (w, h) = (iw * s, ih * s);
            (ax + (aw - w) * 0.5, ay + (ah - h) * 0.5, w, h)
        }
        WallpaperFit::Fill | WallpaperFit::Span => {
            let s = (aw / iw).max(ah / ih);
            let (w, h) = (iw * s, ih * s);
            (ax + (aw - w) * 0.5, ay + (ah - h) * 0.5, w, h)
        }
    }
}

/// Three-pass separable box blur (≈ Gaussian with sigma ≈ radius) over RGBA8, in place.
pub fn box_blur_rgba(rgba: &mut [u8], w: usize, h: usize, radius: usize) {
    if w == 0 || h == 0 || radius == 0 || rgba.len() < w * h * 4 {
        return;
    }
    let mut tmp = vec![0u8; w * h * 4];
    for _ in 0..3 {
        blur_pass(rgba, &mut tmp, w, h, radius, true);
        blur_pass(&tmp, rgba, w, h, radius, false);
    }
}

fn blur_pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let idx = |line: usize, i: usize| -> usize {
        if horizontal {
            (line * w + i) * 4
        } else {
            (i * w + line) * 4
        }
    };
    let window = (2 * r + 1) as u32;
    for line in 0..lines {
        let mut sum = [0u32; 4];
        // Edge-clamped running window.
        for k in 0..=2 * r {
            let i = k.saturating_sub(r).min(len - 1);
            let o = idx(line, i);
            for c in 0..4 {
                sum[c] += src[o + c] as u32;
            }
        }
        for i in 0..len {
            let o = idx(line, i);
            for c in 0..4 {
                dst[o + c] = ((sum[c] + window / 2) / window) as u8;
            }
            let out_i = i.saturating_sub(r);
            let in_i = (i + r + 1).min(len - 1);
            let (oo, io) = (idx(line, out_i), idx(line, in_i));
            for c in 0..4 {
                sum[c] = sum[c] + src[io + c] as u32 - src[oo + c] as u32;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// Wallpaper backdrop band (background worker)
// ---------------------------------------------------------------------------------------

/// The slice of desktop wallpaper behind a bar, in physical screen pixels.
pub struct BackdropBand {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub sharp: Vec<u8>,
    pub frosted: Vec<u8>,
    pub generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct BandRequest {
    monitor: (i32, i32, i32, i32),
    band: (i32, i32, u32, u32),
    blur: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct WallpaperSource {
    path: Option<std::path::PathBuf>,
    modified: Option<std::time::SystemTime>,
    fit: WallpaperFit,
    background: [u8; 3],
}

struct BandShared {
    request: Mutex<Option<BandRequest>>,
    result: Mutex<Option<Arc<BackdropBand>>>,
    wake: Condvar,
    alive: AtomicBool,
    generation: AtomicU64,
    hwnd: usize,
}

fn spawn_band_worker(shared: Arc<BandShared>) {
    let _ = std::thread::Builder::new()
        .name("bbtaskbar-liquid-glass".into())
        .spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                );
            }
            let mut last: Option<(BandRequest, WallpaperSource)> = None;
            while shared.alive.load(Ordering::Acquire) {
                let req = *shared.request.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(req) = req {
                    let src = resolve_wallpaper_source(req.monitor);
                    let changed = last.as_ref().is_none_or(|(r, s)| *r != req || *s != src);
                    if changed {
                        if let Some(mut band) = build_band(&src, &req) {
                            band.generation = shared.generation.fetch_add(1, Ordering::AcqRel) + 1;
                            *shared.result.lock().unwrap_or_else(|e| e.into_inner()) =
                                Some(Arc::new(band));
                            unsafe {
                                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(
                                    HWND(shared.hwnd as *mut core::ffi::c_void),
                                    None,
                                    false,
                                );
                            }
                        }
                        last = Some((req, src));
                    }
                }
                let guard = shared.request.lock().unwrap_or_else(|e| e.into_inner());
                let _ = shared.wake.wait_timeout(guard, Duration::from_millis(3000));
            }
        });
}

fn virtual_screen() -> (f32, f32, f32, f32) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_YVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1) as f32,
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1) as f32,
        )
    }
}

/// Wallpaper for the monitor whose rect is `monitor` (left, top, right, bottom).
fn resolve_wallpaper_source(monitor: (i32, i32, i32, i32)) -> WallpaperSource {
    let mut path: Option<std::path::PathBuf> = None;
    let mut fit = None;
    let mut background = [0u8; 3];
    unsafe {
        use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
        use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper};
        if let Ok(dw) =
            CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL)
        {
            if let Ok(pos) = dw.GetPosition() {
                fit = Some(WallpaperFit::from_dwpos(pos.0));
            }
            if let Ok(c) = dw.GetBackgroundColor() {
                background = [
                    (c.0 & 0xff) as u8,
                    ((c.0 >> 8) & 0xff) as u8,
                    ((c.0 >> 16) & 0xff) as u8,
                ];
            }
            let count = dw.GetMonitorDevicePathCount().unwrap_or(0);
            for i in 0..count {
                let Ok(id) = dw.GetMonitorDevicePathAt(i) else {
                    continue;
                };
                let rect = dw.GetMonitorRECT(windows::core::PCWSTR(id.0));
                let matches = rect.is_ok_and(|r| (r.left, r.top, r.right, r.bottom) == monitor);
                if matches {
                    if let Ok(wp) = dw.GetWallpaper(windows::core::PCWSTR(id.0)) {
                        let s = wp.to_string().unwrap_or_default();
                        windows::Win32::System::Com::CoTaskMemFree(Some(wp.0 as *const _));
                        if !s.trim().is_empty() {
                            path = Some(std::path::PathBuf::from(s.trim()));
                        }
                    }
                }
                windows::Win32::System::Com::CoTaskMemFree(Some(id.0 as *const _));
            }
        }
    }
    // Slideshows, Spotlight and some sync tools leave IDesktopWallpaper empty; the
    // classic registry value / transcoded copy still holds the image on screen.
    if path.as_ref().is_none_or(|p| !p.exists()) {
        path = crate::theme::wallpaper::read_current_wallpaper_path();
    }
    let fit = fit.unwrap_or_else(registry_wallpaper_fit);
    let modified = path
        .as_ref()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());
    WallpaperSource {
        path,
        modified,
        fit,
        background,
    }
}

fn registry_wallpaper_fit() -> WallpaperFit {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let read = |name: windows::core::PCWSTR| -> Option<u32> {
        let mut buf = [0u16; 32];
        let mut size = (buf.len() * 2) as u32;
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!(r"Control Panel\Desktop"),
                name,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
                Some(&mut size),
            )
            .ok()
            .ok()?;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len]).trim().parse().ok()
    };
    let style = read(w!("WallpaperStyle")).unwrap_or(10);
    let tile = read(w!("TileWallpaper")).unwrap_or(0) == 1;
    WallpaperFit::from_registry(style, tile)
}

fn build_band(src: &WallpaperSource, req: &BandRequest) -> Option<BackdropBand> {
    let (bx, by, bw, bh) = req.band;
    if bw == 0 || bh == 0 || bw > 16384 || bh > 16384 {
        return None;
    }
    let mut sharp = Vec::with_capacity((bw * bh * 4) as usize);
    for _ in 0..(bw * bh) {
        sharp.extend_from_slice(&[src.background[0], src.background[1], src.background[2], 255]);
    }
    if let Some(img) = src.path.as_ref().and_then(|p| decode_image(p)) {
        let (iw, ih) = img.dimensions();
        let (ml, mt, mr, mb) = req.monitor;
        let mon = (ml as f32, mt as f32, (mr - ml) as f32, (mb - mt) as f32);
        let (dx, dy, dw, dh) = wallpaper_display_rect(src.fit, (iw, ih), mon, virtual_screen());
        if src.fit == WallpaperFit::Tile {
            for y in 0..bh {
                for x in 0..bw {
                    let sx = (bx + x as i32) as f32 - dx;
                    let sy = (by + y as i32) as f32 - dy;
                    let ix = (sx.rem_euclid(iw as f32)) as u32 % iw;
                    let iy = (sy.rem_euclid(ih as f32)) as u32 % ih;
                    let p = img.get_pixel(ix, iy).0;
                    let o = ((y * bw + x) * 4) as usize;
                    sharp[o..o + 3].copy_from_slice(&p[..3]);
                }
            }
        } else {
            // Screen-space intersection of the band with the displayed image.
            let ix0 = (bx as f32).max(dx);
            let iy0 = (by as f32).max(dy);
            let ix1 = ((bx + bw as i32) as f32).min(dx + dw);
            let iy1 = ((by + bh as i32) as f32).min(dy + dh);
            if ix1 > ix0 && iy1 > iy0 {
                let ox = ix0.floor() as i32;
                let oy = iy0.floor() as i32;
                let ow = (ix1.ceil() as i32 - ox).max(1) as u32;
                let oh = (iy1.ceil() as i32 - oy).max(1) as u32;
                let sxs = iw as f32 / dw;
                let sys = ih as f32 / dh;
                let cx0 = (((ox as f32 - dx) * sxs).floor().max(0.0) as u32).min(iw - 1);
                let cy0 = (((oy as f32 - dy) * sys).floor().max(0.0) as u32).min(ih - 1);
                let cx1 = (((ox + ow as i32) as f32 - dx) * sxs)
                    .ceil()
                    .clamp(1.0, iw as f32) as u32;
                let cy1 = (((oy + oh as i32) as f32 - dy) * sys)
                    .ceil()
                    .clamp(1.0, ih as f32) as u32;
                let cw = cx1.saturating_sub(cx0).max(1);
                let ch = cy1.saturating_sub(cy0).max(1);
                let crop = image::imageops::crop_imm(&img, cx0, cy0, cw, ch).to_image();
                let scaled =
                    image::imageops::resize(&crop, ow, oh, image::imageops::FilterType::Triangle);
                for y in 0..oh {
                    let ty = oy + y as i32 - by;
                    if ty < 0 || ty >= bh as i32 {
                        continue;
                    }
                    for x in 0..ow {
                        let tx = ox + x as i32 - bx;
                        if tx < 0 || tx >= bw as i32 {
                            continue;
                        }
                        let p = scaled.get_pixel(x, y).0;
                        let o = ((ty as u32 * bw + tx as u32) * 4) as usize;
                        sharp[o..o + 3].copy_from_slice(&p[..3]);
                    }
                }
            }
        }
    }
    let mut frosted = sharp.clone();
    box_blur_rgba(&mut frosted, bw as usize, bh as usize, req.blur.max(1));
    Some(BackdropBand {
        x: bx,
        y: by,
        w: bw,
        h: bh,
        sharp,
        frosted,
        generation: 0,
    })
}

fn decode_image(path: &std::path::Path) -> Option<image::RgbaImage> {
    let reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    Some(reader.decode().ok()?.to_rgba8())
}

// ---------------------------------------------------------------------------------------
// Offscreen preview (CLI: --liquid-glass-preview)
// ---------------------------------------------------------------------------------------

/// Options for [`render_preview_png`].
#[derive(Debug, Clone)]
pub struct PreviewOptions {
    pub backdrop: Option<std::path::PathBuf>,
    pub canvas: (u32, u32),
    pub bar: (u32, u32),
    pub radius: f32,
    pub refraction: f32,
    pub dispersion: f32,
    pub frost: f32,
    /// Tint for `adapt: Off`; a themed preview uses the dock's own tint instead.
    pub tint: [f32; 4],
    /// "Dock Surface Opacity" used for the dock tint of a themed preview (0..1).
    pub surface_opacity: f32,
    /// Pointer position relative to the bar's top-left corner.
    pub cursor: Option<(f32, f32)>,
    pub adapt: GlassAdapt,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            backdrop: None,
            canvas: (1600, 420),
            bar: (980, 76),
            radius: 26.0,
            refraction: 0.6,
            dispersion: 0.0,
            frost: crate::config::settings::LIQUID_GLASS_DEFAULT_FROST,
            tint: [1.0, 1.0, 1.0, 0.04],
            surface_opacity: 0.9,
            cursor: None,
            adapt: GlassAdapt::Off,
        }
    }
}

/// Procedural backdrop with hard edges and saturated colour so refraction, dispersion
/// and frost are easy to judge.
fn synthetic_backdrop(w: u32, h: u32) -> image::RgbaImage {
    image::RgbaImage::from_fn(w, h, |x, y| {
        let fx = x as f32 / w as f32;
        let fy = y as f32 / h as f32;
        let stripe = ((x as f32 + y as f32 * 0.35) / 38.0).floor() as i32 % 2 == 0;
        let r = 0.25 + 0.65 * fx;
        let g = 0.20 + 0.55 * (1.0 - fy);
        let b = 0.55 + 0.40 * (1.0 - fx);
        let k = if stripe { 1.0 } else { 0.55 };
        image::Rgba([
            (r * k * 255.0) as u8,
            (g * k * 255.0) as u8,
            (b * k * 255.0) as u8,
            255,
        ])
    })
}

/// Renders the liquid glass bar over a backdrop image and writes a PNG. Runs the exact
/// HLSL shader the dock uses, so it doubles as a GPU self-test.
pub fn render_preview_png(out: &std::path::Path, opt: &PreviewOptions) -> Result<(), String> {
    let (cw, ch) = opt.canvas;
    let mut canvas = match opt.backdrop.as_ref() {
        Some(p) => {
            let img = decode_image(p).ok_or_else(|| format!("cannot decode {}", p.display()))?;
            let (iw, ih) = img.dimensions();
            let (dx, dy, dw, dh) = wallpaper_display_rect(
                WallpaperFit::Fill,
                (iw, ih),
                (0.0, 0.0, cw as f32, ch as f32),
                (0.0, 0.0, cw as f32, ch as f32),
            );
            let scaled = image::imageops::resize(
                &img,
                dw.round().max(1.0) as u32,
                dh.round().max(1.0) as u32,
                image::imageops::FilterType::Triangle,
            );
            image::imageops::crop_imm(
                &scaled,
                (-dx).max(0.0) as u32,
                (-dy).max(0.0) as u32,
                cw,
                ch,
            )
            .to_image()
        }
        None => synthetic_backdrop(cw, ch),
    };
    let mut engine = LiquidGlassEngine::new_offscreen()
        .ok_or("Direct3D 11 device or HLSL compiler unavailable")?;
    if !engine.shader_compiled {
        return Err("HLSL shader failed to compile".into());
    }
    engine.set_backdrop_rgba(0, 0, cw, ch, canvas.as_raw().clone(), 9);
    let (bw, bh) = opt.bar;
    let rect = (
        (cw as f32 - bw as f32) * 0.5,
        ch as f32 - bh as f32 - (ch as f32 * 0.18).min(60.0),
        bw as f32,
        bh as f32,
    );
    // A themed preview uses exactly the dock's tint and colour gain.
    let (tint, saturation) = match opt.adapt {
        GlassAdapt::Off => (opt.tint, 1.1),
        GlassAdapt::Dark(_) => (
            dock_glass_tint(true, opt.surface_opacity),
            DOCK_GLASS_SATURATION,
        ),
        GlassAdapt::Light(_) => (
            dock_glass_tint(false, opt.surface_opacity),
            DOCK_GLASS_SATURATION,
        ),
    };
    let glass = engine
        .render(&GlassParams {
            rect,
            radius: opt.radius,
            refraction: opt.refraction,
            dispersion: opt.dispersion,
            frost: opt.frost,
            specular: 1.0,
            saturation,
            tint,
            cursor: opt.cursor.map(|(x, y)| (rect.0 + x, rect.1 + y)),
            adapt: opt.adapt,
        })
        .ok_or("liquid glass render failed")?;
    // Composite premultiplied BGRA over the canvas.
    for y in 0..glass.h {
        for x in 0..glass.w {
            let (cx, cy) = (glass.x + x as i32, glass.y + y as i32);
            if cx < 0 || cy < 0 || cx >= cw as i32 || cy >= ch as i32 {
                continue;
            }
            let o = ((y * glass.w + x) * 4) as usize;
            let (b, g, r, a) = (
                glass.bgra[o] as f32,
                glass.bgra[o + 1] as f32,
                glass.bgra[o + 2] as f32,
                glass.bgra[o + 3] as f32 / 255.0,
            );
            let px = canvas.get_pixel_mut(cx as u32, cy as u32);
            px.0[0] = (r + px.0[0] as f32 * (1.0 - a)).round().min(255.0) as u8;
            px.0[1] = (g + px.0[1] as f32 * (1.0 - a)).round().min(255.0) as u8;
            px.0[2] = (b + px.0[2] as f32 * (1.0 - a)).round().min(255.0) as u8;
        }
    }
    canvas
        .save(out)
        .map_err(|e| format!("write {}: {e}", out.display()))
}

// ---------------------------------------------------------------------------------------
// GPU engine
// ---------------------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct GlassConstants {
    tex_size: [f32; 2],
    box_center: [f32; 2],
    box_half: [f32; 2],
    radius: f32,
    thickness: f32,
    band_origin: [f32; 2],
    band_size: [f32; 2],
    refraction: f32,
    dispersion: f32,
    frost: f32,
    specular: f32,
    cursor: [f32; 2],
    cursor_on: f32,
    saturation: f32,
    tint: [f32; 4],
    adapt: f32,
    adapt_target: f32,
    _pad: [f32; 2],
}

/// Legibility adaptation for the UI drawn on top of the glass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GlassAdapt {
    /// Pure optics, no luminance adaptation (previews).
    Off,
    /// Light text/icons: macOS's dark tone (0 -> 32, 255 -> 185) at this strength (0..1).
    Dark(f32),
    /// Dark text/icons: the mirrored light tone at this strength (0..1).
    Light(f32),
}

impl GlassAdapt {
    /// The adaptation the dock uses for a dark (`true`) or light UI.
    pub fn dock(dark: bool) -> Self {
        if dark {
            Self::Dark(DOCK_GLASS_TONE_DARK)
        } else {
            Self::Light(DOCK_GLASS_TONE_LIGHT)
        }
    }
}

/// Inputs for one glass surface, all in physical screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassParams {
    /// Glass rect on screen (x, y, w, h), sub-pixel precise.
    pub rect: (f32, f32, f32, f32),
    pub radius: f32,
    pub refraction: f32,
    pub dispersion: f32,
    pub frost: f32,
    pub specular: f32,
    pub saturation: f32,
    pub tint: [f32; 4],
    /// Pointer in screen px when it is over the glass.
    pub cursor: Option<(f32, f32)>,
    pub adapt: GlassAdapt,
}

/// A rendered glass surface: premultiplied BGRA covering the pixel-snapped rect
/// `(x, y, w, h)` in physical screen pixels.
pub struct GlassImage {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

struct Pipeline {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    cbuffer: ID3D11Buffer,
    sampler: ID3D11SamplerState,
}

struct BandTextures {
    generation: u64,
    srvs: [Option<ID3D11ShaderResourceView>; 2],
}

struct TargetTextures {
    cap: (u32, u32),
    tex: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    staging: ID3D11Texture2D,
}

/// Optional D3D11 engine for Refractive Liquid Glass. Created lazily only when the
/// Liquid Glass material is selected; callers fall back to Direct2D glass whenever
/// `render` returns `None` (no GPU / shader compiler, wallpaper still loading, ...).
pub struct LiquidGlassEngine {
    pub d3d_device: ID3D11Device,
    pub d3d_ctx: ID3D11DeviceContext,
    pub shader_compiled: bool,
    pub available: bool,
    paused: bool,
    pipeline: Option<Pipeline>,
    band: Option<BandTextures>,
    target: Option<TargetTextures>,
    shared: Arc<BandShared>,
    /// Set when the device was lost; the owner should drop and recreate the engine.
    pub lost: bool,
}

impl Drop for LiquidGlassEngine {
    fn drop(&mut self) {
        self.shared.alive.store(false, Ordering::Release);
        self.shared.wake.notify_all();
    }
}

impl LiquidGlassEngine {
    /// Engine for a bar window: a worker keeps the wallpaper band behind it up to date.
    pub fn try_new(hwnd: HWND) -> Option<Self> {
        Self::create(Some(hwnd))
    }

    /// Engine without a wallpaper worker; feed it with [`Self::set_backdrop_rgba`].
    pub fn new_offscreen() -> Option<Self> {
        Self::create(None)
    }

    fn create(hwnd: Option<HWND>) -> Option<Self> {
        unsafe {
            let (d3d_device, d3d_ctx) = create_device()?;
            let pipeline = build_pipeline(&d3d_device);
            let shared = Arc::new(BandShared {
                request: Mutex::new(None),
                result: Mutex::new(None),
                wake: Condvar::new(),
                alive: AtomicBool::new(hwnd.is_some()),
                generation: AtomicU64::new(0),
                hwnd: hwnd.map(|h| h.0 as usize).unwrap_or(0),
            });
            if hwnd.is_some() {
                spawn_band_worker(shared.clone());
            }
            Some(Self {
                d3d_device,
                d3d_ctx,
                shader_compiled: pipeline.is_some(),
                available: pipeline.is_some(),
                paused: false,
                pipeline,
                band: None,
                target: None,
                shared,
                lost: false,
            })
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn is_active(&self) -> bool {
        self.available && !self.paused && !self.lost
    }

    /// Tells the worker which part of the screen the bar may cover. `window` is the
    /// bar window's rect and `monitor` the monitor bounds (both physical px,
    /// left/top/right/bottom). The band spans the monitor along the bar's long axis
    /// so width changes never need a reload.
    pub fn request_backdrop(
        &self,
        monitor: (i32, i32, i32, i32),
        window: (i32, i32, i32, i32),
        vertical: bool,
        scale: f32,
    ) {
        let margin = (28.0 * scale).round() as i32;
        let (ml, mt, mr, mb) = monitor;
        let (l, t, r, b) = if vertical {
            (
                (window.0 - margin).max(ml),
                mt,
                (window.2 + margin).min(mr),
                mb,
            )
        } else {
            (
                ml,
                (window.1 - margin).max(mt),
                mr,
                (window.3 + margin).min(mb),
            )
        };
        if r <= l || b <= t {
            return;
        }
        let blur = (9.0 * scale).round().max(2.0) as usize;
        let mut cur = self
            .shared
            .request
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // Keep the current band while the window still fits inside it.
        if let Some(c) = *cur {
            let (cx, cy, cw, ch) = c.band;
            let fits = window.0 >= cx
                && window.1 >= cy
                && window.2 <= cx + cw as i32
                && window.3 <= cy + ch as i32;
            if c.monitor == monitor && c.blur == blur && fits {
                return;
            }
        }
        *cur = Some(BandRequest {
            monitor,
            band: (l, t, (r - l) as u32, (b - t) as u32),
            blur,
        });
        drop(cur);
        self.shared.wake.notify_all();
    }

    /// Supplies the backdrop directly (RGBA8, screen origin `x`/`y`); used by the
    /// offscreen preview renderer and tests.
    pub fn set_backdrop_rgba(&self, x: i32, y: i32, w: u32, h: u32, rgba: Vec<u8>, blur: usize) {
        if rgba.len() < (w as usize) * (h as usize) * 4 || w == 0 || h == 0 {
            return;
        }
        let mut frosted = rgba.clone();
        box_blur_rgba(&mut frosted, w as usize, h as usize, blur.max(1));
        let generation = self.shared.generation.fetch_add(1, Ordering::AcqRel) + 1;
        *self.shared.result.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(Arc::new(BackdropBand {
                x,
                y,
                w,
                h,
                sharp: rgba,
                frosted,
                generation,
            }));
    }

    /// Generation of the wallpaper band currently available (0 = none yet).
    pub fn backdrop_generation(&self) -> u64 {
        self.shared
            .result
            .lock()
            .ok()
            .and_then(|r| r.as_ref().map(|b| b.generation))
            .unwrap_or(0)
    }

    /// Renders one glass surface. Returns `None` when the GPU path is unavailable.
    pub fn render(&mut self, p: &GlassParams) -> Option<GlassImage> {
        if !self.is_active() {
            return None;
        }
        let band = self.shared.result.lock().ok()?.clone()?;
        let (rx, ry, rw, rh) = p.rect;
        if rw < 2.0 || rh < 2.0 {
            return None;
        }
        // A 2 px margin carries the dark hairline drawn just outside the round ends.
        const MARGIN: i32 = 2;
        let x0 = rx.floor() as i32 - MARGIN;
        let y0 = ry.floor() as i32 - MARGIN;
        let w = ((rx + rw).ceil() as i32 + MARGIN - x0).max(1) as u32;
        let h = ((ry + rh).ceil() as i32 + MARGIN - y0).max(1) as u32;
        if w > 8192 || h > 8192 {
            return None;
        }
        unsafe {
            if self.upload_band(&band).is_none() || self.ensure_target(w, h).is_none() {
                self.lost = true;
                return None;
            }
            let half = (rw * 0.5, rh * 0.5);
            let radius = p.radius.clamp(0.0, half.0.min(half.1));
            let consts = GlassConstants {
                tex_size: [w as f32, h as f32],
                box_center: [rx - x0 as f32 + half.0, ry - y0 as f32 + half.1],
                box_half: [half.0, half.1],
                radius,
                thickness: lens_depth(half.0.min(half.1)),
                band_origin: [(x0 - band.x) as f32, (y0 - band.y) as f32],
                band_size: [band.w as f32, band.h as f32],
                refraction: p.refraction.clamp(0.0, 1.0),
                dispersion: p.dispersion.clamp(0.0, 1.0),
                frost: p.frost.clamp(0.0, 1.0),
                specular: p.specular.clamp(0.0, 1.0),
                cursor: p
                    .cursor
                    .map(|(cx, cy)| [cx - x0 as f32, cy - y0 as f32])
                    .unwrap_or([-1.0e4, -1.0e4]),
                cursor_on: if p.cursor.is_some() { 1.0 } else { 0.0 },
                saturation: p.saturation.max(0.0),
                tint: p.tint,
                adapt: match p.adapt {
                    GlassAdapt::Off => 0.0,
                    GlassAdapt::Dark(_) => 1.0,
                    GlassAdapt::Light(_) => 2.0,
                },
                adapt_target: match p.adapt {
                    GlassAdapt::Off => 0.0,
                    GlassAdapt::Dark(t) | GlassAdapt::Light(t) => t.clamp(0.0, 1.0),
                },
                _pad: [0.0; 2],
            };
            let out = self.draw(&consts, w, h);
            if out.is_none() {
                self.lost = true;
            }
            out.map(|bgra| GlassImage {
                x: x0,
                y: y0,
                w,
                h,
                bgra,
            })
        }
    }

    unsafe fn upload_band(&mut self, band: &BackdropBand) -> Option<()> {
        if self
            .band
            .as_ref()
            .is_some_and(|b| b.generation == band.generation)
        {
            return Some(());
        }
        let mut srvs: [Option<ID3D11ShaderResourceView>; 2] = [None, None];
        for (i, data) in [&band.sharp, &band.frosted].into_iter().enumerate() {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: band.w,
                Height: band.h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_IMMUTABLE,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let init = D3D11_SUBRESOURCE_DATA {
                pSysMem: data.as_ptr() as *const core::ffi::c_void,
                SysMemPitch: band.w * 4,
                SysMemSlicePitch: 0,
            };
            let mut tex: Option<ID3D11Texture2D> = None;
            self.d3d_device
                .CreateTexture2D(&desc, Some(&init), Some(&mut tex))
                .ok()?;
            let tex = tex?;
            let mut srv: Option<ID3D11ShaderResourceView> = None;
            self.d3d_device
                .CreateShaderResourceView(&tex, None, Some(&mut srv))
                .ok()?;
            srvs[i] = srv;
        }
        self.band = Some(BandTextures {
            generation: band.generation,
            srvs,
        });
        Some(())
    }

    unsafe fn ensure_target(&mut self, w: u32, h: u32) -> Option<()> {
        if self
            .target
            .as_ref()
            .is_some_and(|t| t.cap.0 >= w && t.cap.1 >= h)
        {
            return Some(());
        }
        // Round up so live width animations reuse the same textures.
        let cap = (w.div_ceil(128) * 128, h.div_ceil(32) * 32);
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: cap.0,
            Height: cap.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        self.d3d_device
            .CreateTexture2D(&desc, None, Some(&mut tex))
            .ok()?;
        let tex = tex?;
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        self.d3d_device
            .CreateRenderTargetView(&tex, None, Some(&mut rtv))
            .ok()?;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut staging: Option<ID3D11Texture2D> = None;
        self.d3d_device
            .CreateTexture2D(&desc, None, Some(&mut staging))
            .ok()?;
        self.target = Some(TargetTextures {
            cap,
            tex,
            rtv: rtv?,
            staging: staging?,
        });
        Some(())
    }

    unsafe fn draw(&mut self, c: &GlassConstants, w: u32, h: u32) -> Option<Vec<u8>> {
        let pl = self.pipeline.as_ref()?;
        let band = self.band.as_ref()?;
        let tgt = self.target.as_ref()?;
        let ctx = &self.d3d_ctx;

        ctx.UpdateSubresource(
            &pl.cbuffer,
            0,
            None,
            c as *const GlassConstants as *const core::ffi::c_void,
            0,
            0,
        );
        ctx.ClearRenderTargetView(&tgt.rtv, &[0.0, 0.0, 0.0, 0.0]);
        ctx.OMSetRenderTargets(Some(&[Some(tgt.rtv.clone())]), None);
        ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: w as f32,
            Height: h as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }]));
        ctx.IASetInputLayout(None);
        ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx.VSSetShader(&pl.vs, None);
        ctx.PSSetShader(&pl.ps, None);
        ctx.PSSetConstantBuffers(0, Some(&[Some(pl.cbuffer.clone())]));
        ctx.PSSetShaderResources(0, Some(&band.srvs));
        ctx.PSSetSamplers(0, Some(&[Some(pl.sampler.clone())]));
        ctx.Draw(3, 0);
        ctx.OMSetRenderTargets(None, None);

        let src_box = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: w,
            bottom: h,
            back: 1,
        };
        ctx.CopySubresourceRegion(&tgt.staging, 0, 0, 0, 0, &tgt.tex, 0, Some(&src_box));
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&tgt.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .ok()?;
        let row = (w * 4) as usize;
        let mut out = vec![0u8; row * h as usize];
        let base = mapped.pData as *const u8;
        for y in 0..h as usize {
            std::ptr::copy_nonoverlapping(
                base.add(y * mapped.RowPitch as usize),
                out.as_mut_ptr().add(y * row),
                row,
            );
        }
        ctx.Unmap(&tgt.staging, 0);
        Some(out)
    }
}

unsafe fn create_device() -> Option<(ID3D11Device, ID3D11DeviceContext)> {
    let levels = [
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
    ];
    // Hardware first; WARP keeps the effect working on RDP / basic display drivers.
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let mut dev: Option<ID3D11Device> = None;
        let mut ctx: Option<ID3D11DeviceContext> = None;
        if D3D11CreateDevice(
            None,
            driver,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
        .is_ok()
        {
            if let (Some(d), Some(c)) = (dev, ctx) {
                return Some((d, c));
            }
        }
    }
    None
}

unsafe fn build_pipeline(dev: &ID3D11Device) -> Option<Pipeline> {
    let vs_code = compile_hlsl(LIQUID_GLASS_HLSL, "vs_main", "vs_4_0")?;
    let ps_code = compile_hlsl(LIQUID_GLASS_HLSL, "ps_main", "ps_4_0")?;
    let mut vs: Option<ID3D11VertexShader> = None;
    dev.CreateVertexShader(&vs_code, None, Some(&mut vs)).ok()?;
    let mut ps: Option<ID3D11PixelShader> = None;
    dev.CreatePixelShader(&ps_code, None, Some(&mut ps)).ok()?;

    let cb_desc = D3D11_BUFFER_DESC {
        ByteWidth: std::mem::size_of::<GlassConstants>() as u32,
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    let mut cbuffer: Option<ID3D11Buffer> = None;
    dev.CreateBuffer(&cb_desc, None, Some(&mut cbuffer)).ok()?;

    let s_desc = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        MipLODBias: 0.0,
        MaxAnisotropy: 1,
        ComparisonFunc: D3D11_COMPARISON_NEVER,
        BorderColor: [0.0; 4],
        MinLOD: 0.0,
        MaxLOD: f32::MAX,
    };
    let mut sampler: Option<ID3D11SamplerState> = None;
    dev.CreateSamplerState(&s_desc, Some(&mut sampler)).ok()?;
    Some(Pipeline {
        vs: vs?,
        ps: ps?,
        cbuffer: cbuffer?,
        sampler: sampler?,
    })
}

/// Compiles HLSL through `d3dcompiler_47.dll` (present on every Windows 10/11 install),
/// loaded at runtime so a missing compiler degrades to Direct2D glass instead of
/// preventing startup.
pub fn compile_hlsl(src: &str, entry: &str, target: &str) -> Option<Vec<u8>> {
    use windows::core::w;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    type D3DCompileFn = unsafe extern "system" fn(
        *const core::ffi::c_void,
        usize,
        PCSTR,
        *const core::ffi::c_void,
        *const core::ffi::c_void,
        PCSTR,
        PCSTR,
        u32,
        u32,
        *mut Option<ID3DBlob>,
        *mut Option<ID3DBlob>,
    ) -> windows::core::HRESULT;

    unsafe {
        let hmod = LoadLibraryW(w!("d3dcompiler_47.dll")).ok()?;
        let proc_addr = GetProcAddress(hmod, windows::core::s!("D3DCompile"))?;
        let d3d_compile: D3DCompileFn = std::mem::transmute(proc_addr);
        let entry_c = std::ffi::CString::new(entry).ok()?;
        let target_c = std::ffi::CString::new(target).ok()?;
        let mut code: Option<ID3DBlob> = None;
        let mut err: Option<ID3DBlob> = None;
        // D3DCOMPILE_OPTIMIZATION_LEVEL3
        let hr = d3d_compile(
            src.as_ptr() as *const core::ffi::c_void,
            src.len(),
            windows::core::s!("liquid_glass.hlsl"),
            std::ptr::null(),
            std::ptr::null(),
            PCSTR(entry_c.as_ptr() as *const u8),
            PCSTR(target_c.as_ptr() as *const u8),
            1 << 15,
            0,
            &mut code,
            &mut err,
        );
        if hr.is_err() {
            if let Some(e) = err {
                let msg = std::slice::from_raw_parts(
                    e.GetBufferPointer() as *const u8,
                    e.GetBufferSize(),
                );
                crate::log::info(format!(
                    "LiquidGlass: HLSL compile failed ({entry}): {}",
                    String::from_utf8_lossy(msg).trim()
                ));
            }
            return None;
        }
        let blob = code?;
        let bytes =
            std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize());
        Some(bytes.to_vec())
    }
}
