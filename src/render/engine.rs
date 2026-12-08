use crate::theme::ColorRgba;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::{HWND, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory1, ID2D1HwndRenderTarget, ID2D1RenderTarget,
    D2D1_BITMAP_PROPERTIES, D2D1_FACTORY_OPTIONS, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_IMMEDIATELY,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICImagingFactory,
    WICBitmapCacheOnLoad, WICBitmapLockRead, WICRect,
};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SHGetFileInfoW, SHGetImageList,
    SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SYSICONINDEX, SHIL_EXTRALARGE, SHIL_JUMBO,
    SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextWeight {
    Normal,
    SemiBold,
    Bold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextAlign {
    Leading,
    Center,
    Trailing,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TextFormatKey {
    font: String,
    size_tenths: i32,
    weight: TextWeight,
    align: TextAlign,
}

/// Grayscale-friendly text rendering: symmetric natural rendering with enhanced
/// grayscale contrast so small UI text keeps solid stems.
fn crisp_text_params(
    f: &IDWriteFactory,
) -> Option<windows::Win32::Graphics::DirectWrite::IDWriteRenderingParams> {
    use windows::core::Interface;
    use windows::Win32::Graphics::DirectWrite::{
        IDWriteFactory1, DWRITE_PIXEL_GEOMETRY_FLAT, DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
    };
    unsafe {
        let f1: IDWriteFactory1 = f.cast().ok()?;
        let p = f1
            .CreateCustomRenderingParams(
                1.8,
                0.5,
                1.0,
                0.0,
                DWRITE_PIXEL_GEOMETRY_FLAT,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
            )
            .ok()?;
        p.cast().ok()
    }
}

pub struct RenderContext {
    pub d2d_factory: ID2D1Factory1,
    pub dwrite_factory: IDWriteFactory,
    formats: HashMap<TextFormatKey, IDWriteTextFormat>,
    measure_cache: HashMap<(TextFormatKey, String), f32>,
    text_params: Option<windows::Win32::Graphics::DirectWrite::IDWriteRenderingParams>,
}

impl RenderContext {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let opts = D2D1_FACTORY_OPTIONS::default();
            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&opts))
                    .map_err(|e| format!("D2D1CreateFactory: {e}"))?;
            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory: {e}"))?;
            let text_params_init = crisp_text_params(&dwrite_factory);
            Ok(Self {
                d2d_factory,
                dwrite_factory,
                text_params: text_params_init,
                formats: HashMap::new(),
                measure_cache: HashMap::new(),
            })
        }
    }

    pub fn text_format(
        &mut self,
        font: &str,
        size: f32,
        weight: TextWeight,
        align: TextAlign,
    ) -> Option<&IDWriteTextFormat> {
        let key = TextFormatKey {
            font: font.to_string(),
            size_tenths: (size * 10.0).round() as i32,
            weight,
            align,
        };
        if !self.formats.contains_key(&key) {
            unsafe {
                let font_h = HSTRING::from(font);
                let w = match weight {
                    TextWeight::Normal => DWRITE_FONT_WEIGHT_NORMAL,
                    TextWeight::SemiBold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    TextWeight::Bold => DWRITE_FONT_WEIGHT_BOLD,
                };
                if let Ok(fmt) = self.dwrite_factory.CreateTextFormat(
                    &font_h,
                    None,
                    w,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size.max(8.0),
                    windows::core::w!("en-US"),
                ) {
                    let ta = match align {
                        TextAlign::Leading => DWRITE_TEXT_ALIGNMENT_LEADING,
                        TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                        TextAlign::Trailing => DWRITE_TEXT_ALIGNMENT_TRAILING,
                    };
                    let _ = fmt.SetTextAlignment(ta);
                    let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                    // Overflowing text ends with "…" instead of being hard-clipped mid-glyph.
                    let trimming = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    };
                    if let Ok(sign) = self.dwrite_factory.CreateEllipsisTrimmingSign(&fmt) {
                        let _ = fmt.SetTrimming(&trimming, &sign);
                    } else {
                        let _ = fmt.SetTrimming(&trimming, None);
                    }
                    self.formats.insert(key.clone(), fmt);
                }
            }
        }
        self.formats.get(&key)
    }

    /// Measures the natural single-line width of `text` in DIPs.
    pub fn measure_text(&mut self, text: &str, font: &str, size: f32, weight: TextWeight) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let cache_key = (
            TextFormatKey {
                font: font.to_string(),
                size_tenths: (size * 10.0).round() as i32,
                weight,
                align: TextAlign::Leading,
            },
            text.to_string(),
        );
        if let Some(w) = self.measure_cache.get(&cache_key) {
            return *w;
        }
        if self.measure_cache.len() > 1024 {
            self.measure_cache.clear();
        }
        let w = self.measure_text_uncached(text, font, size, weight);
        self.measure_cache.insert(cache_key, w);
        w
    }

    fn measure_text_uncached(
        &mut self,
        text: &str,
        font: &str,
        size: f32,
        weight: TextWeight,
    ) -> f32 {
        let Some(fmt) = self
            .text_format(font, size, weight, TextAlign::Leading)
            .cloned()
        else {
            return text.chars().count() as f32 * size * 0.55;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            if let Ok(layout) = self
                .dwrite_factory
                .CreateTextLayout(&wide, &fmt, 4096.0, 256.0)
            {
                let mut m = DWRITE_TEXT_METRICS::default();
                if layout.GetMetrics(&mut m).is_ok() {
                    return m.widthIncludingTrailingWhitespace.ceil();
                }
            }
        }
        text.chars().count() as f32 * size * 0.55
    }

    /// Returns a lazily-initialised target for `hwnd`. The underlying Direct2D render
    /// target (and the D3D device it owns, ~6-8 MB each) is only created the first time
    /// the window actually paints, so windows that are never opened cost nothing.
    pub fn create_hwnd_target(&self, hwnd: HWND, width: u32, height: u32) -> Option<WindowTarget> {
        Some(WindowTarget {
            factory: self.d2d_factory.clone(),
            text_params: self.text_params.clone(),
            hwnd,
            size: (width.max(1) as f32, height.max(1) as f32),
            scale: 1.0,
            target: None,
            wic_target: None,
            fresh: true,
            bitmaps: HashMap::new(),
        })
    }

    /// Creates an offscreen WIC-backed Direct2D render target at exact DIP size and scale.
    pub fn create_wic_target(
        &self,
        width_dip: u32,
        height_dip: u32,
        scale: f32,
    ) -> Option<WindowTarget> {
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
        };
        let scale = scale.max(1.0);
        let px_w = ((width_dip.max(1) as f32) * scale).round().max(1.0) as u32;
        let px_h = ((height_dip.max(1) as f32) * scale).round().max(1.0) as u32;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let bmp = wic
                .CreateBitmap(
                    px_w,
                    px_h,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapCacheOnLoad,
                )
                .ok()?;
            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * scale,
                dpiY: 96.0 * scale,
                ..Default::default()
            };
            let rt = self
                .d2d_factory
                .CreateWicBitmapRenderTarget(&bmp, &rt_props)
                .ok()?;
            if let Some(ref p) = self.text_params {
                rt.SetTextAntialiasMode(
                    windows::Win32::Graphics::Direct2D::D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                );
                rt.SetTextRenderingParams(p);
            }
            Some(WindowTarget {
                factory: self.d2d_factory.clone(),
                text_params: self.text_params.clone(),
                hwnd: HWND::default(),
                size: (width_dip.max(1) as f32, height_dip.max(1) as f32),
                scale,
                target: None,
                wic_target: Some((rt, bmp)),
                fresh: true,
                bitmaps: HashMap::new(),
            })
        }
    }
}

