use crate::config::AppSettings;
use std::collections::BTreeMap;
use std::ffi::c_void;
use windows::core::w;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDevicePropertyW, DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_FriendlyName, DEVPROPKEY, DEVPROPTYPE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Input::XboxController::{
    BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL_EMPTY, BATTERY_LEVEL_FULL, BATTERY_LEVEL_LOW,
    BATTERY_LEVEL_MEDIUM, BATTERY_TYPE_DISCONNECTED, BATTERY_TYPE_WIRED,
    XINPUT_BATTERY_INFORMATION,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WirelessDeviceKind {
    /// Over-ear / on-ear headphones and headsets.
    Headset,
    /// In-ear true-wireless buds.
    Earbuds,
    Speaker,
    Mouse,
    Keyboard,
    Controller,
    Watch,
    Phone,
    Other,
}

#[derive(Debug, Clone)]
pub struct WirelessDeviceBattery {
    pub id: String,
    pub name: String,
    pub percent: u8,
    pub kind: WirelessDeviceKind,
    pub is_low: bool,
}

pub struct WirelessBatteryAggregator;

impl WirelessBatteryAggregator {
    pub fn poll(settings: &AppSettings) -> Vec<WirelessDeviceBattery> {
        let mut raw = Vec::new();
        // Windows keeps a paired device's battery node "present" after it disconnects and
        // keeps answering with the last level it saw, so yesterday's headphones would
        // show as connected forever. Drop nodes whose paired device is not connected.
        let paired = crate::hardware::bluetooth_devices::list_paired();
        raw.extend(
            poll_pnp_bluetooth_batteries()
                .into_iter()
                .filter(|d| battery_node_is_connected(&d.name, &paired)),
        );
        raw.extend(poll_xinput_batteries());

        let mut dedup: BTreeMap<String, WirelessDeviceBattery> = BTreeMap::new();
        for mut dev in raw {
            if settings
                .ignored_wireless_devices
                .iter()
                .any(|ig| ig.eq_ignore_ascii_case(&dev.id) || ig.eq_ignore_ascii_case(&dev.name))
            {
                continue;
            }
            if let Some(alias) = settings.wireless_device_aliases.get(&dev.id) {
                if !alias.trim().is_empty() {
                    dev.name = alias.clone();
                }
            }
            dev.is_low = settings.wireless_battery_low_threshold > 0
                && dev.percent <= settings.wireless_battery_low_threshold as u8;
            dedup.entry(dev.id.clone()).or_insert(dev);
        }
        // One headset often reports through two profile nodes (Hands-Free + Stereo):
        // after name cleaning they look identical, so keep one per device name.
        let mut seen = std::collections::HashSet::new();
        dedup
            .into_values()
            .filter(|d| seen.insert(d.name.to_lowercase()))
            .collect()
    }
}

/// Whether a battery node named `name` (already cleaned) belongs to a connected device.
/// Nodes that match no classic paired device (BLE peripherals) are kept: their node
/// disappears by itself when they disconnect.
pub fn battery_node_is_connected(
    name: &str,
    paired: &[crate::hardware::bluetooth_devices::BtDevice],
) -> bool {
    let key = name.trim().to_lowercase();
    let mut matched = false;
    for dev in paired {
        let dn = dev.name.trim().to_lowercase();
        if dn.is_empty() {
            continue;
        }
        if dn == key || key.starts_with(&dn) || dn.starts_with(&key) {
            if dev.connected {
                return true;
            }
            matched = true;
        }
    }
    !matched
}

/// Windows names Bluetooth battery nodes after the *profile* ("soundcore Q30
/// Hands-Free AG"); show the device name ("soundcore Q30").
pub fn clean_device_name(name: &str) -> String {
    const SUFFIXES: [&str; 6] = [
        " hands-free ag",
        " hands-free",
        " handsfree",
        " avrcp transport",
        " a2dp",
        " stereo",
    ];
    let mut out = name.trim().to_string();
    loop {
        let lower = out.to_lowercase();
        match SUFFIXES.iter().find(|s| lower.ends_with(*s)) {
            Some(s) => {
                let keep = out.len() - s.len();
                out.truncate(keep);
                out = out.trim_end().to_string();
            }
            None => break,
        }
    }
    if out.is_empty() {
        name.trim().to_string()
    } else {
        out
    }
}

pub fn infer_device_kind(name: &str) -> WirelessDeviceKind {
    let lower = name.to_ascii_lowercase();
    let any = |keys: &[&str]| keys.iter().any(|k| lower.contains(k));
    // Earbuds first: "Galaxy Buds" must not fall through to the phone rule below.
    if lower.contains("airpods max") {
        WirelessDeviceKind::Headset
    } else if any(&[
        "airpods",
        "earbud",
        "buds",
        "wf-",
        "liberty",
        "freebuds",
        "pixel buds",
        "beats fit",
        "powerbeats",
        "jabra elite",
        "tws",
    ]) {
        WirelessDeviceKind::Earbuds
    } else if any(&[
        "headset",
        "headphone",
        "wh-",
        "airpods max",
        "soundcore q",
        "soundcore life q",
        "soundcore space",
        "quietcomfort",
        "qc35",
        "qc45",
        "momentum",
        "studio",
        "solo",
        "hands-free",
        "handsfree",
        "arctis",
        "hyperx cloud",
        "blackshark",
        "kraken",
    ]) {
        WirelessDeviceKind::Headset
    } else if any(&[
        "speaker",
        "soundlink",
        "flip",
        "charge",
        "boombox",
        "boom",
        "megaboom",
        "go 3",
        "soundcore motion",
        "soundcore boom",
        "srs-",
    ]) {
        WirelessDeviceKind::Speaker
    } else if lower.contains("mouse") || lower.contains("viper") || lower.contains("superlight") {
        WirelessDeviceKind::Mouse
    } else if lower.contains("keyboard") || lower.contains("keychron") {
        WirelessDeviceKind::Keyboard
    } else if lower.contains("controller") || lower.contains("xbox") || lower.contains("dualsense")
    {
        WirelessDeviceKind::Controller
    } else if lower.contains("watch") {
        WirelessDeviceKind::Watch
    } else if lower.contains("phone") || lower.contains("iphone") || lower.contains("galaxy") {
        WirelessDeviceKind::Phone
    } else {
        WirelessDeviceKind::Other
    }
}

fn poll_pnp_bluetooth_batteries() -> Vec<WirelessDeviceBattery> {
    let mut out = Vec::new();
    // DEVPKEY_Bluetooth_Battery: {104EA319-6EE2-4701-BD47-8DDBF425BBE5}, pid 2
    const PKEY_BT_BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: windows::core::GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };

    unsafe {
        let Ok(hdev) = SetupDiGetClassDevsW(None, None, None, DIGCF_ALLCLASSES | DIGCF_PRESENT)
        else {
            return out;
        };
        let mut idx = 0u32;
        loop {
            let mut info = SP_DEVINFO_DATA {
                cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInfo(hdev, idx, &mut info).is_err() {
                break;
            }
            idx += 1;

            let mut prop_type = DEVPROPTYPE::default();
            let mut bat_val: u8 = 0;
            let mut req_size = 0u32;
            if SetupDiGetDevicePropertyW(
                hdev,
                &info,
                &PKEY_BT_BATTERY,
                &mut prop_type,
                Some(std::slice::from_mut(&mut bat_val)),
                Some(&mut req_size),
                0,
            )
            .is_ok()
            {
                let mut name_buf = [0u8; 512];
                let mut name_type = DEVPROPTYPE::default();
                let mut name_req = 0u32;
                let name = if SetupDiGetDevicePropertyW(
                    hdev,
                    &info,
                    &DEVPKEY_Device_FriendlyName,
                    &mut name_type,
                    Some(&mut name_buf),
                    Some(&mut name_req),
                    0,
                )
                .is_ok()
                {
                    let wide = std::slice::from_raw_parts(
                        name_buf.as_ptr() as *const u16,
                        (name_req as usize / 2).min(name_buf.len() / 2),
                    );
                    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
                    String::from_utf16_lossy(&wide[..end])
                } else {
                    format!("Bluetooth Device {}", info.DevInst)
                };

                let kind = infer_device_kind(&name);
                out.push(WirelessDeviceBattery {
                    // The id keeps the raw node name (aliases / ignore lists use it).
                    id: format!("bt:{}", name.to_ascii_lowercase()),
                    name: clean_device_name(&name),
                    percent: bat_val.min(100),
                    kind,
                    is_low: false,
                });
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(hdev);
    }
    out
}

fn poll_xinput_batteries() -> Vec<WirelessDeviceBattery> {
    let mut out = Vec::new();
    type XInputGetBatFn =
        unsafe extern "system" fn(u32, u8, *mut XINPUT_BATTERY_INFORMATION) -> u32;
    unsafe {
        let Ok(hmod) = LoadLibraryW(w!("xinput1_4.dll")) else {
            return out;
        };
        let Some(proc) = GetProcAddress(hmod, windows::core::s!("XInputGetBatteryInformation"))
        else {
            return out;
        };
        let func: XInputGetBatFn = std::mem::transmute::<_, XInputGetBatFn>(proc as *const c_void);
        for user in 0..4u32 {
            let mut info = XINPUT_BATTERY_INFORMATION::default();
            if func(user, BATTERY_DEVTYPE_GAMEPAD.0, &mut info) == 0
                && info.BatteryType != BATTERY_TYPE_DISCONNECTED
                && info.BatteryType != BATTERY_TYPE_WIRED
            {
                let pct = match info.BatteryLevel {
                    BATTERY_LEVEL_EMPTY => 10,
                    BATTERY_LEVEL_LOW => 30,
                    BATTERY_LEVEL_MEDIUM => 65,
                    BATTERY_LEVEL_FULL => 95,
                    _ => 50,
                };
                out.push(WirelessDeviceBattery {
                    id: format!("xinput:{user}"),
                    name: format!("Xbox Controller {}", user + 1),
                    percent: pct,
                    kind: WirelessDeviceKind::Controller,
                    is_low: false,
                });
            }
        }
    }
    out
}
