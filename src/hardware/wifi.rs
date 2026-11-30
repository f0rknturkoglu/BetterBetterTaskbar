//! Wi-Fi network list for Quick Settings, through the native WLAN API.
//!
//! Listing reads the adapter's cached scan results (fast, no waiting); `scan()` asks
//! the driver for a fresh scan whose results show up a couple of seconds later.
//! Connecting uses a saved profile; networks without one are handed to the Windows
//! network panel, which owns password entry.

use std::ffi::c_void;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::{
    wlan_connection_mode_profile, WlanCloseHandle, WlanConnect, WlanDisconnect, WlanEnumInterfaces,
    WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WlanScan, DOT11_BSS_TYPE,
    WLAN_AVAILABLE_NETWORK, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_PARAMETERS,
    WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST,
};

const FLAG_CONNECTED: u32 = 0x1;
const FLAG_HAS_PROFILE: u32 = 0x2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetwork {
    pub ssid: String,
    /// Signal quality 0..=100.
    pub signal: u8,
    pub secured: bool,
    pub connected: bool,
    /// Saved profile name ("" = never connected, needs the Windows panel).
    pub profile: String,
    bss_type: i32,
    interface: GUID,
}

impl WifiNetwork {
    pub fn has_profile(&self) -> bool {
        !self.profile.is_empty()
    }

    pub fn preview(ssid: &str, signal: u8, connected: bool) -> Self {
        Self {
            ssid: ssid.to_string(),
            signal,
            secured: true,
            connected,
            profile: ssid.to_string(),
            bss_type: 1,
            interface: GUID::zeroed(),
        }
    }
}

/// An open WLAN client handle plus its interfaces, closed on drop.
struct Wlan {
    handle: HANDLE,
    interfaces: Vec<GUID>,
}

impl Wlan {
    fn open() -> Option<Self> {
        unsafe {
            let mut version = 0u32;
            let mut handle = HANDLE::default();
            if WlanOpenHandle(2, None, &mut version, &mut handle) != 0 {
                return None;
            }
            let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            let mut interfaces = Vec::new();
            if WlanEnumInterfaces(handle, None, &mut list) == 0 && !list.is_null() {
                let n = (*list).dwNumberOfItems as usize;
                let first = std::ptr::addr_of!((*list).InterfaceInfo) as *const WLAN_INTERFACE_INFO;
                for i in 0..n {
                    interfaces.push((*first.add(i)).InterfaceGuid);
                }
                WlanFreeMemory(list as *const c_void);
            }
            Some(Self { handle, interfaces })
        }
    }
}

impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            let _ = WlanCloseHandle(self.handle, None);
        }
    }
}

fn wide_to_string(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

/// Visible networks, one entry per SSID: connected first, then by signal strength.
pub fn list() -> Vec<WifiNetwork> {
    let Some(wlan) = Wlan::open() else {
        return Vec::new();
    };
    let mut out: Vec<WifiNetwork> = Vec::new();
    unsafe {
        for guid in &wlan.interfaces {
            let mut nets: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
            if WlanGetAvailableNetworkList(wlan.handle, guid, 0, None, &mut nets) != 0
                || nets.is_null()
            {
                continue;
            }
            let n = (*nets).dwNumberOfItems as usize;
            let first = std::ptr::addr_of!((*nets).Network) as *const WLAN_AVAILABLE_NETWORK;
            for i in 0..n {
                let net = &*first.add(i);
                let len = (net.dot11Ssid.uSSIDLength as usize).min(32);
                let ssid = String::from_utf8_lossy(&net.dot11Ssid.ucSSID[..len]).into_owned();
                if ssid.trim().is_empty() {
                    continue; // hidden network
                }
                let entry = WifiNetwork {
                    ssid,
                    signal: net.wlanSignalQuality.min(100) as u8,
                    secured: net.bSecurityEnabled.as_bool(),
                    connected: net.dwFlags & FLAG_CONNECTED != 0,
                    profile: if net.dwFlags & FLAG_HAS_PROFILE != 0 {
                        wide_to_string(&net.strProfileName)
                    } else {
                        String::new()
                    },
                    bss_type: net.dot11BssType.0,
                    interface: *guid,
                };
                // The API lists an SSID once per profile; merge them.
                match out.iter_mut().find(|e| e.ssid == entry.ssid) {
                    Some(e) => {
                        e.signal = e.signal.max(entry.signal);
                        e.connected |= entry.connected;
                        if e.profile.is_empty() {
                            e.profile = entry.profile;
                        }
                    }
                    None => out.push(entry),
                }
            }
            WlanFreeMemory(nets as *const c_void);
        }
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal.cmp(&a.signal)));
    out
}

/// Asks every Wi-Fi adapter for a fresh scan (results arrive a few seconds later).
pub fn scan() {
    if let Some(wlan) = Wlan::open() {
        unsafe {
            for guid in &wlan.interfaces {
                let _ = WlanScan(wlan.handle, guid, None, None, None);
            }
        }
    }
}

/// Connects using the network's saved profile. Returns false if that is not possible.
pub fn connect(net: &WifiNetwork) -> bool {
    if !net.has_profile() {
        return false;
    }
    let Some(wlan) = Wlan::open() else {
        return false;
    };
    let profile: Vec<u16> = net
        .profile
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let params = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: PCWSTR(profile.as_ptr()),
        pDot11Ssid: std::ptr::null_mut(),
        pDesiredBssidList: std::ptr::null_mut(),
        dot11BssType: DOT11_BSS_TYPE(net.bss_type),
        dwFlags: 0,
    };
    unsafe { WlanConnect(wlan.handle, &net.interface, &params, None) == 0 }
}

/// Disconnects the adapter that is connected to `net`.
pub fn disconnect(net: &WifiNetwork) -> bool {
    let Some(wlan) = Wlan::open() else {
        return false;
    };
    unsafe { WlanDisconnect(wlan.handle, &net.interface, None) == 0 }
}