/// DPI scale of a window (1.0 = 96 DPI).
pub fn window_scale(hwnd: HWND) -> f32 {
    let dpi = crate::platform::monitors::dpi_override()
        .unwrap_or_else(|| unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) });
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

/// A window's Direct2D target. Sizes are in DIPs: the target's DPI follows the window's
/// monitor, so all drawing code works in device-independent units and stays crisp and
/// correctly sized on 125% / 150% / 200% displays.
pub struct WindowTarget {
    factory: ID2D1Factory1,
    hwnd: HWND,
    /// Client size in DIPs.
    size: (f32, f32),
    text_params: Option<windows::Win32::Graphics::DirectWrite::IDWriteRenderingParams>,
    scale: f32,
    target: Option<ID2D1HwndRenderTarget>,
    wic_target: Option<(ID2D1RenderTarget, IWICBitmap)>,
    /// Set whenever the surface content is undefined (new target, resize, DPI change),
    /// so callers know a partial repaint is not possible.
    fresh: bool,
    bitmaps: HashMap<String, ID2D1Bitmap>,
}

impl WindowTarget {
    /// The render target, created on first use.
    fn pixel_size(&self) -> D2D_SIZE_U {
        D2D_SIZE_U {
            width: (self.size.0 * self.scale).round().max(1.0) as u32,
            height: (self.size.1 * self.scale).round().max(1.0) as u32,
        }
    }

