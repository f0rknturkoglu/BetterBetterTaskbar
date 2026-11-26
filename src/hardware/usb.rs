use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDriveTypeW, GetLogicalDriveStringsW, FILE_GENERIC_READ, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;

const DRIVE_REMOVABLE: u32 = 2;
const FSCTL_LOCK_VOLUME: u32 = 0x0009_0018;
const FSCTL_DISMOUNT_VOLUME: u32 = 0x0009_0020;
const IOCTL_STORAGE_EJECT_MEDIA: u32 = 0x002D_4808;

#[derive(Debug, Clone)]
pub struct RemovableDrive {
    pub letter: char,
    pub label: String,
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
                    if !matches!(ch.to_ascii_uppercase(), 'A' | 'B') {
                        out.push(RemovableDrive {
                            letter: ch.to_ascii_uppercase(),
                            label: format!("{}:", ch.to_ascii_uppercase()),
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
