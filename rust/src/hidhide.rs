//! 直接通过 HidHide 官方 IOCTL 接口控制驱动，不依赖 HidHideCLI.exe 或图形客户端。
//!
//! HidHide 内核过滤驱动暴露 `\\.\HidHide` 控制设备，普通权限即可打开并通过
//! `DeviceIoControl` 读写隐藏列表（设备实例路径）、应用白名单（DOS 设备路径）
//! 以及全局隐藏开关，无需管理员权限，也不会弹出 UAC。
//!
//! 驱动本身由 Inno Setup 安装包一次性安装；本模块按官方 `HidHideIoctlContract.h`
//! 与 `HidHideCLI` 的协议实现读写。

/// 随安装包内置的 HidHide 版本。
pub const HIDHIDE_VERSION: &str = "1.5.230";

#[cfg(windows)]
mod win {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr;

    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_MORE_DATA, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FindFirstVolumeW, FindNextVolumeW, FindVolumeClose,
        GetVolumeNameForVolumeMountPointW, GetVolumePathNamesForVolumeNameW, QueryDosDeviceW,
        FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    const CONTROL_DEVICE: &str = r"\\.\HidHide";
    const MAX_PATH_WCHAR: usize = 32768;

    // CTL_CODE(32769, 2048..2055, METHOD_BUFFERED, FILE_READ_DATA)
    const IOCTL_GET_WHITELIST: u32 = 0x8001_6000;
    const IOCTL_SET_WHITELIST: u32 = 0x8001_6004;
    const IOCTL_GET_BLACKLIST: u32 = 0x8001_6008;
    const IOCTL_SET_BLACKLIST: u32 = 0x8001_600C;
    const IOCTL_GET_ACTIVE: u32 = 0x8001_6010;
    const IOCTL_SET_ACTIVE: u32 = 0x8001_6014;
    const IOCTL_GET_WLINVERSE: u32 = 0x8001_6018;
    const IOCTL_SET_WLINVERSE: u32 = 0x8001_601C;