    /// True once after the surface content became undefined; clears the flag.
    pub fn take_fresh(&mut self) -> bool {
        std::mem::replace(&mut self.fresh, false)
    }

    /// DPI scale the target currently renders at.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn rt(&mut self) -> Option<ID2D1RenderTarget> {
        if let Some((ref rt, _)) = self.wic_target {
            return Some(rt.clone());
        }
        let s = window_scale(self.hwnd);
        if (s - self.scale).abs() > 0.001 {
            self.scale = s;
            self.fresh = true;
            if let Some(ref t) = self.target {
                unsafe {
                    t.SetDpi(96.0 * s, 96.0 * s);
                    let _ = t.Resize(&self.pixel_size());
                }
            }
        }
        if self.target.is_none() {
            self.fresh = true;
            unsafe {
                let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0 * self.scale,
                    dpiY: 96.0 * self.scale,
                    ..Default::default()
                };
                let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd: self.hwnd,
                    pixelSize: self.pixel_size(),
                    // Windowed targets are composed by DWM (no tearing), so there is no
                    // need to block the UI thread until vblank on every EndDraw.
                    // RETAIN_CONTENTS lets a window repaint only its dirty region (the
                    // dock redraws just the media card for spectrum frames).
                    presentOptions: windows::Win32::Graphics::Direct2D::D2D1_PRESENT_OPTIONS(
                        D2D1_PRESENT_OPTIONS_IMMEDIATELY.0
                            | windows::Win32::Graphics::Direct2D::D2D1_PRESENT_OPTIONS_RETAIN_CONTENTS.0,
                    ),
                };
                self.target = self
                    .factory
                    .CreateHwndRenderTarget(&rt_props, &hwnd_props)
                    .ok();
                // Transparent (premultiplied) surfaces cannot use ClearType, so text falls
                // back to grayscale antialiasing — with Windows' default zero grayscale
                // contrast that reads thin and blurry on 100% displays. Darken stems.
                if let (Some(ref t), Some(ref p)) = (&self.target, &self.text_params) {
                    t.SetTextAntialiasMode(
                        windows::Win32::Graphics::Direct2D::D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                    );
                    t.SetTextRenderingParams(p);
                }
            }
        }
        self.target
            .as_ref()
            .and_then(|h| windows::core::Interface::cast::<ID2D1RenderTarget>(h).ok())
    }

    /// Reads the offscreen WIC bitmap contents into a straight-alpha RGBA image.
    pub fn to_rgba_image(&self) -> Result<image::RgbaImage, String> {
        let Some((_, ref bmp)) = self.wic_target else {
            return Err("not an offscreen WIC target".into());
        };
        unsafe {
            let (mut w, mut h) = (0u32, 0u32);
            bmp.GetSize(&mut w, &mut h)
                .map_err(|e| format!("WIC GetSize: {e}"))?;
            let rc = WICRect {
                X: 0,
                Y: 0,
                Width: w as i32,
                Height: h as i32,
            };
            let lock = bmp
                .Lock(&rc, WICBitmapLockRead.0 as u32)
                .map_err(|e| format!("WIC Lock: {e}"))?;
            let stride = lock
                .GetStride()
                .map_err(|e| format!("WIC GetStride: {e}"))?;
            let mut buf_sz = 0u32;
            let mut ptr: *mut u8 = std::ptr::null_mut();
            lock.GetDataPointer(&mut buf_sz, &mut ptr)
                .map_err(|e| format!("WIC GetDataPointer: {e}"))?;
            let slice = std::slice::from_raw_parts(ptr, buf_sz as usize);
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in 0..h as usize {
                let src_row = &slice[y * stride as usize..y * stride as usize + (w as usize) * 4];
                let dst_row = &mut rgba[y * (w as usize) * 4..(y + 1) * (w as usize) * 4];
                for x in 0..w as usize {
                    let b = src_row[x * 4];
                    let g = src_row[x * 4 + 1];
                    let r = src_row[x * 4 + 2];
                    let a = src_row[x * 4 + 3];
                    let (ur, ug, ub) = if a == 0 || a == 255 {
                        (r, g, b)
                    } else {
                        let af = a as f32 / 255.0;
                        (
                            ((r as f32 / af).round().clamp(0.0, 255.0)) as u8,
                            ((g as f32 / af).round().clamp(0.0, 255.0)) as u8,
                            ((b as f32 / af).round().clamp(0.0, 255.0)) as u8,
                        )
                    };
                    dst_row[x * 4] = ur;
                    dst_row[x * 4 + 1] = ug;
                    dst_row[x * 4 + 2] = ub;
                    dst_row[x * 4 + 3] = a;
                }
            }
            image::RgbaImage::from_raw(w, h, rgba)
                .ok_or_else(|| "invalid RGBA buffer size".to_string())
        }
    }

    /// Saves the offscreen WIC bitmap contents as a crisp PNG file.
    pub fn save_wic_png(&self, path: &Path) -> Result<(u32, u32), String> {
        let img = self.to_rgba_image()?;
        let (w, h) = (img.width(), img.height());
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        img.save(path).map_err(|e| format!("PNG save: {e}"))?;
        Ok((w, h))
    }

    /// Drops the device-dependent resources (render target + uploaded bitmaps). The next
    /// paint recreates them. Used for rarely shown windows and after device loss.
    pub fn release(&mut self) {
        self.target = None;
        self.bitmaps.clear();
    }

    /// Ends a frame; on device loss (`D2DERR_RECREATE_TARGET`, e.g. after a driver reset
    /// or resume from sleep) the target is released so the next paint starts fresh
    /// instead of leaving the window permanently blank.
    pub fn end_draw(&mut self, rt: &ID2D1RenderTarget) {
        if unsafe { rt.EndDraw(None, None) }.is_err() {
            self.release();
        }
    }

    /// Resizes to a client size given in DIPs.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.size = (width.max(1) as f32, height.max(1) as f32);
        self.scale = window_scale(self.hwnd);
        self.fresh = true;
        if let Some(ref t) = self.target {
            unsafe {
                t.SetDpi(96.0 * self.scale, 96.0 * self.scale);
                let _ = t.Resize(&self.pixel_size());
            }
        }
    }

    pub fn upload_bgra_bitmap(
        &mut self,
        key: &str,
        width: u32,
        height: u32,
        bgra: &[u8],
    ) -> Option<ID2D1Bitmap> {
        if width == 0 || height == 0 || bgra.len() < (width * height * 4) as usize {
            return None;
        }
        if let Some(existing) = self.bitmaps.get(key) {
            return Some(existing.clone());
        }
        if self.bitmaps.len() > 160 {
            self.bitmaps.clear();
        }
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let rt = self.rt()?;
            let bmp = rt
                .CreateBitmap(
                    D2D_SIZE_U { width, height },
                    Some(bgra.as_ptr() as *const c_void),
                    width * 4,
                    &props,
                )
                .ok()?;
            self.bitmaps.insert(key.to_string(), bmp.clone());
            Some(bmp)
        }
    }

    pub fn invalidate_bitmap(&mut self, key: &str) {
        self.bitmaps.remove(key);
    }

    pub fn get_cached_bitmap(&self, key: &str) -> Option<ID2D1Bitmap> {
        self.bitmaps.get(key).cloned()
    }
}

