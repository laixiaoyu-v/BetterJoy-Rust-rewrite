//! Windows HID discovery and Nintendo Switch controller initialization.

use std::collections::HashSet;
use std::time::Duration;

use hidapi::{HidApi, HidDevice, HidError};

use crate::controller::{ControllerInfo, ControllerKind, ControllerState};
use crate::report::{parse_standard_report, ControllerSide};
use crate::{
    NINTENDO_VENDOR_ID, PRODUCT_JOY_CON_LEFT, PRODUCT_JOY_CON_RIGHT, PRODUCT_PRO_CONTROLLER,
    PRODUCT_SNES_CONTROLLER,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredController {
    pub path: Vec<u8>,
    pub serial: Option<String>,
    pub product_id: u16,
    pub kind: ControllerKind,
    pub side: ControllerSide,
}

pub struct ConnectedController {
    pub info: ControllerInfo,
    pub path: Vec<u8>,
    side: ControllerSide,
    device: HidDevice,
    packet_counter: u8,
    reports_received: u64,
    invalid_reports: u64,
    last_report_id: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerDiagnostics {
    pub slot: u8,
    pub reports_received: u64,
    pub invalid_reports: u64,
    pub last_report_id: Option<u8>,
}

pub struct ControllerManager {
    api: HidApi,
    connected_paths: HashSet<Vec<u8>>,
    connected: Vec<ConnectedController>,
}

impl ControllerManager {
    pub fn new() -> Result<Self, HidError> {
        Ok(Self {
            api: HidApi::new()?,
            connected_paths: HashSet::new(),
            connected: Vec::new(),
        })
    }

    /// Enumerate Nintendo Switch controllers and initialize each newly found pad
    /// for full button/stick reports. Returns user readable connection messages.
    pub fn refresh(&mut self) -> Result<Vec<String>, HidError> {
        self.api.refresh_devices()?;
        let found: Vec<_> = self
            .api
            .device_list()
            .filter_map(|device| {
                if device.vendor_id() != NINTENDO_VENDOR_ID {
                    return None;
                }
                let (kind, side) = match device.product_id() {
                    PRODUCT_JOY_CON_LEFT => {
                        (ControllerKind::JoyConLeft, ControllerSide::LeftJoyCon)
                    }
                    PRODUCT_JOY_CON_RIGHT => {
                        (ControllerKind::JoyConRight, ControllerSide::RightJoyCon)
                    }
                    PRODUCT_PRO_CONTROLLER => (ControllerKind::Pro, ControllerSide::ProController),
                    PRODUCT_SNES_CONTROLLER => {
                        (ControllerKind::Snes, ControllerSide::ProController)
                    }
                    _ => return None,
                };
                Some((
                    device.path().to_bytes().to_vec(),
                    device.path().to_owned(),
                    device.serial_number().map(str::to_owned),
                    device.product_id(),
                    kind,
                    side,
                ))
            })
            .collect();

        let mut messages = Vec::new();
        for (path_bytes, path, serial, product_id, kind, side) in found {
            if self.connected_paths.contains(&path_bytes) {
                continue;
            }
            let device = match self.api.open_path(&path) {
                Ok(device) => device,
                Err(error) => {
                    messages.push(format!("无法打开 Nintendo 手柄：{error}"));
                    continue;
                }
            };
            if let Err(error) = initialize_controller(&device) {
                messages.push(format!("手柄初始化失败（PID {product_id:04X}）：{error}"));
                continue;
            }

            let slot = first_free_slot(&self.connected);
            let mut mac = [0; 6];
            if let Some(serial) = serial.as_deref() {
                if serial.len() >= 12 {
                    for (index, chunk) in serial.as_bytes()[..12].chunks_exact(2).enumerate() {
                        let pair = std::str::from_utf8(chunk).ok();
                        if let Some(value) = pair.and_then(|text| u8::from_str_radix(text, 16).ok())
                        {
                            mac[index] = value;
                        }
                    }
                }
            }
            let info = ControllerInfo {
                slot,
                kind,
                mac,
                state: ControllerState {
                    connected: true,
                    ..ControllerState::default()
                },
            };
            messages.push(match kind {
                ControllerKind::JoyConLeft => "已连接左 Joy-Con。".to_owned(),
                ControllerKind::JoyConRight => "已连接右 Joy-Con。".to_owned(),
                ControllerKind::Pro => "已连接 Pro 手柄。".to_owned(),
                ControllerKind::Snes => "已连接 SNES 手柄。".to_owned(),
                ControllerKind::ThirdParty => unreachable!(),
            });
            self.connected_paths.insert(path_bytes.clone());
            self.connected.push(ConnectedController {
                info,
                path: path_bytes,
                side,
                device,
                packet_counter: 0,
                reports_received: 0,
                invalid_reports: 0,
                last_report_id: None,
            });
        }
        Ok(messages)
    }

    /// Poll every open HID handle once, updating its current normalized state.
    pub fn poll(&mut self, timeout: Duration) -> Vec<String> {
        let timeout_ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        let mut messages = Vec::new();
        let mut dropped = Vec::new();
        for controller in &mut self.connected {
            let mut report = [0u8; 64];
            match controller.device.read_timeout(&mut report, timeout_ms) {
                Ok(0) => {}
                Ok(length) => {
                    controller.last_report_id = report.first().copied();
                    match parse_standard_report(&report[..length], controller.side) {
                        Ok(state) => {
                            controller.info.state = state;
                            controller.packet_counter = controller.packet_counter.wrapping_add(1);
                            controller.reports_received += 1;
                        }
                        Err(_) => controller.invalid_reports += 1,
                    }
                }
                Err(error) => {
                    messages.push(format!("手柄已断开：{error}"));
                    dropped.push(controller.path.clone());
                }
            }
        }
        if !dropped.is_empty() {
            self.connected
                .retain(|controller| !dropped.contains(&controller.path));
            for path in dropped {
                self.connected_paths.remove(&path);
            }
        }
        messages
    }

    pub fn controllers(&self) -> Vec<ControllerInfo> {
        self.connected
            .iter()
            .map(|controller| controller.info.clone())
            .collect()
    }

    pub fn diagnostics(&self) -> Vec<ControllerDiagnostics> {
        self.connected
            .iter()
            .map(|controller| ControllerDiagnostics {
                slot: controller.info.slot,
                reports_received: controller.reports_received,
                invalid_reports: controller.invalid_reports,
                last_report_id: controller.last_report_id,
            })
            .collect()
    }
}

fn first_free_slot(connected: &[ConnectedController]) -> u8 {
    (0..4)
        .find(|slot| {
            connected
                .iter()
                .all(|controller| controller.info.slot != *slot)
        })
        .unwrap_or(3)
}

fn initialize_controller(device: &HidDevice) -> Result<(), HidError> {
    device.set_blocking_mode(true)?;
    // Enable IMU, vibration protocol, then standard full input reports.
    for (command, value) in [(0x40, 0x01), (0x48, 0x01), (0x03, 0x30)] {
        let mut packet = [0u8; 12];
        packet[0] = 0x01;
        packet[1] = 0;
        packet[2..10].copy_from_slice(&[0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40]);
        packet[10] = command;
        packet[11] = value;
        device.write(&packet)?;

        let mut response = [0u8; 64];
        let mut acknowledged = false;
        for _ in 0..10 {
            let length = device.read_timeout(&mut response, 100)?;
            if length >= 15 && response[0] == 0x21 && response[14] == command {
                acknowledged = true;
                break;
            }
        }
        if !acknowledged {
            return Err(HidError::HidApiError {
                message: format!("手柄未确认子命令 0x{command:02X}"),
            });
        }
    }
    device.set_blocking_mode(false)?;
    Ok(())
}