    fn wide(value: &str) -> Vec<u16> {
        OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn u16_to_string(buffer: &[u16]) -> String {
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    }

    /// 解析双 NUL 结尾的宽字符串数组。
    pub(super) fn parse_multi_string(buffer: &[u16]) -> Vec<String> {
        let mut items = Vec::new();
        let mut start = 0;
        for (index, &unit) in buffer.iter().enumerate() {
            if unit == 0 {
                if index > start {
                    items.push(String::from_utf16_lossy(&buffer[start..index]));
                }
                start = index + 1;
            }
        }
        items
    }

    /// 编码为双 NUL 结尾的宽字符串数组。
    pub(super) fn encode_multi_string(items: &[String]) -> Vec<u16> {
        let mut buffer = Vec::new();
        for item in items {
            buffer.extend(item.encode_utf16());
            buffer.push(0);
        }
        buffer.push(0);
        buffer
    }

    struct Device(HANDLE);

    impl Device {
        fn open() -> Result<Self, String> {
            let path = wide(CONTROL_DEVICE);
            // SAFETY: opens the documented HidHide control device with valid pointers.
            let handle = unsafe {
                CreateFileW(
                    path.as_ptr(),
                    GENERIC_READ,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    ptr::null(),
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    ptr::null_mut(),
                )
            };
            if handle == INVALID_HANDLE_VALUE {
                return Err(format!(
                    "无法打开 HidHide 控制设备（错误 {}），请确认驱动已安装",
                    unsafe { GetLastError() }
                ));
            }
            Ok(Self(handle))
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    fn ioctl_error(code: u32) -> String {
        format!("HidHide IOCTL 0x{code:08X} 失败（错误 {}）", unsafe {
            GetLastError()
        })
    }

    unsafe fn get_bool(handle: HANDLE, code: u32) -> Result<bool, String> {
        let mut value: u8 = 0;
        let mut returned = 0u32;
        if DeviceIoControl(
            handle,
            code,
            ptr::null(),
            0,
            &mut value as *mut u8 as *mut _,
            1,
            &mut returned,
            ptr::null_mut(),
        ) == 0
        {
            return Err(ioctl_error(code));
        }
        Ok(value != 0)
    }

    unsafe fn set_bool(handle: HANDLE, code: u32, value: bool) -> Result<(), String> {
        let value: u8 = if value { 1 } else { 0 };
        let mut returned = 0u32;
        if DeviceIoControl(
            handle,
            code,
            &value as *const u8 as *const _,
            1,
            ptr::null_mut(),
            0,
            &mut returned,
            ptr::null_mut(),
        ) == 0
        {
            return Err(ioctl_error(code));
        }
        Ok(())
    }

    unsafe fn get_multi_string(handle: HANDLE, code: u32) -> Result<Vec<String>, String> {
        let mut needed = 0u32;
        if DeviceIoControl(
            handle,
            code,
            ptr::null(),
            0,
            ptr::null_mut(),
            0,
            &mut needed,
            ptr::null_mut(),
        ) == 0
        {
            return Err(ioctl_error(code));
        }
        if needed == 0 {
            return Ok(Vec::new());
        }
        let mut buffer = vec![0u16; (needed as usize) / 2 + 2];
        let mut returned = 0u32;
        if DeviceIoControl(
            handle,
            code,
            ptr::null(),
            0,
            buffer.as_mut_ptr().cast(),
            (buffer.len() * 2) as u32,
            &mut returned,
            ptr::null_mut(),
        ) == 0
        {
            return Err(ioctl_error(code));
        }
        Ok(parse_multi_string(&buffer))
    }

    unsafe fn set_multi_string(handle: HANDLE, code: u32, items: &[String]) -> Result<(), String> {
        let buffer = encode_multi_string(items);
        let mut returned = 0u32;
        if DeviceIoControl(
            handle,
            code,
            buffer.as_ptr().cast(),
            (buffer.len() * 2) as u32,
            ptr::null_mut(),
            0,
            &mut returned,
            ptr::null_mut(),
        ) == 0
        {
            return Err(ioctl_error(code));
        }
        Ok(())
    }

    /// 把卷设备路径与相对路径拼成 HidHide 使用的完整 DOS 路径。
    pub(super) fn join_dos_device_path(dos_device: &str, rest: &str) -> String {
        let rest = rest.strip_prefix('\\').unwrap_or(rest);
        format!("{dos_device}\\{rest}")
    }

    /// 将普通文件路径转换为 HidHide 白名单使用的 DOS 设备路径
    /// （例如 `C:\Program Files\App\app.exe` → `\Device\HarddiskVolume3\Program Files\App\app.exe`）。
    fn file_name_to_full_image_name(file: &Path) -> Result<String, String> {
        let file_text = file.to_string_lossy();
        let file_text = file_text.strip_prefix(r"\\?\").unwrap_or(&file_text);

        let mut volume = vec![0u16; MAX_PATH_WCHAR];
        let find = unsafe { FindFirstVolumeW(volume.as_mut_ptr(), volume.len() as u32) };
        if find == INVALID_HANDLE_VALUE {
            return Err(format!("枚举磁盘卷失败（错误 {}）", unsafe {
                GetLastError()
            }));
        }
        let mut best_mount: Option<String> = None;
        loop {
            let mut paths = vec![0u16; MAX_PATH_WCHAR];
            let mut needed = 0u32;
            let ok = unsafe {
                GetVolumePathNamesForVolumeNameW(
                    volume.as_ptr(),
                    paths.as_mut_ptr(),
                    paths.len() as u32,
                    &mut needed,
                )
            };
            if ok != 0 || unsafe { GetLastError() } == ERROR_MORE_DATA {
                for mount in parse_multi_string(&paths) {
                    if file_text.starts_with(&mount)
                        && best_mount
                            .as_ref()
                            .is_none_or(|best| mount.len() > best.len())
                    {
                        best_mount = Some(mount);
                    }
                }
            }
            if unsafe { FindNextVolumeW(find, volume.as_mut_ptr(), volume.len() as u32) } == 0 {
                break;
            }
        }
        unsafe { FindVolumeClose(find) };

        let mount = best_mount.ok_or_else(|| format!("无法定位程序所在磁盘卷：{file_text}"))?;
        let mut volume_name = vec![0u16; MAX_PATH_WCHAR];
        if unsafe {
            GetVolumeNameForVolumeMountPointW(
                wide(&mount).as_ptr(),
                volume_name.as_mut_ptr(),
                volume_name.len() as u32,
            )
        } == 0
        {
            return Err(format!("查询卷名失败（错误 {}）", unsafe {
                GetLastError()
            }));
        }
        let volume_text = u16_to_string(&volume_name);
        let dos_volume = volume_text
            .strip_prefix(r"\\?\")
            .and_then(|value| value.strip_suffix('\\'))
            .ok_or_else(|| format!("无法解析卷名：{volume_text}"))?;
        let mut target = vec![0u16; MAX_PATH_WCHAR];
        if unsafe {
            QueryDosDeviceW(
                wide(dos_volume).as_ptr(),
                target.as_mut_ptr(),
                target.len() as u32,
            )
        } == 0
        {
            return Err(format!("QueryDosDeviceW 失败（错误 {}）", unsafe {
                GetLastError()
            }));
        }
        let dos_device = u16_to_string(&target);
        Ok(join_dos_device_path(&dos_device, &file_text[mount.len()..]))
    }

    pub fn hiding_ready() -> Result<(), String> {
        let device = Device::open()?;
        unsafe { get_bool(device.0, IOCTL_GET_ACTIVE) }.map(|_| ())
    }

    pub fn enable(app_path: &Path) -> Result<(), String> {
        let device = Device::open()?;
        let full = file_name_to_full_image_name(app_path)?;
        unsafe {
            if get_bool(device.0, IOCTL_GET_WLINVERSE)? {
                set_bool(device.0, IOCTL_SET_WLINVERSE, false)?;
            }
            let mut whitelist = get_multi_string(device.0, IOCTL_GET_WHITELIST)?;
            if !whitelist
                .iter()
                .any(|entry| entry.eq_ignore_ascii_case(&full))
            {
                whitelist.push(full);
                set_multi_string(device.0, IOCTL_SET_WHITELIST, &whitelist)?;
            }
            if !get_bool(device.0, IOCTL_GET_ACTIVE)? {
                set_bool(device.0, IOCTL_SET_ACTIVE, true)?;
            }
        }
        Ok(())
    }

    pub fn disable(app_path: &Path, hidden_devices: &[String]) -> Result<(), String> {
        let device = Device::open()?;
        let full = file_name_to_full_image_name(app_path)?;
        unsafe {
            let mut whitelist = get_multi_string(device.0, IOCTL_GET_WHITELIST)?;
            let before = whitelist.len();
            whitelist.retain(|entry| !entry.eq_ignore_ascii_case(&full));
            if whitelist.len() != before {
                set_multi_string(device.0, IOCTL_SET_WHITELIST, &whitelist)?;
            }
            let mut blacklist = get_multi_string(device.0, IOCTL_GET_BLACKLIST)?;
            let before = blacklist.len();
            for hidden in hidden_devices {
                blacklist.retain(|entry| !entry.eq_ignore_ascii_case(hidden));
            }
            if blacklist.len() != before {
                set_multi_string(device.0, IOCTL_SET_BLACKLIST, &blacklist)?;
            }
        }
        Ok(())
    }

    pub fn hide_device(instance_path: &str) -> Result<(), String> {
        let device = Device::open()?;
        unsafe {
            let mut blacklist = get_multi_string(device.0, IOCTL_GET_BLACKLIST)?;
            if !blacklist
                .iter()
                .any(|entry| entry.eq_ignore_ascii_case(instance_path))
            {
                blacklist.push(instance_path.to_owned());
                set_multi_string(device.0, IOCTL_SET_BLACKLIST, &blacklist)?;
            }
        }
        Ok(())
    }

    pub fn unhide_device(instance_path: &str) -> Result<(), String> {
        let device = Device::open()?;
        unsafe {
            let mut blacklist = get_multi_string(device.0, IOCTL_GET_BLACKLIST)?;
            let before = blacklist.len();
            blacklist.retain(|entry| !entry.eq_ignore_ascii_case(instance_path));
            if blacklist.len() != before {
                set_multi_string(device.0, IOCTL_SET_BLACKLIST, &blacklist)?;
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod win {
    use std::path::Path;

    pub fn hiding_ready() -> Result<(), String> {
        Err("HidHide 仅支持 Windows".to_owned())
    }
    pub fn enable(_app_path: &Path) -> Result<(), String> {
        Err("HidHide 仅支持 Windows".to_owned())
    }
    pub fn disable(_app_path: &Path, _hidden_devices: &[String]) -> Result<(), String> {
        Err("HidHide 仅支持 Windows".to_owned())
    }
    pub fn hide_device(_instance_path: &str) -> Result<(), String> {
        Err("HidHide 仅支持 Windows".to_owned())
    }
    pub fn unhide_device(_instance_path: &str) -> Result<(), String> {
        Err("HidHide 仅支持 Windows".to_owned())
    }
}

pub use win::{disable, enable, hide_device, hiding_ready, unhide_device};

/// 将 Windows HID 设备接口路径转换为 HidHide 使用的设备实例路径。
///
/// 例：`\\?\hid#vid_057e&pid_2009#7&1234&0&0000#{guid}` →
/// `HID\VID_057E&PID_2009\7&1234&0&0000`。
pub fn instance_path_from_interface(path: &str) -> Option<String> {
    let trimmed = path.strip_prefix(r"\\?\").unwrap_or(path);
    let parts: Vec<&str> = trimmed.split('#').collect();
    if parts.len() < 3
        || !parts[0].eq_ignore_ascii_case("hid")
        || parts[1].is_empty()
        || parts[2].is_empty()
    {
        return None;
    }
    Some(format!(
        "HID\\{}\\{}",
        parts[1].to_ascii_uppercase(),
        parts[2].to_ascii_uppercase()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_instance_path_from_usb_and_bluetooth_interfaces() {
        assert_eq!(
            instance_path_from_interface(
                r"\\?\hid#vid_057e&pid_2009#7&1234&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"
            ),
            Some(r"HID\VID_057E&PID_2009\7&1234&0&0000".to_owned())
        );
        assert_eq!(
            instance_path_from_interface(
                r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002057e_pid&2009#9&2164ad20&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"
            ),
            Some(
                r"HID\{00001124-0000-1000-8000-00805F9B34FB}_VID&0002057E_PID&2009\9&2164AD20&0&0000"
                    .to_owned()
            )
        );
        assert_eq!(instance_path_from_interface(r"\\?\hid#"), None);
        assert_eq!(instance_path_from_interface("no-separator"), None);
    }

    #[cfg(windows)]
    #[test]
    fn multi_string_round_trips() {
        let items = vec![
            r"\Device\HarddiskVolume3\sbys\betterjoy.exe".to_owned(),
            r"HID\VID_057E&PID_2009\7&1234&0&0000".to_owned(),
        ];
        let encoded = win::encode_multi_string(&items);
        assert_eq!(encoded.last(), Some(&0));
        assert_eq!(win::parse_multi_string(&encoded), items);
        assert_eq!(win::encode_multi_string(&[]), vec![0]);
        assert!(win::parse_multi_string(&[0]).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn joins_dos_device_paths_with_separator() {
        assert_eq!(
            win::join_dos_device_path(r"\Device\HarddiskVolume3", r"sbys\betterjoy.exe"),
            r"\Device\HarddiskVolume3\sbys\betterjoy.exe"
        );
        assert_eq!(
            win::join_dos_device_path(r"\Device\HarddiskVolume3", r"\sbys\betterjoy.exe"),
            r"\Device\HarddiskVolume3\sbys\betterjoy.exe"
        );
    }
}