pub fn d2d_color(c: ColorRgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

pub fn d2d_rect(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
    windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

#[derive(Debug, Clone)]
pub struct CachedIconPixels {
    pub width: u32,
    pub height: u32,
    pub bgra_premul: Vec<u8>,
    pub dominant: Option<ColorRgba>,
}

pub struct IconCache {
    entries: HashMap<String, CachedIconPixels>,
    order: VecDeque<String>,
    capacity: usize,
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new(128)
    }
}

impl IconCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            capacity,
        }
    }

    pub fn get_or_load_exe_icon(
        &mut self,
        exe_path: &str,
        override_image: Option<&Path>,
    ) -> Option<&CachedIconPixels> {
        self.get_or_load_app_icon(exe_path, None, override_image)
    }

    pub fn get_or_load_app_icon(
        &mut self,
        exe_path: &str,
        aumid: Option<&str>,
        override_image: Option<&Path>,
    ) -> Option<&CachedIconPixels> {
        let key = if let Some(p) = override_image {
            format!("img:{}", p.to_string_lossy().to_ascii_lowercase())
        } else if let Some(id) = aumid.filter(|s| !s.trim().is_empty()) {
            format!("aumid:{}", id.to_ascii_lowercase())
        } else {
            format!("exe:{}", exe_path.to_ascii_lowercase())
        };

        if !self.entries.contains_key(&key) {
            let loaded = if let Some(img_path) = override_image {
                load_image_file_bgra(img_path)
            } else {
                aumid
                    .filter(|s| !s.trim().is_empty())
                    .and_then(extract_aumid_icon_bgra)
                    .or_else(|| extract_shell_icon_bgra(exe_path))
            };
            let pixels = loaded?;
            if self.order.len() >= self.capacity {
                if let Some(old) = self.order.pop_front() {
                    self.entries.remove(&old);
                }
            }
            self.order.push_back(key.clone());
            self.entries.insert(key.clone(), pixels);
        }
        self.entries.get(&key)
    }
}

