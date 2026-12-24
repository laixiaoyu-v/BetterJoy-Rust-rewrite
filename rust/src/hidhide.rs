//! HidHide (Nefarius Software Solutions) CLI integration.
//!
//! HidHide 内核过滤驱动会把指定 HID 设备实例从普通进程中隐藏，只允许应用列表中的
//! 程序（本程序）读取实体手柄；游戏因此只会看到虚拟 Xbox 360 手柄。
//!
//! HidHide 驱动与 `HidHideCLI.exe` 随本项目的 Inno Setup 安装包一次性安装，
//! 运行时 `HidHideCLI.exe` 不需要管理员权限，本程序也不会弹出 UAC 提权窗口。

use std::path::{Path, PathBuf};
use std::process::Command;

/// 随安装包内置的 HidHide 版本。
pub const HIDHIDE_VERSION: &str = "1.5.230";

#[cfg(windows)]
fn hidden_command(program: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

#[cfg(not(windows))]
fn hidden_command(program: &Path) -> Command {
    Command::new(program)
}

fn cli_path() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("ProgramFiles")?)
        .join("Nefarius Software Solutions")
        .join("HidHide");
    [
        root.join("HidHideCLI.exe"),
        root.join("x64").join("HidHideCLI.exe"),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

fn run_cli(args: &[&str]) -> Result<String, String> {
    let cli =
        cli_path().ok_or_else(|| "未找到 HidHideCLI.exe，请确认已安装 HidHide 驱动".to_owned())?;
    let output = hidden_command(&cli)
        .args(args)
        .output()
        .map_err(|error| format!("无法启动 HidHideCLI.exe：{error}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if output.status.success() {
        Ok(stdout)
    } else {
        Err(if stderr.is_empty() {
            format!("HidHideCLI.exe 退出码 {}", output.status)
        } else {
            stderr
        })
    }
}

/// 检查 HidHide 驱动与命令行工具是否可用。
pub fn hiding_ready() -> Result<(), String> {
    run_cli(&["--version"]).map(|_| ())
}

fn normalized_app_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

/// 将自身加入 HidHide 应用白名单并开启设备隐藏。
pub fn enable(app_path: &Path) -> Result<(), String> {
    let app = normalized_app_path(app_path);
    run_cli(&["--inv-off", "--app-reg", &app, "--cloak-on"]).map(|_| ())
}

/// 从白名单移除自身，并取消本程序添加的设备隐藏项。
pub fn disable(app_path: &Path, hidden_devices: &[String]) -> Result<(), String> {
    let app = normalized_app_path(app_path);
    let mut args: Vec<&str> = vec!["--app-unreg", &app];
    for device in hidden_devices {
        args.push("--dev-unhide");
        args.push(device);
    }
    run_cli(&args).map(|_| ())
}

/// 将单个 HID 设备实例加入 HidHide 隐藏列表。
pub fn hide_device(instance_path: &str) -> Result<(), String> {
    run_cli(&["--dev-hide", instance_path]).map(|_| ())
}

/// 将单个 HID 设备实例从 HidHide 隐藏列表移除。
pub fn unhide_device(instance_path: &str) -> Result<(), String> {
    run_cli(&["--dev-unhide", instance_path]).map(|_| ())
}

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

    #[test]
    fn normalizes_verbatim_app_paths() {
        assert_eq!(
            normalized_app_path(Path::new(r"\\?\C:\Program Files\BetterJoy\betterjoy.exe")),
            r"C:\Program Files\BetterJoy\betterjoy.exe"
        );
    }
}
