use windows::core::{Interface, PCSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;

pub const LIQUID_GLASS_HLSL: &str = include_str!("../../assets/shaders/liquid_glass.hlsl");

/// Signed-distance-field bevel refraction offset used both on GPU and in pure-Rust tests.
pub fn compute_sdf_refraction_uv(
    uv: (f32, f32),
    size: (f32, f32),
    radius: f32,
    strength: f32,
) -> (f32, f32) {
    let w = size.0.max(2.0);
    let h = size.1.max(2.0);
    let half_x = w * 0.5;
    let half_y = h * 0.5;
    let px = uv.0.clamp(0.0, 1.0) * w - half_x;
    let py = uv.1.clamp(0.0, 1.0) * h - half_y;
    let r = radius.clamp(0.0, half_x.min(half_y));

    let sdf = |x: f32, y: f32| -> f32 {
        let qx = x.abs() - half_x + r;
        let qy = y.abs() - half_y + r;
        qx.max(qy).min(0.0) + ((qx.max(0.0)).powi(2) + (qy.max(0.0)).powi(2)).sqrt() - r
    };

    let dist = sdf(px, py);
    if dist >= 0.0 {
        return (uv.0.clamp(0.0, 1.0), uv.1.clamp(0.0, 1.0));
    }
    let gx = sdf(px + 1.5, py) - sdf(px - 1.5, py);
    let gy = sdf(px, py + 1.5) - sdf(px, py - 1.5);
    let len = (gx * gx + gy * gy).sqrt();
    if len <= 1e-4 {
        return (uv.0.clamp(0.0, 1.0), uv.1.clamp(0.0, 1.0));
    }
    let bevel = (-(-dist).max(0.0) * 0.14).exp();
    let mag = strength.clamp(0.0, 1.0) * bevel * 0.032;
    (
        (uv.0 - (gx / len) * mag).clamp(0.0, 1.0),
        (uv.1 - (gy / len) * mag).clamp(0.0, 1.0),
    )
}

/// Optional D3D11 + DirectComposition GPU engine for Refractive Liquid Glass.
/// Always initializes lazily and falls back to lightweight Direct2D Glass on unsupported GPUs/RDP.
pub struct LiquidGlassEngine {
    pub d3d_device: ID3D11Device,
    pub d3d_ctx: ID3D11DeviceContext,
    pub shader_compiled: bool,
    pub available: bool,
    paused: bool,
}

impl LiquidGlassEngine {
    pub fn try_new(_hwnd: HWND) -> Option<Self> {
        unsafe {
            let mut dev: Option<ID3D11Device> = None;
            let mut ctx: Option<ID3D11DeviceContext> = None;
            let levels = [D3D_FEATURE_LEVEL_11_0];
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )
            .ok()?;

            let d3d_device = dev?;
            let d3d_ctx = ctx?;
            let _dxgi_dev: IDXGIDevice = d3d_device.cast().ok()?;
            let shader_compiled = probe_d3dcompiler_hlsl(LIQUID_GLASS_HLSL);
            Some(Self {
                d3d_device,
                d3d_ctx,
                shader_compiled,
                available: true,
                paused: false,
            })
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn is_active(&self) -> bool {
        self.available && !self.paused
    }
}

unsafe fn probe_d3dcompiler_hlsl(src: &str) -> bool {
    use windows::core::w;
    use windows::Win32::Graphics::Direct3D::ID3DBlob;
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

    let Ok(hmod) = LoadLibraryW(w!("d3dcompiler_47.dll")) else {
        return false;
    };
    let Some(proc_addr) = GetProcAddress(hmod, windows::core::s!("D3DCompile")) else {
        return false;
    };
    let d3d_compile: D3DCompileFn = std::mem::transmute(proc_addr);
    let mut code: Option<ID3DBlob> = None;
    let mut err: Option<ID3DBlob> = None;
    let hr = d3d_compile(
        src.as_ptr() as *const core::ffi::c_void,
        src.len(),
        windows::core::s!("liquid_glass.hlsl"),
        std::ptr::null(),
        std::ptr::null(),
        windows::core::s!("main"),
        windows::core::s!("ps_4_0"),
        1 << 11,
        0,
        &mut code,
        &mut err,
    );
    hr.is_ok() && code.is_some()
}
