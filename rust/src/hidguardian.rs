//! HidCerberus / HidGuardian local HTTP API client.
//!
//! 原版 BetterJoy 通过 HidGuardian 驱动把已连接的实体手柄加入 “affected” 列表，
//! 同时把自身 PID 加入白名单，从而让其他程序（游戏/Steam/DirectInput）看不到实体
//! 手柄，只保留本程序创建的虚拟 Xbox 手柄。这里用标准库 TCP 客户端实现同一组
//! HTTP API，避免引入额外依赖。

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

const API_ADDR: ([u8; 4], u16) = ([127, 0, 0, 1], 26762);
const CONNECT_TIMEOUT: Duration = Duration::from_millis(400);
const IO_TIMEOUT: Duration = Duration::from_millis(600);

/// Run helper commands without creating a visible console window. This module
/// may query the driver several times during startup, so inheriting the parent
/// console style causes a distracting burst of command windows otherwise.
fn hidden_command(program: &str) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Pro Controller USB / Bluetooth HID 硬件 ID（等待设备枚举前即可加入屏蔽）。
pub const PRO_CONTROLLER_USB_HWID: &str = "HID\\VID_057E&PID_2009";
/// Pro Controller 通过蓝牙 HID 接口暴露时的硬件 ID。
pub const PRO_CONTROLLER_BT_HWID: &str =
    "HID\\{00001124-0000-1000-8000-00805F9B34FB}_VID&0002057E_PID&2009";

/// HidGuardian 内核驱动服务是否处于运行状态。
pub fn driver_running() -> bool {
    let Ok(output) = hidden_command("sc.exe")
        .args(["query", "HidGuardian"])
        .output()
    else {
        return false;
    };
    String::from_utf8_lossy(&output.stdout).contains("RUNNING")
}

/// 尝试直接启动 HidGuardian（当前进程已管理员时有效）。
pub fn try_start_driver_direct() -> bool {
    let _ = hidden_command("sc.exe")
        .args(["config", "HidGuardian", "start=", "auto"])
        .output();
    let _ = hidden_command("sc.exe")
        .args(["start", "HidGuardian"])
        .output();
    for _ in 0..10 {
        if driver_running() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    driver_running()
}

fn elevated_helper_path() -> PathBuf {
    std::env::temp_dir().join(format!("betterjoy-hidguardian-{}.ps1", std::process::id()))
}

fn write_elevated_helper() -> Option<PathBuf> {
    let path = elevated_helper_path();
    let script = r#"$ErrorActionPreference = 'SilentlyContinue'
    sc.exe config HidGuardian start= auto | Out-Null
    sc.exe start HidGuardian | Out-Null
"#;
    std::fs::write(&path, script.as_bytes()).ok()?;
    Some(path)
}

/// 通过 UAC 请求管理员权限启动 HidGuardian 驱动并重新枚举 Pro 手柄设备。
///
/// 返回 true 表示驱动已启动。用户取消 UAC 或系统禁用服务时返回 false。
pub fn start_driver_elevated() -> bool {
    if driver_running() {
        return true;
    }
    if try_start_driver_direct() {
        return true;
    }
    let Some(path) = write_elevated_helper() else {
        return false;
    };
    let escaped = path.to_string_lossy().replace('\'', "''");
    let command = format!(
        "Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','{escaped}' -Verb RunAs -Wait -WindowStyle Hidden"
    );
    let _ = hidden_command("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &command,
        ])
        .status();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if driver_running() {
            let _ = std::fs::remove_file(&path);
            return true;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    let _ = std::fs::remove_file(&path);
    driver_running()
}

/// Validate both the kernel filter and the HidCerberus API before claiming
/// physical-device hiding is active. A successful HTTP request alone is not
/// enough: HidCerberus can be running while the filter driver is stopped.
pub fn hiding_ready() -> Result<(), String> {
    if !driver_running() {
        return Err("HidGuardian 内核驱动未运行".to_owned());
    }
    whitelist_add(std::process::id())
}

/// 确认 HidCerberus HTTP 服务可用；若不可用则借管理员权限尝试启动。
pub fn ensure_service() -> bool {
    if whitelist_add(std::process::id()).is_ok() {
        return true;
    }
    let Some(path) = write_elevated_helper() else {
        return false;
    };
    let escaped = path.to_string_lossy().replace('\'', "''");
    let command = format!(
        "Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','{escaped}' -Verb RunAs -Wait -WindowStyle Hidden"
    );
    let _ = hidden_command("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &command,
        ])
        .status();
    let _ = std::fs::remove_file(&path);
    whitelist_add(std::process::id()).is_ok()
}

