use crate::platform::shell::open_ms_settings;
use windows::core::w;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY};

#[derive(Debug, Clone, Default)]
pub struct QuickSettingsState {
    pub night_light_on: bool,
    pub wifi_on: bool,
    pub bluetooth_on: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickSettingsAction {
    Networks,
    Bluetooth,
    NightLightSettings,
    Cast,
    AirplaneMode,
    MobileHotspot,
    Accessibility,
    Captions,
    FocusAssist,
    DisplaySettings,
}

pub struct QuickSettingsService;

impl QuickSettingsService {
    pub fn read_state() -> QuickSettingsState {
        QuickSettingsState {
            night_light_on: is_night_light_enabled(),
            wifi_on: is_wifi_connected(),
            bluetooth_on: is_bluetooth_radio_present(),
        }
    }

    pub fn trigger(action: QuickSettingsAction) {
        let uri = match action {
            QuickSettingsAction::Networks => "ms-settings:network-wifi",
            QuickSettingsAction::Bluetooth => "ms-settings:bluetooth",
            QuickSettingsAction::NightLightSettings => "ms-settings:nightlight",
            QuickSettingsAction::Cast => "ms-settings-connectabledevices:devicediscovery",
            QuickSettingsAction::AirplaneMode => "ms-settings:network-airplanemode",
            QuickSettingsAction::MobileHotspot => "ms-settings:network-mobilehotspot",
            QuickSettingsAction::Accessibility => "ms-settings:easeofaccess",
            QuickSettingsAction::Captions => "ms-settings:easeofaccess-closedcaptioning",
            QuickSettingsAction::FocusAssist => "ms-settings:quiethours",
            QuickSettingsAction::DisplaySettings => "ms-settings:display",
        };
        open_ms_settings(uri);
    }
}

const NIGHT_LIGHT_KEY: windows::core::PCWSTR = w!(
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate"
);

/// Turns Windows Night light on/off by editing its CloudStore state blob (the same
/// record the Settings app writes; Windows applies the change immediately).
/// Returns false when the blob is missing or not in the expected shape.
pub fn toggle_night_light() -> bool {
    use windows::Win32::System::Registry::{RegSetKeyValueW, REG_BINARY};
    unsafe {
        let mut buf = [0u8; 512];
        let mut size = buf.len() as u32;
        let ok = RegGetValueW(
            HKEY_CURRENT_USER,
            NIGHT_LIGHT_KEY,
            w!("Data"),
            RRF_RT_REG_BINARY,
            None,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            Some(&mut size),
        );
        let size = size as usize;
        if ok.is_err() || size < 26 {
            return false;
        }
        let data = &buf[..size];
        let enabled = data[18] == 0x15;
        let mut new: Vec<u8> = Vec::with_capacity(size + 2);
        if enabled {
            if !(data[23] == 0x10 && data[24] == 0x00) {
                return false;
            }
            new.extend_from_slice(&data[..23]);
            new.extend_from_slice(&data[25..]);
            new[18] = 0x13;
        } else {
            if data[18] != 0x13 {
                return false;
            }
            new.extend_from_slice(&data[..23]);
            new.extend_from_slice(&[0x10, 0x00]);
            new.extend_from_slice(&data[23..]);
            new[18] = 0x15;
        }
        // Bump the record's timestamp so Windows treats it as a fresh change.
        for b in new.iter_mut().take(15).skip(10) {
            if *b != 0xff {
                *b += 1;
                break;
            }
        }
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            NIGHT_LIGHT_KEY,
            w!("Data"),
            REG_BINARY.0,
            Some(new.as_ptr() as *const core::ffi::c_void),
            new.len() as u32,
        )
        .is_ok()
    }
}

/// Toggles Night light, falling back to its settings page.
pub fn toggle_night_light_or_open_settings() {
    if !toggle_night_light() {
        open_ms_settings("ms-settings:nightlight");
    }
}

pub fn is_night_light_enabled() -> bool {
    unsafe {
        let mut buf = [0u8; 512];
        let mut size = buf.len() as u32;
        let ok = RegGetValueW(
            HKEY_CURRENT_USER,
            NIGHT_LIGHT_KEY,
            w!("Data"),
            RRF_RT_REG_BINARY,
            None,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            Some(&mut size),
        );
        if ok.is_ok() && size > 18 {
            return buf[18] == 0x15;
        }
    }
    false
}

/// Checks if a Wi-Fi (IEEE 802.11) network adapter is currently active and connected.
pub fn is_wifi_connected() -> bool {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
    };
    const IF_TYPE_IEEE80211: u32 = 71;
    const IF_OPER_STATUS_UP: i32 = 1;
    unsafe {
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut size = 16384u32;
        let mut buf = vec![0u8; size as usize];
        let ret = GetAdaptersAddresses(
            0,
            flags,
            None,
            Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut size,
        );
        if ret == 111 && size > 0 && size <= 1024 * 1024 {
            buf.resize(size as usize, 0);
            if GetAdaptersAddresses(
                0,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            ) != 0
            {
                return false;
            }
        } else if ret != 0 {
            return false;
        }
        let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !cur.is_null() {
            let a = &*cur;
            if a.IfType == IF_TYPE_IEEE80211 && a.OperStatus.0 == IF_OPER_STATUS_UP {
                return true;
            }
            cur = a.Next;
        }
    }
    false
}

/// Checks whether a local Bluetooth radio is present and enabled.
pub fn is_bluetooth_radio_present() -> bool {
    use windows::Win32::Devices::Bluetooth::{
        BluetoothFindFirstRadio, BluetoothFindRadioClose, BLUETOOTH_FIND_RADIO_PARAMS,
    };
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    unsafe {
        let params = BLUETOOTH_FIND_RADIO_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
        };
        let mut radio = HANDLE::default();
        if let Ok(find) = BluetoothFindFirstRadio(&params, &mut radio) {
            if !radio.is_invalid() && !radio.0.is_null() {
                let _ = CloseHandle(radio);
            }
            let _ = BluetoothFindRadioClose(find);
            return true;
        }
    }
    false
}
