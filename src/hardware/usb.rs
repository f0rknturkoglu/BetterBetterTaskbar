use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW,
    GetVolumeInformationW, FILE_GENERIC_READ, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;

const DRIVE_REMOVABLE: u32 = 2;
const FSCTL_LOCK_VOLUME: u32 = 0x0009_0018;
const FSCTL_DISMOUNT_VOLUME: u32 = 0x0009_0020;
const IOCTL_STORAGE_EJECT_MEDIA: u32 = 0x002D_4808;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RemovableDrive {
    pub letter: char,
    pub label: String,
    pub volume_name: String,
    pub free_gb: f64,
    pub total_gb: f64,
}

pub fn list_removable_usb_drives() -> Vec<RemovableDrive> {
    let mut out = Vec::new();
    unsafe {
        let mut buf = [0u16; 256];
        let len = GetLogicalDriveStringsW(Some(&mut buf)) as usize;
        let mut i = 0;
        while i < len {
            let end = buf[i..len].iter().position(|&c| c == 0).unwrap_or(0);
            if end == 0 {
                break;
            }
            let root = &buf[i..i + end + 1];
            if GetDriveTypeW(PCWSTR(root.as_ptr())) == DRIVE_REMOVABLE {
                let s = String::from_utf16_lossy(&buf[i..i + end]);
                if let Some(ch) = s.chars().next() {
                    let upper = ch.to_ascii_uppercase();
                    if !matches!(upper, 'A' | 'B') {
                        let mut vname = [0u16; 128];
                        let volume_name = if GetVolumeInformationW(
                            PCWSTR(root.as_ptr()),
                            Some(&mut vname),
                            None,
                            None,
                            None,
                            None,
                        )
                        .is_ok()
                        {
                            let vlen = vname.iter().position(|&c| c == 0).unwrap_or(vname.len());
                            String::from_utf16_lossy(&vname[..vlen]).trim().to_string()
                        } else {
                            String::new()
                        };
                        let (mut free_avail, mut total, mut free_tot) = (0u64, 0u64, 0u64);
                        let (free_gb, total_gb) = if GetDiskFreeSpaceExW(
                            PCWSTR(root.as_ptr()),
                            Some(&mut free_avail),
                            Some(&mut total),
                            Some(&mut free_tot),
                        )
                        .is_ok()
                            && total > 0
                        {
                            let gb = 1024.0 * 1024.0 * 1024.0;
                            (free_avail as f64 / gb, total as f64 / gb)
                        } else {
                            (0.0, 0.0)
                        };
                        out.push(RemovableDrive {
                            letter: upper,
                            label: format!("{upper}:"),
                            volume_name,
                            free_gb,
                            total_gb,
                        });
                    }
                }
            }
            i += end + 1;
        }
    }
    out
}

pub fn eject_usb_drive(letter: char) -> bool {
    unsafe {
        let path = HSTRING::from(format!("\\\\.\\{}:", letter.to_ascii_uppercase()));
        let Ok(handle) = CreateFileW(
            &path,
            FILE_GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        ) else {
            return false;
        };
        let mut bytes = 0u32;
        let _ = DeviceIoControl(
            handle,
            FSCTL_LOCK_VOLUME,
            None,
            0,
            None,
            0,
            Some(&mut bytes),
            None,
        );
        let _ = DeviceIoControl(
            handle,
            FSCTL_DISMOUNT_VOLUME,
            None,
            0,
            None,
            0,
            Some(&mut bytes),
            None,
        );
        let ok = DeviceIoControl(
            handle,
            IOCTL_STORAGE_EJECT_MEDIA,
            None,
            0,
            None,
            0,
            Some(&mut bytes),
            None,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        ok
    }
}
