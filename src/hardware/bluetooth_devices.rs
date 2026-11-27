//! Paired Bluetooth devices for Quick Settings.
//!
//! Lists remembered (paired) classic Bluetooth devices with their connection state;
//! the device kind comes from the Bluetooth class-of-device, refined by the name.
//! Audio devices (headphones, speakers) are connected / disconnected the way the
//! Windows "Connect" button does it: by switching their audio services on or off.
//! This can take a few seconds, so callers run it off the UI thread.

use crate::hardware::wireless_battery::{infer_device_kind, WirelessDeviceKind};
use windows::core::GUID;
use windows::Win32::Devices::Bluetooth::{
    BluetoothFindDeviceClose, BluetoothFindFirstDevice, BluetoothFindNextDevice,
    BluetoothSetServiceState, BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS,
};
use windows::Win32::Foundation::{BOOL, HANDLE};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtDevice {
    pub name: String,
    pub address: u64,
    pub connected: bool,
    pub kind: WirelessDeviceKind,
    /// Headphones / speakers: connectable from Quick Settings.
    pub is_audio: bool,
    class_of_device: u32,
}

impl BtDevice {
    /// A device record for tests and previews.
    pub fn named(name: &str, connected: bool) -> Self {
        Self {
            name: name.to_string(),
            address: 0,
            connected,
            kind: infer_device_kind(name),
            is_audio: true,
            class_of_device: 0,
        }
    }
}

const BLUETOOTH_SERVICE_DISABLE: u32 = 0;
const BLUETOOTH_SERVICE_ENABLE: u32 = 1;

/// Audio sink, hands-free, headset and remote-control (AVRCP) profiles.
const AUDIO_SERVICES: [GUID; 4] = [
    GUID::from_u128(0x0000110b_0000_1000_8000_00805f9b34fb),
    GUID::from_u128(0x0000111e_0000_1000_8000_00805f9b34fb),
    GUID::from_u128(0x00001108_0000_1000_8000_00805f9b34fb),
    GUID::from_u128(0x0000110e_0000_1000_8000_00805f9b34fb),
];

/// Device kind from the class-of-device field (major / minor device class).
fn kind_from_class(cod: u32) -> Option<WirelessDeviceKind> {
    let major = (cod >> 8) & 0x1F;
    let minor = (cod >> 2) & 0x3F;
    Some(match major {
        0x02 => WirelessDeviceKind::Phone,
        0x04 => match minor {
            0x05 | 0x07 | 0x08 | 0x0A => WirelessDeviceKind::Speaker,
            _ => WirelessDeviceKind::Headset,
        },
        0x05 => match (minor >> 4, minor & 0x0F) {
            (_, 0x01) | (_, 0x02) => WirelessDeviceKind::Controller,
            (0x01, _) | (0x03, _) => WirelessDeviceKind::Keyboard,
            (0x02, _) => WirelessDeviceKind::Mouse,
            _ => return None,
        },
        0x07 => WirelessDeviceKind::Watch,
        _ => return None,
    })
}

fn search_params() -> BLUETOOTH_DEVICE_SEARCH_PARAMS {
    BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: BOOL(1),
        fReturnRemembered: BOOL(1),
        fReturnUnknown: BOOL(0),
        fReturnConnected: BOOL(1),
        fIssueInquiry: BOOL(0), // no radio inquiry: instant, no discovery traffic
        cTimeoutMultiplier: 0,
        hRadio: HANDLE::default(),
    }
}

fn find_all() -> Vec<BLUETOOTH_DEVICE_INFO> {
    let mut out = Vec::new();
    unsafe {
        let params = search_params();
        let mut info = BLUETOOTH_DEVICE_INFO {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
            ..Default::default()
        };
        let Ok(find) = BluetoothFindFirstDevice(&params, &mut info) else {
            return out;
        };
        loop {
            out.push(info);
            info = BLUETOOTH_DEVICE_INFO {
                dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
                ..Default::default()
            };
            if BluetoothFindNextDevice(find, &mut info).is_err() {
                break;
            }
        }
        let _ = BluetoothFindDeviceClose(find);
    }
    out
}

/// Paired devices: connected first, then by name.
pub fn list_paired() -> Vec<BtDevice> {
    let mut out: Vec<BtDevice> = find_all()
        .into_iter()
        .filter(|i| i.fRemembered.as_bool() || i.fAuthenticated.as_bool())
        .map(|i| {
            let end = i
                .szName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(i.szName.len());
            let name = String::from_utf16_lossy(&i.szName[..end]);
            let cod = i.ulClassofDevice;
            // Earbuds vs. over-ear is not in the class field; the name tells.
            let by_name = infer_device_kind(&name);
            let kind = match (kind_from_class(cod), by_name) {
                (Some(WirelessDeviceKind::Headset), WirelessDeviceKind::Earbuds) => {
                    WirelessDeviceKind::Earbuds
                }
                (Some(k), _) => k,
                (None, k) => k,
            };
            BtDevice {
                name,
                address: unsafe { i.Address.Anonymous.ullLong },
                connected: i.fConnected.as_bool(),
                kind,
                is_audio: (cod >> 8) & 0x1F == 0x04,
                class_of_device: cod,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

/// Connects (enables) or disconnects (disables) an audio device's audio services.
/// Blocking for up to a few seconds. Returns true if any service changed state.
pub fn set_audio_connected(address: u64, connect: bool) -> bool {
    let Some(info) = find_all()
        .into_iter()
        .find(|i| unsafe { i.Address.Anonymous.ullLong } == address)
    else {
        return false;
    };
    let flag = if connect {
        BLUETOOTH_SERVICE_ENABLE
    } else {
        BLUETOOTH_SERVICE_DISABLE
    };
    let mut any = false;
    for svc in &AUDIO_SERVICES {
        // Services a device does not offer just fail; that is expected.
        if unsafe { BluetoothSetServiceState(None, &info, svc, flag) } == 0 {
            any = true;
        }
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_of_device_kinds() {
        // Major 0x04 (audio/video), minor 0x06 headphones.
        assert_eq!(
            kind_from_class((0x04 << 8) | (0x06 << 2)),
            Some(WirelessDeviceKind::Headset)
        );
        // Minor 0x05 loudspeaker.
        assert_eq!(
            kind_from_class((0x04 << 8) | (0x05 << 2)),
            Some(WirelessDeviceKind::Speaker)
        );
        // Peripheral, pointing device.
        assert_eq!(
            kind_from_class((0x05 << 8) | (0x20 << 2)),
            Some(WirelessDeviceKind::Mouse)
        );
        // Peripheral, keyboard.
        assert_eq!(
            kind_from_class((0x05 << 8) | (0x10 << 2)),
            Some(WirelessDeviceKind::Keyboard)
        );
        // Peripheral, gamepad.
        assert_eq!(
            kind_from_class((0x05 << 8) | (0x02 << 2)),
            Some(WirelessDeviceKind::Controller)
        );
        assert_eq!(kind_from_class(0x02 << 8), Some(WirelessDeviceKind::Phone));
        assert_eq!(kind_from_class(0), None);
    }
}
