use crate::theme::ColorRgba;
use std::path::PathBuf;

/// Returns the user's current desktop wallpaper image path from Windows Registry or TranscodedWallpaper.
pub fn read_current_wallpaper_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use windows::core::w;
        use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
        unsafe {
            let mut buf = [0u16; 1024];
            let mut size = (buf.len() * 2) as u32;
            let st = RegGetValueW(
                HKEY_CURRENT_USER,
                w!(r"Control Panel\Desktop"),
                w!("WallPaper"),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
                Some(&mut size),
            );
            if st.is_ok() && size >= 2 {
                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                let raw = String::from_utf16_lossy(&buf[..len]);
                let p = PathBuf::from(raw.trim());
                if p.exists() {
                    return Some(p);
                }
            }
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            let transcoded =
                PathBuf::from(appdata).join("Microsoft\\Windows\\Themes\\TranscodedWallpaper");
            if transcoded.exists() {
                return Some(transcoded);
            }
        }
    }
    None
}

/// Extracts a vibrant chroma-weighted accent color from an RGBA8 pixel buffer (ignores dull grays).
pub fn extract_vibrant_accent_from_rgba(rgba: &[u8], w: u32, h: u32) -> Option<ColorRgba> {
    if rgba.len() < (w as usize).saturating_mul(h as usize).saturating_mul(4) || w == 0 || h == 0 {
        return None;
    }
    // 12 hue buckets + weighted RGB sum per bucket
    let mut weight_sum = [0.0f64; 12];
    let mut r_sum = [0.0f64; 12];
    let mut g_sum = [0.0f64; 12];
    let mut b_sum = [0.0f64; 12];

    for px in rgba.as_chunks::<4>().0 {
        if px[3] < 32 {
            continue;
        }
        let r = px[0] as f64 / 255.0;
        let g = px[1] as f64 / 255.0;
        let b = px[2] as f64 / 255.0;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let delta = max_c - min_c;
        if delta < 0.08 || max_c < 0.14 {
            continue;
        }
        let sat = delta / max_c.max(0.001);
        let hue = if (max_c - r).abs() < 1e-6 {
            ((g - b) / delta).rem_euclid(6.0)
        } else if (max_c - g).abs() < 1e-6 {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        let bucket = ((hue * 2.0) as usize).min(11);
        // Favor vivid mid-to-bright tones
        let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let wgt = sat * sat * (0.4 + lum * 0.8);
        weight_sum[bucket] += wgt;
        r_sum[bucket] += r * wgt;
        g_sum[bucket] += g * wgt;
        b_sum[bucket] += b * wgt;
    }

    let (best_idx, &best_w) = weight_sum
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))?;
    if best_w <= 0.0 {
        return crate::theme::icon_pack::extract_dominant_color(rgba, w, h);
    }

    let mut r = (r_sum[best_idx] / best_w) as f32;
    let mut g = (g_sum[best_idx] / best_w) as f32;
    let mut b = (b_sum[best_idx] / best_w) as f32;
    // Lift very dark accents slightly so dock highlights remain legible
    let max_c = r.max(g).max(b);
    if max_c < 0.45 && max_c > 0.01 {
        let boost = 0.45 / max_c;
        r = (r * boost).min(1.0);
        g = (g * boost).min(1.0);
        b = (b * boost).min(1.0);
    }
    Some(ColorRgba::new(r, g, b, 1.0))
}

/// Samples the user's current desktop wallpaper (downscaled to 64x64) and returns its vibrant accent.
pub fn sample_wallpaper_accent() -> Option<ColorRgba> {
    let path = read_current_wallpaper_path()?;
    let img = image::open(path).ok()?;
    let small = img.thumbnail(64, 64).to_rgba8();
    let (w, h) = small.dimensions();
    extract_vibrant_accent_from_rgba(small.as_raw(), w, h)
}
