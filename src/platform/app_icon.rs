use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, LoadIconW, HICON, IDI_APPLICATION, LR_DEFAULTCOLOR,
};

const APP_ICO_BYTES: &[u8] = include_bytes!("../../assets/bbtaskbar.ico");

static ICON_CACHE: OnceLock<Mutex<HashMap<u32, usize>>> = OnceLock::new();

/// Loads the embedded BetterBetterTaskBar (BBTaskbar) application icon at `desired_px` (e.g. 16 or 32).
pub fn load_app_hicon(desired_px: u32) -> HICON {
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(&raw) = guard.get(&desired_px) {
            return HICON(raw as *mut core::ffi::c_void);
        }
    }

    let hicon = decode_ico_entry(APP_ICO_BYTES, desired_px)
        .unwrap_or_else(|| unsafe { LoadIconW(None, IDI_APPLICATION).unwrap_or_default() });

    if !hicon.0.is_null() {
        if let Ok(mut guard) = cache.lock() {
            guard.insert(desired_px, hicon.0 as usize);
        }
    }
    hicon
}

fn decode_ico_entry(ico: &[u8], desired_px: u32) -> Option<HICON> {
    if ico.len() < 6 || ico[0] != 0 || ico[1] != 0 || ico[2] != 1 || ico[3] != 0 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if count == 0 || ico.len() < 6 + count * 16 {
        return None;
    }

    let mut best: Option<(u32, usize, usize)> = None;
    for i in 0..count {
        let base = 6 + i * 16;
        let w = if ico[base] == 0 {
            256u32
        } else {
            ico[base] as u32
        };
        let bytes_in_res =
            u32::from_le_bytes([ico[base + 8], ico[base + 9], ico[base + 10], ico[base + 11]])
                as usize;
        let offset = u32::from_le_bytes([
            ico[base + 12],
            ico[base + 13],
            ico[base + 14],
            ico[base + 15],
        ]) as usize;
        if offset
            .checked_add(bytes_in_res)
            .is_none_or(|end| end > ico.len())
        {
            continue;
        }
        let diff = w.abs_diff(desired_px);
        if best.is_none_or(|(bdiff, _, _)| diff < bdiff) {
            best = Some((diff, offset, bytes_in_res));
        }
    }

    let (_, offset, size) = best?;
    let slice = &ico[offset..offset + size];
    unsafe {
        CreateIconFromResourceEx(
            slice,
            true,
            0x0003_0000,
            desired_px as i32,
            desired_px as i32,
            LR_DEFAULTCOLOR,
        )
        .ok()
        .filter(|h| !h.0.is_null())
    }
}
