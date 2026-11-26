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
    Headset,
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
        raw.extend(poll_pnp_bluetooth_batteries());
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
        dedup.into_values().collect()
    }
}

pub fn infer_device_kind(name: &str) -> WirelessDeviceKind {
    let lower = name.to_ascii_lowercase();
    if lower.contains("headset")
        || lower.contains("headphone")
        || lower.contains("airpods")
        || lower.contains("earbud")
        || lower.contains("buds")
        || lower.contains("wh-")
    {
        WirelessDeviceKind::Headset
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
                    id: format!("bt:{}", name.to_ascii_lowercase()),
                    name,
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