/// 从 Windows HID 设备接口路径生成 HidGuardian 使用的硬件 ID。
///
/// 例：`\\?\hid#vid_057e&pid_2009#...#{guid}` → `HID\VID_057E&PID_2009`。
pub fn hwid_from_path(path: &str) -> Option<String> {
    let segment = path.split('#').nth(1)?.trim();
    if segment.is_empty() {
        return None;
    }
    Some(format!("HID\\{}", segment.to_ascii_uppercase()))
}

fn request(method: &str, path: &str, body: Option<&str>) -> Result<(), String> {
    let address = SocketAddr::from(API_ADDR);
    let mut stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)
        .map_err(|error| format!("无法连接 HidCerberus 服务（{address}）：{error}"))?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let mut request =
        format!("{method} {path} HTTP/1.1\r\nHost: localhost:26762\r\nConnection: close\r\n");
    if let Some(body) = body {
        request.push_str("Content-Type: application/x-www-form-urlencoded; charset=UTF-8\r\n");
        request.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    } else {
        request.push_str("\r\n");
    }
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("发送 HidGuardian 请求失败：{error}"))?;
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    let status = response.lines().next().unwrap_or_default();
    let code = status
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u16>().ok());
    match code {
        Some(200..=299) => Ok(()),
        _ => Err(format!(
            "HidGuardian API {path} 返回 {}",
            if status.is_empty() {
                "空响应"
            } else {
                status
            }
        )),
    }
}

/// 把当前进程 PID 加入 HidGuardian 白名单（GET）。
pub fn whitelist_add(pid: u32) -> Result<(), String> {
    request(
        "GET",
        &format!("/api/v1/hidguardian/whitelist/add/{pid}"),
        None,
    )
}

/// 从白名单移除当前进程 PID（GET，与原版一致）。
pub fn whitelist_remove(pid: u32) -> Result<(), String> {
    request(
        "GET",
        &format!("/api/v1/hidguardian/whitelist/remove/{pid}"),
        None,
    )
}

/// 将硬件 ID 加入 HidGuardian 屏蔽列表（POST `hwids=...`）。
pub fn affected_add(hwid: &str) -> Result<(), String> {
    request(
        "POST",
        "/api/v1/hidguardian/affected/add/",
        Some(&format!("hwids={hwid}")),
    )
}

/// 从 HidGuardian 屏蔽列表移除硬件 ID（POST `hwids=...`）。
pub fn affected_remove(hwid: &str) -> Result<(), String> {
    request(
        "POST",
        "/api/v1/hidguardian/affected/remove/",
        Some(&format!("hwids={hwid}")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_hardware_id_from_bluetooth_and_usb_paths() {
        assert_eq!(
            hwid_from_path(
                r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002057e_pid&2009#9&2164ad20&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"
            ),
            Some(r"HID\{00001124-0000-1000-8000-00805F9B34FB}_VID&0002057E_PID&2009".to_owned())
        );
        assert_eq!(
            hwid_from_path(r"\\?\hid#vid_057e&pid_2009#7&1234&0&0000#{guid}"),
            Some("HID\\VID_057E&PID_2009".to_owned())
        );
        assert_eq!(hwid_from_path(r"\\?\hid#"), None);
        assert_eq!(hwid_from_path("no-separator"), None);
    }
}