pub fn rgba_to_premul_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut bgra = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        let a = px[3] as u32;
        let r = (px[0] as u32 * a) / 255;
        let g = (px[1] as u32 * a) / 255;
        let b = (px[2] as u32 * a) / 255;
        bgra.push(b as u8);
        bgra.push(g as u8);
        bgra.push(r as u8);
        bgra.push(a as u8);
    }
    bgra
}

fn load_image_file_bgra(path: &Path) -> Option<CachedIconPixels> {
    let img = image::open(path).ok()?.thumbnail(64, 64).to_rgba8();
    let (w, h) = img.dimensions();
    let raw = img.into_raw();
    let dominant = crate::theme::icon_pack::extract_dominant_color(&raw, w, h);
    Some(CachedIconPixels {
        width: w,
        height: h,
        bgra_premul: rgba_to_premul_bgra(&raw),
        dominant,
    })
}

/// Icons are cached at this size (premultiplied BGRA): large enough for magnified /
/// 150% docks, small enough to keep the cache at ~64 KB per app.
const ICON_CACHE_PX: u32 = 128;

/// True when the visible pixels only occupy a small top-left area of a large canvas
/// (what Windows returns as a "jumbo" icon for apps without real large artwork).
fn is_padded_small_icon(p: &CachedIconPixels) -> bool {
    let (w, h) = (p.width as usize, p.height as usize);
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut any = false;
    for y in 0..h {
        for x in 0..w {
            if p.bgra_premul[(y * w + x) * 4 + 3] > 8 {
                any = true;
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    !any || (max_x < w / 3 && max_y < h / 3)
}

/// High-quality downscale (premultiplied data resamples correctly as-is).
fn downscale_icon(p: CachedIconPixels, size: u32) -> CachedIconPixels {
    if p.width <= size && p.height <= size {
        return p;
    }
    let Some(img) = image::RgbaImage::from_raw(p.width, p.height, p.bgra_premul.clone()) else {
        return p;
    };
    let small = image::imageops::resize(&img, size, size, image::imageops::FilterType::Lanczos3);
    CachedIconPixels {
        width: size,
        height: size,
        bgra_premul: small.into_raw(),
        dominant: p.dominant,
    }
}

fn extract_shell_icon_bgra(exe_path: &str) -> Option<CachedIconPixels> {
    if exe_path.is_empty() {
        return None;
    }
    unsafe {
        let hpath = HSTRING::from(exe_path);
        // Prefer the 48px "extra large" system image list so icons stay crisp when
        // the dock magnifies them; fall back to the classic 32px large icon.
        let mut sfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            &hpath,
            windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        );
        if res != 0 {
            // 256px "jumbo" icon first: magnified and high-DPI docks draw icons at up
            // to ~90px, where the 48px list looked soft. Apps that ship only small
            // icons get them pasted into the corner of an empty 256px canvas; detect
            // that and fall back to the 48px list.
            if let Ok(list) = SHGetImageList::<IImageList>(SHIL_JUMBO as i32) {
                if let Ok(hicon) = list.GetIcon(sfi.iIcon, ILD_TRANSPARENT.0) {
                    if !hicon.is_invalid() {
                        let pixels = hicon_to_bgra(hicon);
                        let _ = DestroyIcon(hicon);
                        if let Some(px) =
                            pixels.filter(|p| p.width >= 128 && !is_padded_small_icon(p))
                        {
                            return Some(downscale_icon(px, ICON_CACHE_PX));
                        }
                    }
                }
            }
            if let Ok(list) = SHGetImageList::<IImageList>(SHIL_EXTRALARGE as i32) {
                if let Ok(hicon) = list.GetIcon(sfi.iIcon, ILD_TRANSPARENT.0) {
                    if !hicon.is_invalid() {
                        let pixels = hicon_to_bgra(hicon);
                        let _ = DestroyIcon(hicon);
                        if pixels.is_some() {
                            return pixels;
                        }
                    }
                }
            }
        }

        let mut sfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            &hpath,
            windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || sfi.hIcon.is_invalid() {
            return None;
        }
        let pixels = hicon_to_bgra(sfi.hIcon);
        let _ = DestroyIcon(sfi.hIcon);
        pixels
    }
}

fn extract_aumid_icon_bgra(aumid: &str) -> Option<CachedIconPixels> {
    unsafe {
        let shell_path = HSTRING::from(format!("shell:AppsFolder\\{aumid}"));
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&shell_path, None).ok()?;
        let hbmp = factory
            .GetImage(
                SIZE {
                    cx: ICON_CACHE_PX as i32,
                    cy: ICON_CACHE_PX as i32,
                },
                SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY,
            )
            .ok()?;
        let pixels = bitmap_handle_to_bgra(hbmp);
        let _ = DeleteObject(hbmp);
        pixels
    }
}

unsafe fn bitmap_handle_to_bgra(hbmp: HBITMAP) -> Option<CachedIconPixels> {
    if hbmp.0.is_null() {
        return None;
    }
    let hdc = CreateCompatibleDC(None);
    if hdc.0.is_null() {
        return None;
    }
    let mut bm = BITMAP::default();
    let (mut w, mut h) = (32u32, 32u32);
    if GetObjectW(
        hbmp,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut BITMAP as *mut c_void),
    ) > 0
        && bm.bmWidth > 0
        && bm.bmHeight > 0
    {
        w = (bm.bmWidth as u32).min(256);
        h = (bm.bmHeight as u32).min(256);
    }
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    let rows = GetDIBits(
        hdc,
        hbmp,
        0,
        h,
        Some(bgra.as_mut_ptr() as *mut c_void),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    let _ = DeleteDC(hdc);
    if rows == 0 {
        return None;
    }
    let mut rgba = vec![0u8; bgra.len()];
    for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (b, g, r, a) = (px[0], px[1], px[2], px[3]);
        rgba[i * 4] = r;
        rgba[i * 4 + 1] = g;
        rgba[i * 4 + 2] = b;
        rgba[i * 4 + 3] = a;
        let af = a as u32;
        px[0] = ((b as u32 * af) / 255) as u8;
        px[1] = ((g as u32 * af) / 255) as u8;
        px[2] = ((r as u32 * af) / 255) as u8;
    }
    let dominant = crate::theme::icon_pack::extract_dominant_color(&rgba, w, h);
    Some(CachedIconPixels {
        width: w,
        height: h,
        bgra_premul: bgra,
        dominant,
    })
}

unsafe fn hicon_to_bgra(
    hicon: windows::Win32::UI::WindowsAndMessaging::HICON,
) -> Option<CachedIconPixels> {
    let mut icon_info = ICONINFO::default();
    if GetIconInfo(hicon, &mut icon_info).is_err() {
        return None;
    }
    let target_bmp = if !icon_info.hbmColor.0.is_null() {
        icon_info.hbmColor
    } else {
        icon_info.hbmMask
    };
    let out = bitmap_handle_to_bgra(target_bmp);
    if !icon_info.hbmColor.0.is_null() {
        let _ = DeleteObject(icon_info.hbmColor);
    }
    if !icon_info.hbmMask.0.is_null() {
        let _ = DeleteObject(icon_info.hbmMask);
    }
    out
}
