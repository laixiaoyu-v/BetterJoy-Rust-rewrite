//! Windows HID discovery and Nintendo Switch controller initialization.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice, HidError};

use crate::config::MAX_STICK_DEADZONE;
use crate::controller::{ControllerInfo, ControllerState};
use crate::imu::{MotionFusion, MAX_MOTION_DT_US, MOTION_TIMESTAMP_WRAP_US};
use crate::report::{
    parse_report_with_calibrations, parse_standard_report_imu_samples, parse_stick_calibration,
    StickCalibration, REPORT_ID_SIMPLE_HID, REPORT_ID_STANDARD_FULL, REPORT_ID_SUBCOMMAND_REPLY,
    STICK_CALIBRATION_LEN,
};
use crate::{NINTENDO_VENDOR_ID, PRODUCT_PRO_CONTROLLER};

/// Longest input report declared by the Switch Pro Controller's real Bluetooth
/// HID descriptor. Windows' HID class driver completes every read padded to
/// this length, even for 12-byte 0x3F and 49-byte 0x30 reports, so the receive
/// buffer must not assume a 49- or 64-byte report.
const INPUT_REPORT_BUFFER_LEN: usize = 362;
/// Minimum 0x30 report length that carries the three-sample IMU block.
const FULL_REPORT_IMU_MIN_LEN: usize = 49;
const OUTPUT_REPORT_LEN: usize = 49;
const OUTPUT_SUBCOMMAND_HEADER_LEN: usize = 11;
const OUTPUT_REPORT_RUMBLE_ONLY: u8 = 0x10;
const OUTPUT_REPORT_RUMBLE_AND_SUBCOMMAND: u8 = 0x01;
const NEUTRAL_RUMBLE: [u8; 8] = [0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40];
/// Low/high HD-rumble frequencies used by the original BetterJoy defaults.
const RUMBLE_LOW_FREQ_HZ: f64 = 40.0;
const RUMBLE_HIGH_FREQ_HZ: f64 = 120.0;
const SUBCMD_ENABLE_IMU: u8 = 0x40;
const SUBCMD_ENABLE_VIBRATION: u8 = 0x48;
const SUBCMD_SET_PLAYER_LIGHTS: u8 = 0x30;
const SUBCMD_SET_HCI_STATE: u8 = 0x06;
const SUBCMD_SET_INPUT_REPORT_MODE: u8 = 0x03;
const SUBCMD_SPI_READ: u8 = 0x10;
const INPUT_MODE_FULL: u8 = 0x30;
const SPI_REPLY_DATA_OFFSET: usize = 20;
const STICK_CALIBRATION_USER_LEFT: u16 = 0x8012;
const STICK_CALIBRATION_FACTORY_LEFT: u16 = 0x603d;
const STICK_CALIBRATION_USER_RIGHT: u16 = 0x801d;
const STICK_CALIBRATION_FACTORY_RIGHT: u16 = 0x6046;
/// Factory stick deadzone records (16 bytes; 12-bit value in bytes 3-4).
const STICK_DEADZONE_LEFT: u16 = 0x6086;
const STICK_DEADZONE_RIGHT: u16 = 0x6098;
const STICK_DEADZONE_READ_LEN: u8 = 16;
/// Fallback radial deadzone in raw 12-bit counts when the factory record is
/// missing or invalid (matches the original App.config `deadzone=200`).
pub const FALLBACK_STICK_DEADZONE: u16 = 200;
const SUBCOMMAND_ATTEMPTS: usize = 5;
const SUBCOMMAND_READ_ATTEMPTS: usize = 10;
/// Total time allowed for all initialization subcommands of one controller, so
/// a silent or wedged pad cannot stall the main loop indefinitely.
const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(5);
const MODE_REQUEST_INTERVAL: Duration = Duration::from_millis(500);

/// Minimal HID handle surface so disconnect/reconnect bookkeeping can be
/// tested without physical hardware.
trait HidIo {
    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize, HidError>;
    fn write(&self, data: &[u8]) -> Result<usize, HidError>;
    fn set_blocking_mode(&self, blocking: bool) -> Result<(), HidError>;
}

impl HidIo for HidDevice {
    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize, HidError> {
        HidDevice::read_timeout(self, buf, timeout_ms)
    }

    fn write(&self, data: &[u8]) -> Result<usize, HidError> {
        HidDevice::write(self, data)
    }

    fn set_blocking_mode(&self, blocking: bool) -> Result<(), HidError> {
        HidDevice::set_blocking_mode(self, blocking)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SubcommandReply {
    Ack,
    Nack,
}

fn build_subcommand_packet(counter: u8, command: u8, value: u8) -> [u8; OUTPUT_REPORT_LEN] {
    build_subcommand_packet_with_data(counter, command, &[value])
}

fn build_subcommand_packet_with_data(
    counter: u8,
    command: u8,
    data: &[u8],
) -> [u8; OUTPUT_REPORT_LEN] {
    let mut packet = [0u8; OUTPUT_REPORT_LEN];
    packet[0] = OUTPUT_REPORT_RUMBLE_AND_SUBCOMMAND;
    packet[1] = counter & 0x0f;
    packet[2..10].copy_from_slice(&NEUTRAL_RUMBLE);
    packet[10] = command;
    let length = data.len().min(OUTPUT_REPORT_LEN - 11);
    packet[11..11 + length].copy_from_slice(&data[..length]);
    packet
}

fn build_rumble_packet(counter: u8, rumble: &[u8; 8]) -> [u8; OUTPUT_REPORT_LEN] {
    let mut packet = [0u8; OUTPUT_REPORT_LEN];
    packet[0] = OUTPUT_REPORT_RUMBLE_ONLY;
    packet[1] = counter & 0x0f;
    packet[2..10].copy_from_slice(rumble);
    packet
}

/// Encode the 0..=255 motor amplitude into Switch HD rumble data using the
/// same amplitude curve and default frequencies as the original rumble
/// encoder. Both the left and right motors are driven with
/// the same amplitude because the Switch rumble format has a single shared
/// amplitude control.
fn encode_switch_rumble(amplitude: u8, low_freq_hz: f64, high_freq_hz: f64) -> [u8; 8] {
    if amplitude == 0 {
        return NEUTRAL_RUMBLE;
    }
    let amplitude = (f64::from(amplitude) / 255.0).clamp(0.0, 1.0);
    let low_freq = low_freq_hz.clamp(40.875885, 626.286133);
    let high_freq = high_freq_hz.clamp(81.75177, 1252.572266);
    // Match C#'s Math.Round ties-to-even rounding for the original curve.
    let hf = ((32.0 * (high_freq * 0.1).log2() - 0x60 as f64).round_ties_even() * 4.0) as u16;
    let lf = (32.0 * (low_freq * 0.1).log2() - 0x40 as f64).round_ties_even() as i64;
    let lf = (lf & 0xff) as u8;

    let hf_amp = encode_rumble_amplitude(amplitude);
    let mut lf_amp = (f64::from(hf_amp) * 0.5).round_ties_even() as u16;
    let parity = lf_amp % 2;
    if parity > 0 {
        lf_amp -= 1;
    }
    lf_amp >>= 1;
    lf_amp += 0x40;
    if parity > 0 {
        lf_amp |= 0x8000;
    }
    // Keep the encoded high-frequency amplitude even to prevent audible hum.
    let hf_amp = hf_amp - (hf_amp % 2);

    let data = [
        (hf & 0xff) as u8,
        (((hf >> 8) & 0xff) as u8).wrapping_add(hf_amp),
        (((lf_amp >> 8) & 0xff) as u8).wrapping_add(lf),
        (lf_amp & 0xff) as u8,
    ];
    [
        data[0], data[1], data[2], data[3], data[0], data[1], data[2], data[3],
    ]
}

/// Inverse of the Switch HD rumble amplitude curve used above.
fn encode_rumble_amplitude(amplitude: f64) -> u8 {
    let scaled = if amplitude < 0.117 {
        ((32.0 * (amplitude * 1000.0).log2() - 0x60 as f64) / (5.0 - amplitude * amplitude)) - 1.0
    } else if amplitude < 0.23 {
        (32.0 * (amplitude * 1000.0).log2() - 0x60 as f64) - 0x5c as f64
    } else {
        ((32.0 * (amplitude * 1000.0).log2() - 0x60 as f64) * 2.0) - 0xf6 as f64
    };
    // Saturate instead of wrapping negative results produced by very small
    // amplitudes; those are effectively below the motor's minimum drive.
    scaled.clamp(0.0, 255.0) as u8
}

/// Classify a 0x21 reply that echoes `command`. The ACK flag is bit 7 of
/// byte 13; byte 13 == 0x00 is a NACK and must not be treated as success.
fn classify_subcommand_reply(report: &[u8], command: u8) -> Option<SubcommandReply> {
    if report.len() >= 15 && report[0] == REPORT_ID_SUBCOMMAND_REPLY && report[14] == command {
        if report[13] & 0x80 != 0 {
            Some(SubcommandReply::Ack)
        } else {
            Some(SubcommandReply::Nack)
        }
    } else {
        None
    }
}

/// Extract SPI read reply data at offset 20 once the 0x21 acknowledgement
/// matches both the SPI subcommand and the echoed read address.
fn spi_reply_data(
    report: &[u8],
    command: u8,
    address_low: u8,
    address_high: u8,
    length: usize,
) -> Option<&[u8]> {
    if report.len() < SPI_REPLY_DATA_OFFSET + length {
        return None;
    }
    if report[0] != REPORT_ID_SUBCOMMAND_REPLY || report[14] != command {
        return None;
    }
    if report[13] & 0x80 == 0 {
        return None;
    }
    if report[15] != address_low || report[16] != address_high {
        return None;
    }
    Some(&report[SPI_REPLY_DATA_OFFSET..SPI_REPLY_DATA_OFFSET + length])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredController {
    pub path: Vec<u8>,
    pub serial: Option<String>,
    pub product_id: u16,
}

pub struct ConnectedController {
    pub info: ControllerInfo,
    pub path: Vec<u8>,
    calibrations: [StickCalibration; 2],
    device: Box<dyn HidIo>,
    /// Shared 4-bit sequence for every HID output report (commands and rumble).
    output_counter: u8,
    /// Latest requested rumble amplitude (0..=255); only the newest value is
    /// kept until the next `poll` writes it to the HID handle.
    pending_rumble: Option<u8>,
    /// Player/HOME LED bitmask queued right after connection (subcommand 0x30).
    pending_led: Option<u8>,
    /// Request to send HCI power-off (subcommand 0x06) and release the pad.
    pending_power_off: bool,
    simple_mode: bool,
    last_mode_request: Instant,
    mode_reassert_pending: bool,
    mode_reassert_response_reported: bool,
    reports_received: u64,
    invalid_reports: u64,
    last_report_id: Option<u8>,
    last_motion_timestamp_us: Option<u64>,
    last_report_interval_us: Option<u64>,
    min_report_interval_us: Option<u64>,
    max_report_interval_us: Option<u64>,
    report_interval_sum_us: u128,
    report_interval_count: u64,
    last_report_received_at: Option<Instant>,
    last_host_interval_us: Option<u64>,
    /// Per-device Madgwick fusion, reset whenever the controller reconnects.
    motion: MotionFusion,
    /// Whether the runtime currently consumes fused orientation (filtered IMU).
    use_filtered_imu: bool,
    /// Factory deadzones read from SPI; `calibrations[i].deadzone` holds the
    /// effective value after applying any configured override.
    factory_deadzones: [u16; 2],
    imu_gyro_bias: [f32; 3],
    imu_accel_bias: [f32; 3],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerDiagnostics {
    pub slot: u8,
    pub reports_received: u64,
    pub invalid_reports: u64,
    pub last_report_id: Option<u8>,
    pub last_report_interval_us: Option<u64>,
    pub min_report_interval_us: Option<u64>,
    pub max_report_interval_us: Option<u64>,
    pub average_report_interval_us: Option<u64>,
    pub last_host_interval_us: Option<u64>,
}

pub struct ControllerManager {
    api: HidApi,
    pool: ControllerPool,
    hide_physical: bool,
    hidhide_active: bool,
    blocked_devices: HashSet<String>,
}

struct ControllerPool {
    connected_paths: HashSet<Vec<u8>>,
    /// Paths reported as unable to connect because all four slots are in use;
    /// suppresses repeating the same message on every periodic scan.
    slot_waiting: HashSet<Vec<u8>>,
    connected: Vec<ConnectedController>,
    /// Low/high HD rumble frequencies in Hz (original `LowFreqRumble`/`HighFreqRumble`).
    rumble_low_hz: f64,
    rumble_high_hz: f64,
    /// Madgwick AHRS beta (original `AHRS_beta`).
    ahrs_beta: f32,
    /// Whether fused orientation is needed (raw mode skips AHRS integration).
    use_filtered_imu: bool,
    /// Configured raw deadzone overrides (0 = automatic factory/fallback 200).
    stick_deadzone_left: u16,
    stick_deadzone_right: u16,
    /// HOME LED and incremental player lights (original `HomeLEDOn`/`UseIncrementalLights`).
    home_led_on: bool,
    use_incremental_lights: bool,
}

impl ConnectedController {
    fn handle_report(&mut self, report: &[u8]) -> Option<SubcommandReply> {
        let &report_id = report.first()?;
        // Subcommand acknowledgements are protocol traffic, not controller
        // state samples; consume them without counting them as invalid.
        if report_id == REPORT_ID_SUBCOMMAND_REPLY {
            let reply = if self.mode_reassert_pending {
                classify_subcommand_reply(report, SUBCMD_SET_INPUT_REPORT_MODE)
            } else {
                None
            };
            if reply.is_some() {
                self.mode_reassert_pending = false;
            }
            return reply;
        }
        self.last_report_id = Some(report_id);
        match parse_report_with_calibrations(report, &self.calibrations) {
            Ok(mut state) => {
                if report_id == REPORT_ID_SIMPLE_HID {
                    // Simple HID reports carry no battery byte.
                    state.battery = self.info.state.battery;
                    self.simple_mode = true;
                } else if report_id == REPORT_ID_STANDARD_FULL {
                    self.simple_mode = false;
                }
                if report_id == REPORT_ID_STANDARD_FULL && report.len() >= FULL_REPORT_IMU_MIN_LEN {
                    if let Some(mut samples) = parse_standard_report_imu_samples(report) {
                        let mut sum_gyro = [0.0_f32; 3];
                        let mut sum_accel = [0.0_f32; 3];
                        for sample in &mut samples {
                            for axis in 0..3 {
                                sample.gyro[axis] -= self.imu_gyro_bias[axis];
                                sample.accel[axis] -= self.imu_accel_bias[axis];
                                sum_gyro[axis] += sample.gyro[axis];
                                sum_accel[axis] += sample.accel[axis];
                            }
                        }
                        // Raw gyro output uses the average angular velocity of
                        // the three 5 ms samples; the measured report dt then
                        // reconstructs the integrated rotation.
                        state.gyro = sum_gyro.map(|value| value / 3.0);
                        state.accel = sum_accel.map(|value| value / 3.0);
                        if self.use_filtered_imu {
                            let base = state.motion_timestamp_us;
                            let mut orientation = self.motion.quaternion();
                            for (index, sample) in samples.iter().enumerate() {
                                // Sample 2 (newest) keeps the report timestamp;
                                // older samples are 5 ms/10 ms earlier.
                                let timestamp =
                                    (base + MOTION_TIMESTAMP_WRAP_US + index as u64 * 5_000)
                                        .wrapping_sub(10_000)
                                        % MOTION_TIMESTAMP_WRAP_US;
                                orientation =
                                    self.motion.update(timestamp, sample.gyro, sample.accel);
                            }
                            state.orientation = orientation;
                        } else {
                            // Raw mode does not consume fused orientation;
                            // skip the AHRS integration work entirely.
                            state.orientation = self.motion.quaternion();
                        }
                    } else {
                        state.orientation = self.motion.quaternion();
                    }
                } else {
                    // Reports without an IMU block preserve the last fused pose
                    // and do not advance the fusion timestamp baseline.
                    state.orientation = self.motion.quaternion();
                }
                if report_id == REPORT_ID_STANDARD_FULL && state.motion_timestamp_us != 0 {
                    let received_at = Instant::now();
                    if let Some(previous) = self.last_report_received_at {
                        self.last_host_interval_us = Some(
                            received_at
                                .duration_since(previous)
                                .as_micros()
                                .min(u128::from(u64::MAX)) as u64,
                        );
                    }
                    self.last_report_received_at = Some(received_at);
                    let now = state.motion_timestamp_us % MOTION_TIMESTAMP_WRAP_US;
                    if let Some(previous) = self.last_motion_timestamp_us {
                        let interval =
                            (now + MOTION_TIMESTAMP_WRAP_US - previous) % MOTION_TIMESTAMP_WRAP_US;
                        if interval > 0 && interval <= MAX_MOTION_DT_US {
                            self.last_report_interval_us = Some(interval);
                            self.min_report_interval_us = Some(
                                self.min_report_interval_us
                                    .map_or(interval, |minimum| minimum.min(interval)),
                            );
                            self.max_report_interval_us = Some(
                                self.max_report_interval_us
                                    .map_or(interval, |maximum| maximum.max(interval)),
                            );
                            self.report_interval_sum_us += u128::from(interval);
                            self.report_interval_count += 1;
                        }
                    }
                    self.last_motion_timestamp_us = Some(now);
                }
                self.info.state = state;
                self.reports_received += 1;
            }
            Err(_) => self.invalid_reports += 1,
        }
        None
    }
}

impl ControllerManager {
    pub fn new() -> Result<Self, HidError> {
        Ok(Self {
            api: HidApi::new()?,
            pool: ControllerPool::new(),
            hide_physical: false,
            hidhide_active: false,
            blocked_devices: HashSet::new(),
        })
    }

    /// 是否在连接手柄后通过 HidHide 自动屏蔽实体手柄。
    ///
    /// 启用时会把自身加入 HidHide 应用白名单，再在每次打开新手柄前
    /// 把该设备的实例路径加入隐藏列表，使游戏只能看到虚拟 Xbox 手柄。
    pub fn set_hide_physical_controller(&mut self, enabled: bool) -> String {
        self.hide_physical = enabled;
        if !enabled {
            self.cleanup_hidhide();
            return "已关闭自动屏蔽原手柄（HidHide）。".to_owned();
        }
        match std::env::current_exe()
            .map_err(|error| format!("无法获取当前程序路径：{error}"))
            .and_then(|exe| crate::hidhide::enable(&exe))
        {
            Ok(()) => {
                self.hidhide_active = true;
                "已启用 HidHide：连接手柄后将自动屏蔽实体手柄输出，仅保留虚拟 Xbox 手柄。重新插拔手柄后生效。"
                    .to_owned()
            }
            Err(error) => {
                self.hidhide_active = false;
                format!(
                    "无法启用 HidHide 自动屏蔽原手柄：{error}。请确认已安装 HidHide 驱动（安装包内置）；游戏可能同时识别实体手柄。"
                )
            }
        }
    }

    /// 移除本次运行添加的 HidHide 设备隐藏项并取消本程序白名单。
    pub fn cleanup_hidhide(&mut self) {
        if !self.hidhide_active {
            return;
        }
        let devices: Vec<String> = std::mem::take(&mut self.blocked_devices)
            .into_iter()
            .collect();
        if let Ok(exe) = std::env::current_exe() {
            let _ = crate::hidhide::disable(&exe, &devices);
        }
        self.hidhide_active = false;
    }

    /// Enumerate Nintendo Switch controllers and initialize each newly found pad
    /// for full button/stick reports. Returns user readable connection messages.
    pub fn refresh(&mut self) -> Result<Vec<String>, HidError> {
        self.api.refresh_devices()?;
        let found: Vec<_> = self
            .api
            .device_list()
            .filter_map(|device| {
                if device.vendor_id() != NINTENDO_VENDOR_ID
                    || device.product_id() != PRODUCT_PRO_CONTROLLER
                {
                    return None;
                }
                Some((
                    device.path().to_bytes().to_vec(),
                    device.path().to_owned(),
                    device.serial_number().map(str::to_owned),
                    device.product_id(),
                ))
            })
            .collect();

        let discovered_paths: HashSet<Vec<u8>> =
            found.iter().map(|entry| entry.0.clone()).collect();
        let mut messages = Vec::new();
        for (path_bytes, path, serial, product_id) in found {
            if self.pool.connected_paths.contains(&path_bytes) {
                continue;
            }
            if first_free_slot(&self.pool.connected).is_none() {
                if self.pool.slot_waiting.insert(path_bytes.clone()) {
                    messages.push(format!(
                        "手柄槽位已满（最多支持 4 个），暂不连接 PID {product_id:04X} 手柄。"
                    ));
                }
                continue;
            }
            self.pool.slot_waiting.remove(&path_bytes);
            if self.hide_physical && self.hidhide_active {
                let path_text = path.to_string_lossy();
                if let Some(device) = crate::hidhide::instance_path_from_interface(&path_text) {
                    if !self.blocked_devices.contains(&device) {
                        match crate::hidhide::hide_device(&device) {
                            Ok(()) => {
                                self.blocked_devices.insert(device.clone());
                                messages.push(format!("已通过 HidHide 屏蔽原手柄：{device}"));
                            }
                            Err(error) => {
                                messages.push(format!("无法屏蔽原手柄 {device}：{error}"));
                            }
                        }
                    }
                }
            }
            let device = match self.api.open_path(&path) {
                Ok(device) => Box::new(device) as Box<dyn HidIo>,
                Err(error) => {
                    messages.push(format!("无法打开 Nintendo 手柄：{error}"));
                    continue;
                }
            };
            let initialized = match initialize_controller(device.as_ref()) {
                Ok(initialized) => initialized,
                Err(error) => {
                    messages.push(format!("手柄初始化失败（PID {product_id:04X}）：{error}"));
                    continue;
                }
            };

            if let Some(message) = self.pool.attach(
                path_bytes.clone(),
                serial.as_deref(),
                device,
                initialized.command_counter,
                initialized.calibrations,
            ) {
                self.pool.queue_led_for_path(&path_bytes);
                messages.push(message);
            }
        }
        self.pool
            .slot_waiting
            .retain(|path| discovered_paths.contains(path));
        Ok(messages)
    }

    /// Poll every open HID handle once, updating its current normalized state.
    pub fn poll(&mut self, timeout: Duration) -> Vec<String> {
        self.pool.poll(timeout)
    }

    pub fn controllers(&self) -> Vec<ControllerInfo> {
        self.pool.controllers()
    }

    /// Configure whether fused orientation is produced. Disabling skips the
    /// per-report Madgwick updates (raw mode) and resets any stale pose.
    pub fn set_use_filtered_imu(&mut self, enabled: bool) {
        self.pool.use_filtered_imu = enabled;
        for controller in &mut self.pool.connected {
            if controller.use_filtered_imu != enabled {
                controller.use_filtered_imu = enabled;
                controller.motion.reset();
                controller.info.state.orientation = [1.0, 0.0, 0.0, 0.0];
            }
        }
    }

    /// Configure raw radial deadzone overrides (0 = use factory value, with a
    /// 200-count fallback). Updates already connected controllers immediately.
    pub fn set_stick_deadzones(&mut self, left: u16, right: u16) {
        self.pool.set_stick_deadzones(left, right);
    }

    /// Apply per-controller stationary IMU bias corrections and reset the
    /// orientation filter (used by manual calibration / initial connect).
    pub fn set_imu_bias(&mut self, mac: [u8; 6], gyro: [f32; 3], accel: [f32; 3]) -> bool {
        self.apply_imu_bias(mac, gyro, accel, true)
    }

    /// Apply a small automatic bias correction without resetting the fused
    /// orientation; used by slow drift compensation so DSU attitude does not
    /// jump while the filter adapts to the corrected samples.
    pub fn update_imu_bias(&mut self, mac: [u8; 6], gyro: [f32; 3], accel: [f32; 3]) -> bool {
        self.apply_imu_bias(mac, gyro, accel, false)
    }

    fn apply_imu_bias(
        &mut self,
        mac: [u8; 6],
        gyro: [f32; 3],
        accel: [f32; 3],
        reset_motion: bool,
    ) -> bool {
        let Some(controller) = self
            .pool
            .connected
            .iter_mut()
            .find(|pad| pad.info.mac == mac)
        else {
            return false;
        };
        if controller.imu_gyro_bias != gyro || controller.imu_accel_bias != accel {
            controller.imu_gyro_bias = gyro;
            controller.imu_accel_bias = accel;
            if reset_motion {
                controller.motion.reset();
            }
        }
        true
    }

    pub fn diagnostics(&self) -> Vec<ControllerDiagnostics> {
        self.pool.diagnostics()
    }

    /// Queue the latest rumble amplitude (0..=255) for a connected controller.
    /// Packets are encoded and written on the next `poll`, keeping HID writes
    /// on the polling thread and coalescing rapid force-feedback updates.
    pub fn set_rumble(&mut self, slot: u8, amplitude: u8) -> bool {
        self.pool.set_rumble(slot, amplitude)
    }

    /// Configure the HD-rumble low/high carrier frequencies in Hz.
    pub fn set_rumble_frequency(&mut self, low_hz: u16, high_hz: u16) {
        self.pool.rumble_low_hz = f64::from(low_hz);
        self.pool.rumble_high_hz = f64::from(high_hz);
    }

    /// Configure the Madgwick AHRS beta for newly connected controllers.
    pub fn set_ahrs_beta(&mut self, beta: f32) {
        self.pool.ahrs_beta = beta;
        for controller in &mut self.pool.connected {
            controller.motion.set_beta(beta);
        }
    }

    /// Configure the HOME LED and incremental player lights for newly
    /// connected controllers.
    pub fn set_led_options(&mut self, home_led_on: bool, use_incremental_lights: bool) {
        self.pool.home_led_on = home_led_on;
        self.pool.use_incremental_lights = use_incremental_lights;
    }

    /// Queue a power-off command for one controller slot.
    pub fn power_off(&mut self, slot: u8) -> bool {
        self.pool.power_off(slot)
    }

    /// Queue a power-off command for every connected controller.
    pub fn power_off_all(&mut self) {
        self.pool.power_off_all();
    }
}

impl Drop for ControllerManager {
    fn drop(&mut self) {
        self.cleanup_hidhide();
    }
}

impl ControllerPool {
    /// Update raw radial deadzone overrides (0 = automatic factory/fallback)
    /// and apply them to already connected controllers immediately.
    fn set_stick_deadzones(&mut self, left: u16, right: u16) {
        self.stick_deadzone_left = left;
        self.stick_deadzone_right = right;
        for controller in &mut self.connected {
            controller.calibrations[0].deadzone =
                resolve_stick_deadzone(left, controller.factory_deadzones[0]);
            controller.calibrations[1].deadzone =
                resolve_stick_deadzone(right, controller.factory_deadzones[1]);
        }
    }

    fn new() -> Self {
        Self {
            connected_paths: HashSet::new(),
            slot_waiting: HashSet::new(),
            connected: Vec::new(),
            rumble_low_hz: RUMBLE_LOW_FREQ_HZ,
            rumble_high_hz: RUMBLE_HIGH_FREQ_HZ,
            ahrs_beta: 0.05,
            use_filtered_imu: true,
            stick_deadzone_left: 0,
            stick_deadzone_right: 0,
            home_led_on: true,
            use_incremental_lights: true,
        }
    }

    fn led_mask(&self, slot: u8) -> u8 {
        let player_bits = if self.use_incremental_lights {
            ((1u16 << (slot.min(3) + 1)) - 1) as u8
        } else {
            1u8 << slot.min(3)
        };
        player_bits | if self.home_led_on { 0x10 } else { 0x00 }
    }

    fn queue_led_for_path(&mut self, path: &[u8]) {
        let mask = self
            .connected
            .iter()
            .find(|pad| pad.path == path)
            .map(|pad| {
                let slot = pad.info.slot;
                self.led_mask(slot)
            });
        if let (Some(mask), Some(controller)) =
            (mask, self.connected.iter_mut().find(|pad| pad.path == path))
        {
            controller.pending_led = Some(mask);
        }
    }

    fn power_off(&mut self, slot: u8) -> bool {
        let Some(controller) = self
            .connected
            .iter_mut()
            .find(|controller| controller.info.slot == slot)
        else {
            return false;
        };
        controller.pending_power_off = true;
        true
    }

    fn power_off_all(&mut self) {
        for controller in &mut self.connected {
            controller.pending_power_off = true;
        }
    }

    /// Register an already initialized controller under the lowest free slot.
    /// Returns `None` when the path is already connected or all slots are used.
    // Keeps the initialized HID transport and its protocol metadata together
    // at the point where the controller pool takes ownership.
    fn attach(
        &mut self,
        path: Vec<u8>,
        serial: Option<&str>,
        device: Box<dyn HidIo>,
        command_counter: u8,
        mut calibrations: [StickCalibration; 2],
    ) -> Option<String> {
        if self.connected_paths.contains(&path) {
            return None;
        }
        let slot = first_free_slot(&self.connected)?;
        let factory_deadzones = [calibrations[0].deadzone, calibrations[1].deadzone];
        calibrations[0].deadzone =
            resolve_stick_deadzone(self.stick_deadzone_left, factory_deadzones[0]);
        calibrations[1].deadzone =
            resolve_stick_deadzone(self.stick_deadzone_right, factory_deadzones[1]);
        let mut mac = [0; 6];
        if let Some(serial) = serial {
            if serial.len() >= 12 {
                let serial_bytes = serial.as_bytes();
                for index in 0..6 {
                    let chunk = &serial_bytes[index * 2..index * 2 + 2];
                    let pair = std::str::from_utf8(chunk).ok();
                    if let Some(value) = pair.and_then(|text| u8::from_str_radix(text, 16).ok()) {
                        mac[index] = value;
                    }
                }
            }
        }
        let info = ControllerInfo {
            slot,
            mac,
            state: ControllerState {
                connected: true,
                ..ControllerState::default()
            },
        };
        let message = "已连接 Switch Pro 手柄。";
        self.connected_paths.insert(path.clone());
        self.slot_waiting.remove(&path);
        self.connected.push(ConnectedController {
            info,
            path,
            calibrations,
            device,
            output_counter: command_counter,
            pending_rumble: None,
            pending_led: None,
            pending_power_off: false,
            simple_mode: false,
            last_mode_request: Instant::now(),
            mode_reassert_pending: false,
            mode_reassert_response_reported: false,
            reports_received: 0,
            invalid_reports: 0,
            last_report_id: None,
            last_motion_timestamp_us: None,
            last_report_interval_us: None,
            min_report_interval_us: None,
            max_report_interval_us: None,
            report_interval_sum_us: 0,
            report_interval_count: 0,
            last_report_received_at: None,
            last_host_interval_us: None,
            motion: MotionFusion::with_beta(self.ahrs_beta),
            use_filtered_imu: self.use_filtered_imu,
            factory_deadzones,
            imu_gyro_bias: [0.0; 3],
            imu_accel_bias: [0.0; 3],
        });
        Some(message.to_owned())
    }

    fn set_rumble(&mut self, slot: u8, amplitude: u8) -> bool {
        let Some(controller) = self
            .connected
            .iter_mut()
            .find(|controller| controller.info.slot == slot)
        else {
            return false;
        };
        controller.pending_rumble = Some(amplitude);
        true
    }

    fn poll(&mut self, timeout: Duration) -> Vec<String> {
        let timeout_ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        let mut messages = Vec::new();
        let mut dropped = Vec::new();
        for controller in &mut self.connected {
            if std::mem::take(&mut controller.pending_power_off) {
                let packet = build_subcommand_packet_with_data(
                    controller.output_counter,
                    SUBCMD_SET_HCI_STATE,
                    &[0x00],
                );
                controller.output_counter = controller.output_counter.wrapping_add(1) & 0x0f;
                let packet_len = OUTPUT_SUBCOMMAND_HEADER_LEN + 1;
                match controller.device.write(&packet[..packet_len]) {
                    Ok(written) if written >= packet_len => {
                        messages.push(format!("已关闭控制器 {} 的电源。", controller.info.slot));
                    }
                    Ok(written) => messages.push(format!(
                        "控制器 {} 关机命令只写入 {written}/{packet_len} 字节。",
                        controller.info.slot
                    )),
                    Err(error) => messages.push(format!(
                        "控制器 {} 关机命令写入失败：{error}",
                        controller.info.slot
                    )),
                }
                dropped.push(controller.path.clone());
                continue;
            }
            if let Some(led_mask) = controller.pending_led.take() {
                let packet = build_subcommand_packet_with_data(
                    controller.output_counter,
                    SUBCMD_SET_PLAYER_LIGHTS,
                    &[led_mask],
                );
                controller.output_counter = controller.output_counter.wrapping_add(1) & 0x0f;
                let packet_len = OUTPUT_SUBCOMMAND_HEADER_LEN + 1;
                if let Err(error) = controller.device.write(&packet[..packet_len]) {
                    messages.push(format!(
                        "控制器 {} LED 设置失败，已断开：{error}",
                        controller.info.slot
                    ));
                    dropped.push(controller.path.clone());
                    continue;
                }
            }
            if let Some(amplitude) = controller.pending_rumble.take() {
                let rumble =
                    encode_switch_rumble(amplitude, self.rumble_low_hz, self.rumble_high_hz);
                let packet = build_rumble_packet(controller.output_counter, &rumble);
                controller.output_counter = controller.output_counter.wrapping_add(1) & 0x0f;
                if let Err(error) = controller.device.write(&packet) {
                    messages.push(format!("手柄震动写入失败，已断开：{error}"));
                    dropped.push(controller.path.clone());
                    continue;
                }
            }
            let mut report = [0u8; INPUT_REPORT_BUFFER_LEN];
            match controller.device.read_timeout(&mut report, timeout_ms) {
                Ok(0) => {}
                Ok(length) => {
                    if let Some(reply) = controller.handle_report(&report[..length]) {
                        if !controller.mode_reassert_response_reported {
                            let result = match reply {
                                SubcommandReply::Ack => "已确认",
                                SubcommandReply::Nack => "被拒绝",
                            };
                            messages.push(format!(
                                "控制器 {} 重申 0x30 完整报告模式{result}。",
                                controller.info.slot
                            ));
                            controller.mode_reassert_response_reported = true;
                        }
                    }
                }
                Err(error) => {
                    messages.push(format!("手柄已断开：{error}"));
                    dropped.push(controller.path.clone());
                    // Do not send mode-switch writes to a handle that just failed.
                    continue;
                }
            }
            if controller.simple_mode
                && controller.last_mode_request.elapsed() >= MODE_REQUEST_INTERVAL
            {
                // Some pads acknowledge the one-time mode switch during
                // initialization but keep streaming 0x3F simple reports.
                // Periodically re-assert full 0x30 mode while 0x3F is seen.
                let packet = build_subcommand_packet(
                    controller.output_counter,
                    SUBCMD_SET_INPUT_REPORT_MODE,
                    INPUT_MODE_FULL,
                );
                controller.output_counter = controller.output_counter.wrapping_add(1) & 0x0f;
                let packet_len = OUTPUT_SUBCOMMAND_HEADER_LEN + 1;
                match controller.device.write(&packet[..packet_len]) {
                    // hidapi's Windows backend may report the HID descriptor's
                    // padded output length (49) even though we passed the
                    // protocol-sized command (12); any full-or-longer write
                    // count means the command was accepted by the API.
                    Ok(written) if written >= packet_len => {
                        controller.mode_reassert_pending = true;
                    }
                    Ok(written) => {
                        messages.push(format!(
                            "控制器 {} 完整报告模式命令只写入 {written}/{packet_len} 字节，已断开。",
                            controller.info.slot,
                        ));
                        dropped.push(controller.path.clone());
                        continue;
                    }
                    Err(error) => {
                        messages.push(format!(
                            "控制器 {} 重申完整报告模式失败，已断开：{error}",
                            controller.info.slot
                        ));
                        dropped.push(controller.path.clone());
                        continue;
                    }
                }
                controller.last_mode_request = Instant::now();
            }
        }
        if !dropped.is_empty() {
            for controller in &mut self.connected {
                if dropped.contains(&controller.path) {
                    controller.motion.reset();
                }
            }
            self.connected
                .retain(|controller| !dropped.contains(&controller.path));
            for path in dropped {
                self.connected_paths.remove(&path);
            }
        }
        messages
    }

    fn controllers(&self) -> Vec<ControllerInfo> {
        self.connected
            .iter()
            .map(|controller| controller.info.clone())
            .collect()
    }

    fn diagnostics(&self) -> Vec<ControllerDiagnostics> {
        self.connected
            .iter()
            .map(|controller| ControllerDiagnostics {
                slot: controller.info.slot,
                reports_received: controller.reports_received,
                invalid_reports: controller.invalid_reports,
                last_report_id: controller.last_report_id,
                last_report_interval_us: controller.last_report_interval_us,
                min_report_interval_us: controller.min_report_interval_us,
                max_report_interval_us: controller.max_report_interval_us,
                average_report_interval_us: (controller.report_interval_count > 0).then(|| {
                    (controller.report_interval_sum_us
                        / u128::from(controller.report_interval_count)) as u64
                }),
                last_host_interval_us: controller.last_host_interval_us,
            })
            .collect()
    }
}

fn resolve_stick_deadzone(override_value: u16, factory_value: u16) -> u16 {
    if override_value > 0 {
        override_value
    } else if factory_value > 0 {
        factory_value
    } else {
        FALLBACK_STICK_DEADZONE
    }
}

fn first_free_slot(connected: &[ConnectedController]) -> Option<u8> {
    (0..4).find(|slot| {
        connected
            .iter()
            .all(|controller| controller.info.slot != *slot)
    })
}

fn initialize_timeout_error(command: Option<u8>) -> HidError {
    let message = match command {
        Some(command) => format!("手柄初始化超时，子命令 0x{command:02X} 未确认"),
        None => "手柄初始化超时".to_owned(),
    };
    HidError::HidApiError { message }
}

fn remaining_until(deadline: Instant) -> Option<Duration> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    (!remaining.is_zero()).then_some(remaining)
}

/// Convert the time left before the deadline into a positive millisecond
/// timeout, rounding up so a sub-millisecond remainder does not turn into a
/// busy `read_timeout(0)` poll.
fn timeout_ms_for(remaining: Duration) -> i32 {
    let mut millis = remaining.as_millis();
    if !remaining.subsec_nanos().is_multiple_of(1_000_000) {
        millis += 1;
    }
    millis.clamp(1, i32::MAX as u128) as i32
}

#[derive(Debug)]
struct InitializedController {
    command_counter: u8,
    calibrations: [StickCalibration; 2],
}

fn initialize_controller(device: &dyn HidIo) -> Result<InitializedController, HidError> {
    initialize_controller_until(device, Instant::now() + INITIALIZE_TIMEOUT)
}

fn initialize_controller_until(
    device: &dyn HidIo,
    deadline: Instant,
) -> Result<InitializedController, HidError> {
    if remaining_until(deadline).is_none() {
        return Err(initialize_timeout_error(None));
    }
    device.set_blocking_mode(true)?;
    let mut command_counter = 0u8;
    // Enable IMU and vibration before reading calibration data. Set the full
    // input report mode last so the SPI subcommands cannot leave the pad in
    // simple-report mode (matching the original BetterJoy initialization).
    for (command, value) in [(SUBCMD_ENABLE_IMU, 0x01), (SUBCMD_ENABLE_VIBRATION, 0x01)] {
        send_subcommand(device, &mut command_counter, command, value, deadline)?;
    }
    let calibrations = read_controller_calibrations(device, &mut command_counter, deadline);
    send_subcommand(
        device,
        &mut command_counter,
        SUBCMD_SET_INPUT_REPORT_MODE,
        INPUT_MODE_FULL,
        deadline,
    )?;
    device.set_blocking_mode(false)?;
    Ok(InitializedController {
        command_counter,
        calibrations,
    })
}

/// Read left/right stick calibration for the Pro Controller. SPI failures or
/// invalid data fall back to factory calibration and finally the neutral
/// 12-bit default, never failing controller initialization.
fn read_controller_calibrations(
    device: &dyn HidIo,
    command_counter: &mut u8,
    deadline: Instant,
) -> [StickCalibration; 2] {
    [
        read_stick_calibration(
            device,
            command_counter,
            STICK_CALIBRATION_USER_LEFT,
            STICK_CALIBRATION_FACTORY_LEFT,
            STICK_DEADZONE_LEFT,
            deadline,
        ),
        read_stick_calibration(
            device,
            command_counter,
            STICK_CALIBRATION_USER_RIGHT,
            STICK_CALIBRATION_FACTORY_RIGHT,
            STICK_DEADZONE_RIGHT,
            deadline,
        ),
    ]
}

/// Parse the 12-bit deadzone value from a 16-byte factory deadzone record.
fn parse_stick_deadzone(data: &[u8]) -> Option<u16> {
    if data.len() < 5 {
        return None;
    }
    let value = ((u16::from(data[4]) << 8) & 0x0f00) | u16::from(data[3]);
    (1..=MAX_STICK_DEADZONE).contains(&value).then_some(value)
}

fn read_stick_deadzone(
    device: &dyn HidIo,
    command_counter: &mut u8,
    address: u16,
    deadline: Instant,
) -> u16 {
    read_spi(
        device,
        command_counter,
        address,
        STICK_DEADZONE_READ_LEN,
        deadline,
    )
    .ok()
    .and_then(|data| parse_stick_deadzone(&data))
    .unwrap_or(FALLBACK_STICK_DEADZONE)
}

fn read_stick_calibration(
    device: &dyn HidIo,
    command_counter: &mut u8,
    user_address: u16,
    factory_address: u16,
    deadzone_address: u16,
    deadline: Instant,
) -> StickCalibration {
    let mut calibration = StickCalibration::default();
    for address in [user_address, factory_address] {
        if remaining_until(deadline).is_none() {
            break;
        }
        let Ok(data) = read_spi(
            device,
            command_counter,
            address,
            STICK_CALIBRATION_LEN as u8,
            deadline,
        ) else {
            continue;
        };
        if let Some(parsed) = parse_stick_calibration(&data) {
            calibration = parsed;
            break;
        }
    }
    calibration.deadzone = read_stick_deadzone(device, command_counter, deadzone_address, deadline);
    calibration
}

fn read_spi(
    device: &dyn HidIo,
    command_counter: &mut u8,
    address: u16,
    length: u8,
    deadline: Instant,
) -> Result<Vec<u8>, HidError> {
    let address_low = (address & 0x00ff) as u8;
    let address_high = (address >> 8) as u8;
    let payload = [address_low, address_high, 0x00, 0x00, length];
    let data_len = usize::from(length);
    for _ in 0..SUBCOMMAND_ATTEMPTS {
        if remaining_until(deadline).is_none() {
            return Err(initialize_timeout_error(Some(SUBCMD_SPI_READ)));
        }
        let packet = build_subcommand_packet_with_data(*command_counter, SUBCMD_SPI_READ, &payload);
        *command_counter = (*command_counter).wrapping_add(1) & 0x0f;
        device.write(&packet[..OUTPUT_SUBCOMMAND_HEADER_LEN + payload.len()])?;

        let mut response = [0u8; INPUT_REPORT_BUFFER_LEN];
        for _ in 0..SUBCOMMAND_READ_ATTEMPTS {
            let Some(remaining) = remaining_until(deadline) else {
                return Err(initialize_timeout_error(Some(SUBCMD_SPI_READ)));
            };
            let read_length = device.read_timeout(&mut response, timeout_ms_for(remaining))?;
            if let Some(data) = spi_reply_data(
                &response[..read_length],
                SUBCMD_SPI_READ,
                address_low,
                address_high,
                data_len,
            ) {
                return Ok(data.to_vec());
            }
        }
    }
    if remaining_until(deadline).is_none() {
        Err(initialize_timeout_error(Some(SUBCMD_SPI_READ)))
    } else {
        Err(HidError::HidApiError {
            message: "手柄未返回 SPI 数据".to_owned(),
        })
    }
}

fn send_subcommand(
    device: &dyn HidIo,
    command_counter: &mut u8,
    command: u8,
    value: u8,
    deadline: Instant,
) -> Result<(), HidError> {
    for _ in 0..SUBCOMMAND_ATTEMPTS {
        if remaining_until(deadline).is_none() {
            return Err(initialize_timeout_error(Some(command)));
        }
        let packet = build_subcommand_packet(*command_counter, command, value);
        *command_counter = (*command_counter).wrapping_add(1) & 0x0f;
        device.write(&packet[..OUTPUT_SUBCOMMAND_HEADER_LEN + 1])?;

        let mut response = [0u8; INPUT_REPORT_BUFFER_LEN];
        for _ in 0..SUBCOMMAND_READ_ATTEMPTS {
            let Some(remaining) = remaining_until(deadline) else {
                return Err(initialize_timeout_error(Some(command)));
            };
            let length = device.read_timeout(&mut response, timeout_ms_for(remaining))?;
            match classify_subcommand_reply(&response[..length], command) {
                Some(SubcommandReply::Ack) => return Ok(()),
                // A NACK means the request was seen but rejected; retry it
                // instead of treating the echoed command byte as success.
                Some(SubcommandReply::Nack) => break,
                None => {}
            }
        }
    }
    if remaining_until(deadline).is_none() {
        Err(initialize_timeout_error(Some(command)))
    } else {
        Err(HidError::HidApiError {
            message: format!("手柄未确认子命令 0x{command:02X}"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_full_length_subcommand_packets_with_advancing_counter() {
        let packet = build_subcommand_packet(0x0f, SUBCMD_SET_INPUT_REPORT_MODE, INPUT_MODE_FULL);
        assert_eq!(packet.len(), OUTPUT_REPORT_LEN);
        assert_eq!(packet[0], 0x01);
        assert_eq!(packet[1], 0x0f);
        assert_eq!(&packet[2..10], &NEUTRAL_RUMBLE);
        assert_eq!(packet[10], 0x03);
        assert_eq!(packet[11], 0x30);
        assert!(packet[12..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn encodes_switch_rumble_amplitude_like_original_betterjoy() {
        assert_eq!(encode_switch_rumble(0, 40.0, 120.0), NEUTRAL_RUMBLE);
        assert_eq!(
            encode_switch_rumble(64, 40.0, 120.0),
            [0x4c, 0x48, 0x01, 0x52, 0x4c, 0x48, 0x01, 0x52]
        );
        assert_eq!(
            encode_switch_rumble(128, 40.0, 120.0),
            [0x4c, 0x88, 0x01, 0x62, 0x4c, 0x88, 0x01, 0x62]
        );
        assert_eq!(
            encode_switch_rumble(192, 40.0, 120.0),
            [0x4c, 0xac, 0x01, 0x6b, 0x4c, 0xac, 0x01, 0x6b]
        );
        assert_eq!(
            encode_switch_rumble(255, 40.0, 120.0),
            [0x4c, 0xc6, 0x01, 0x72, 0x4c, 0xc6, 0x01, 0x72]
        );
        assert_ne!(
            encode_switch_rumble(128, 160.0, 320.0),
            encode_switch_rumble(128, 40.0, 120.0)
        );
    }

    #[test]
    fn builds_rumble_only_packet_with_counter_and_rumble_at_offset_two() {
        let rumble = encode_switch_rumble(128, 40.0, 120.0);
        let packet = build_rumble_packet(0x12, &rumble);
        assert_eq!(packet.len(), OUTPUT_REPORT_LEN);
        assert_eq!(packet[0], 0x10);
        assert_eq!(packet[1], 0x02, "counter must be masked to four bits");
        assert_eq!(&packet[2..10], &rumble);
        assert!(packet[10..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn accepts_only_acknowledged_matching_subcommand_replies() {
        let mut reply = [0u8; INPUT_REPORT_BUFFER_LEN];
        reply[0] = REPORT_ID_SUBCOMMAND_REPLY;
        reply[13] = 0x80;
        reply[14] = SUBCMD_SET_INPUT_REPORT_MODE;
        assert_eq!(
            classify_subcommand_reply(&reply, SUBCMD_SET_INPUT_REPORT_MODE),
            Some(SubcommandReply::Ack)
        );

        // NACK (0x00) with the echoed subcommand must not count as success.
        reply[13] = 0x00;
        assert_eq!(
            classify_subcommand_reply(&reply, SUBCMD_SET_INPUT_REPORT_MODE),
            Some(SubcommandReply::Nack)
        );

        // Reply to another subcommand or non-0x21 input report is ignored.
        reply[13] = 0x80;
        assert_eq!(classify_subcommand_reply(&reply, SUBCMD_ENABLE_IMU), None);
        reply[0] = REPORT_ID_SIMPLE_HID;
        assert_eq!(
            classify_subcommand_reply(&reply, SUBCMD_SET_INPUT_REPORT_MODE),
            None
        );
    }

    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::rc::Rc;

    type ReadResult = Result<Vec<u8>, HidError>;

    #[derive(Clone)]
    struct FakeProbe {
        reads: Rc<RefCell<VecDeque<ReadResult>>>,
        writes: Rc<RefCell<Vec<Vec<u8>>>>,
        write_fails: Rc<Cell<bool>>,
        read_timeouts: Rc<RefCell<Vec<i32>>>,
        dropped: Rc<Cell<usize>>,
    }

    struct FakeHid {
        probe: FakeProbe,
        /// When set, `read_timeout` sleeps for the requested timeout before
        /// returning, emulating a silent device for deadline tests.
        sleep_for_timeout: bool,
    }

    impl FakeHid {
        #[allow(clippy::new_ret_no_self)]
        fn new(reads: Vec<ReadResult>) -> (Box<dyn HidIo>, FakeProbe) {
            Self::with_read_behavior(reads, false)
        }

        fn with_read_behavior(
            reads: Vec<ReadResult>,
            sleep_for_timeout: bool,
        ) -> (Box<dyn HidIo>, FakeProbe) {
            let probe = FakeProbe {
                reads: Rc::new(RefCell::new(reads.into())),
                writes: Rc::new(RefCell::new(Vec::new())),
                write_fails: Rc::new(Cell::new(false)),
                read_timeouts: Rc::new(RefCell::new(Vec::new())),
                dropped: Rc::new(Cell::new(0)),
            };
            (
                Box::new(Self {
                    probe: probe.clone(),
                    sleep_for_timeout,
                }),
                probe,
            )
        }
    }

    impl Drop for FakeHid {
        fn drop(&mut self) {
            self.probe.dropped.set(self.probe.dropped.get() + 1);
        }
    }

    impl HidIo for FakeHid {
        fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize, HidError> {
            self.probe.read_timeouts.borrow_mut().push(timeout_ms);
            if self.sleep_for_timeout && timeout_ms > 0 {
                std::thread::sleep(Duration::from_millis(timeout_ms as u64));
            }
            let next = self.probe.reads.borrow_mut().pop_front();
            match next {
                Some(Ok(report)) => {
                    let length = report.len().min(buf.len());
                    buf[..length].copy_from_slice(&report[..length]);
                    Ok(length)
                }
                Some(Err(error)) => Err(error),
                None => Ok(0),
            }
        }

        fn write(&self, data: &[u8]) -> Result<usize, HidError> {
            if self.probe.write_fails.get() {
                return Err(disconnect_error());
            }
            self.probe.writes.borrow_mut().push(data.to_vec());
            Ok(data.len())
        }

        fn set_blocking_mode(&self, _blocking: bool) -> Result<(), HidError> {
            Ok(())
        }
    }

    fn disconnect_error() -> HidError {
        HidError::HidApiError {
            message: "device disconnected".to_owned(),
        }
    }

    fn attach_fake(pool: &mut ControllerPool, path: Vec<u8>, reads: Vec<ReadResult>) -> FakeProbe {
        let (device, probe) = FakeHid::new(reads);
        let message = pool.attach(path, None, device, 0, [StickCalibration::default(); 2]);
        assert!(message.is_some());
        probe
    }

    fn slots(pool: &ControllerPool) -> Vec<u8> {
        pool.controllers().iter().map(|info| info.slot).collect()
    }

    #[test]
    fn read_error_removes_path_and_device_then_same_path_reconnects_in_freed_slot() {
        let mut pool = ControllerPool::new();
        let first = attach_fake(
            &mut pool,
            b"hid-path-a".to_vec(),
            vec![Err(disconnect_error())],
        );
        let second = attach_fake(&mut pool, b"hid-path-b".to_vec(), vec![]);
        assert_eq!(slots(&pool), vec![0, 1]);

        let messages = pool.poll(Duration::from_millis(1));
        assert_eq!(messages.len(), 1);
        assert!(messages[0].contains("手柄已断开"));
        assert_eq!(first.dropped.get(), 1);
        assert_eq!(second.dropped.get(), 0);
        assert_eq!(slots(&pool), vec![1]);
        assert!(!pool.connected_paths.contains(b"hid-path-a".as_slice()));
        assert!(pool.connected_paths.contains(b"hid-path-b".as_slice()));

        // Next periodic scan reopens the same path; it must not be blocked by a
        // stale connected_paths entry and must reuse the freed lowest slot.
        let reconnected = attach_fake(&mut pool, b"hid-path-a".to_vec(), vec![]);
        assert_eq!(slots(&pool), vec![1, 0]);
        assert_eq!(reconnected.dropped.get(), 0);
        assert!(pool.connected_paths.contains(b"hid-path-a".as_slice()));
    }

    #[test]
    fn slot_allocation_caps_at_four_and_reuses_only_the_freed_slot() {
        let mut pool = ControllerPool::new();
        let mut probes = Vec::new();
        for index in 0..4u8 {
            let reads = if index == 1 {
                vec![Err(disconnect_error())]
            } else {
                vec![]
            };
            probes.push(attach_fake(&mut pool, vec![b'p', index], reads));
        }
        assert_eq!(slots(&pool), vec![0, 1, 2, 3]);

        // A fifth controller must not silently share slot 3 or mark its path
        // connected.
        let (extra, _) = FakeHid::new(vec![]);
        assert!(pool
            .attach(
                b"fifth".to_vec(),
                None,
                extra,
                0,
                [StickCalibration::default(); 2],
            )
            .is_none());
        assert_eq!(slots(&pool), vec![0, 1, 2, 3]);
        assert!(!pool.connected_paths.contains(b"fifth".as_slice()));

        // Disconnecting slot 1 frees only that slot for the next controller.
        assert_eq!(pool.poll(Duration::from_millis(1)).len(), 1);
        assert_eq!(slots(&pool), vec![0, 2, 3]);
        let _fifth = attach_fake(&mut pool, b"fifth".to_vec(), vec![]);
        assert_eq!(slots(&pool), vec![0, 2, 3, 1]);
    }

    #[test]
    fn read_error_skips_simple_mode_reassert_on_the_failed_handle() {
        let mut pool = ControllerPool::new();
        let mut simple = vec![0u8; 12];
        simple[0] = REPORT_ID_SIMPLE_HID;
        let probe = attach_fake(
            &mut pool,
            b"simple".to_vec(),
            vec![Ok(simple), Err(disconnect_error())],
        );
        pool.connected[0].last_mode_request = Instant::now();

        assert!(pool.poll(Duration::from_millis(1)).is_empty());
        assert!(pool.connected[0].simple_mode);

        pool.connected[0].last_mode_request = Instant::now() - MODE_REQUEST_INTERVAL;
        let messages = pool.poll(Duration::from_millis(1));
        assert_eq!(messages.len(), 1);
        assert!(messages[0].contains("手柄已断开"));
        assert!(probe.writes.borrow().is_empty());
        assert!(pool.connected.is_empty());
        assert!(pool.connected_paths.is_empty());
    }

    #[test]
    fn rumble_and_simple_mode_reassert_share_the_output_counter() {
        let mut simple = vec![0u8; 12];
        simple[0] = REPORT_ID_SIMPLE_HID;
        let mut pool = ControllerPool::new();
        let probe = attach_fake(&mut pool, b"counter-sequence".to_vec(), vec![Ok(simple)]);

        // Initialization consumed output counters 0..=6. Rumble and the
        // subsequent mode reassert must continue one sequence, not restart.
        pool.connected[0].output_counter = 15;
        pool.connected[0].simple_mode = true;
        pool.connected[0].last_mode_request = Instant::now() - MODE_REQUEST_INTERVAL;
        assert!(pool.set_rumble(0, 128));

        assert!(pool.poll(Duration::from_millis(1)).is_empty());
        let writes = probe.writes.borrow();
        assert_eq!(writes.len(), 2);
        assert_eq!(writes[0][0], 0x10, "first output must be rumble");
        assert_eq!(writes[0][1], 15);
        assert_eq!(writes[1][0], 0x01, "second output must be a subcommand");
        assert_eq!(writes[1][1], 0, "counter must wrap at four bits");
        assert_eq!(pool.connected[0].output_counter, 1);
    }

    #[test]
    fn mode_reassert_ack_is_reported_without_counting_it_as_input_state() {
        let mut simple = vec![0u8; 12];
        simple[0] = REPORT_ID_SIMPLE_HID;
        let mut pool = ControllerPool::new();
        let probe = attach_fake(
            &mut pool,
            b"mode-ack".to_vec(),
            vec![Ok(simple), ack_reply(SUBCMD_SET_INPUT_REPORT_MODE)],
        );
        pool.connected[0].last_mode_request = Instant::now() - MODE_REQUEST_INTERVAL;
        assert!(pool.poll(Duration::from_millis(1)).is_empty());
        assert!(pool.connected[0].mode_reassert_pending);

        let messages = pool.poll(Duration::from_millis(1));
        assert_eq!(messages.len(), 1);
        assert!(messages[0].contains("重申 0x30 完整报告模式已确认"));
        assert!(!pool.connected[0].mode_reassert_pending);
        assert!(pool.connected[0].mode_reassert_response_reported);
        assert_eq!(pool.connected[0].invalid_reports, 0);
        assert_eq!(probe.writes.borrow().len(), 1);
    }

    #[test]
    fn attached_controller_continues_initialization_output_counter() {
        let (device, _) = FakeHid::new(vec![]);
        let mut pool = ControllerPool::new();
        assert!(pool
            .attach(
                b"counter-seed".to_vec(),
                None,
                device,
                11,
                [StickCalibration::default(); 2],
            )
            .is_some());
        assert_eq!(pool.connected[0].output_counter, 11);
    }

    fn ack_reply(command: u8) -> ReadResult {
        let mut reply = vec![0u8; 15];
        reply[0] = REPORT_ID_SUBCOMMAND_REPLY;
        reply[13] = 0x80;
        reply[14] = command;
        Ok(reply)
    }

    #[test]
    fn send_subcommand_fails_without_writing_when_deadline_has_passed() {
        let (device, probe) = FakeHid::new(vec![]);
        let mut counter = 0;
        let error = send_subcommand(
            device.as_ref(),
            &mut counter,
            SUBCMD_ENABLE_IMU,
            0x01,
            Instant::now(),
        )
        .unwrap_err();
        assert!(format!("{error}").contains("超时"));
        assert_eq!(counter, 0);
        assert!(probe.writes.borrow().is_empty());
        assert!(probe.read_timeouts.borrow().is_empty());
    }

    #[test]
    fn send_subcommand_read_timeout_uses_remaining_deadline_time() {
        let (device, probe) = FakeHid::with_read_behavior(vec![], true);
        let mut counter = 0;
        let deadline = Instant::now() + Duration::from_millis(60);
        let error = send_subcommand(
            device.as_ref(),
            &mut counter,
            SUBCMD_ENABLE_IMU,
            0x01,
            deadline,
        )
        .unwrap_err();
        assert!(format!("{error}").contains("超时"));
        assert_eq!(probe.writes.borrow().len(), 1);
        let timeouts = probe.read_timeouts.borrow();
        assert_eq!(
            timeouts.len(),
            1,
            "should stop reading once the deadline expires: {timeouts:?}"
        );
        assert!(
            timeouts[0] > 0 && timeouts[0] <= 60,
            "read_timeout must use the remaining deadline, got {timeouts:?}"
        );
    }

    #[test]
    fn initialize_controller_shares_one_deadline_across_subcommands() {
        let (device, probe) = FakeHid::with_read_behavior(vec![], true);
        let deadline = Instant::now() + Duration::from_millis(60);
        let error = initialize_controller_until(device.as_ref(), deadline).unwrap_err();
        assert!(format!("{error}").contains("超时"));
        assert_eq!(
            probe.writes.borrow().len(),
            1,
            "must not keep sending later subcommands after the deadline"
        );
        let timeouts = probe.read_timeouts.borrow();
        assert_eq!(timeouts.len(), 1);
        assert!(timeouts[0] > 0 && timeouts[0] <= 60);
    }

    #[test]
    fn initialize_controller_acknowledged_subcommands_complete_before_deadline() {
        let left = packed_calibration();
        let right = packed_calibration();
        let left_deadzone = deadzone_record(200);
        let right_deadzone = deadzone_record(260);
        let (device, probe) = FakeHid::new(vec![
            ack_reply(SUBCMD_ENABLE_IMU),
            ack_reply(SUBCMD_ENABLE_VIBRATION),
            spi_reply(STICK_CALIBRATION_USER_LEFT, &left),
            spi_reply(STICK_DEADZONE_LEFT, &left_deadzone),
            spi_reply(STICK_CALIBRATION_USER_RIGHT, &right),
            spi_reply(STICK_DEADZONE_RIGHT, &right_deadzone),
            ack_reply(SUBCMD_SET_INPUT_REPORT_MODE),
        ]);
        let initialized = initialize_controller(device.as_ref()).unwrap();
        assert_eq!(initialized.command_counter, 7);
        assert_eq!(
            initialized.calibrations[0],
            StickCalibration {
                deadzone: 200,
                ..parse_stick_calibration(&left).unwrap()
            }
        );
        assert_eq!(
            initialized.calibrations[1],
            StickCalibration {
                deadzone: 260,
                ..parse_stick_calibration(&right).unwrap()
            }
        );
        let writes = probe.writes.borrow();
        assert_eq!(writes.len(), 7);
        for (index, packet) in writes.iter().enumerate() {
            assert_eq!(usize::from(packet[1]), index);
        }
        assert_eq!(writes[0][10], SUBCMD_ENABLE_IMU);
        assert_eq!(writes[1][10], SUBCMD_ENABLE_VIBRATION);
        assert_eq!(writes[2][10], SUBCMD_SPI_READ);
        assert_eq!(&writes[2][11..16], &[0x12, 0x80, 0x00, 0x00, 9]);
        assert_eq!(writes[3][10], SUBCMD_SPI_READ);
        assert_eq!(&writes[3][11..16], &[0x86, 0x60, 0x00, 0x00, 16]);
        assert_eq!(writes[4][10], SUBCMD_SPI_READ);
        assert_eq!(&writes[4][11..16], &[0x1d, 0x80, 0x00, 0x00, 9]);
        assert_eq!(writes[5][10], SUBCMD_SPI_READ);
        assert_eq!(&writes[5][11..16], &[0x98, 0x60, 0x00, 0x00, 16]);
        assert_eq!(writes[6][10], SUBCMD_SET_INPUT_REPORT_MODE);
        assert_eq!(writes[6][11], INPUT_MODE_FULL);
        let timeouts = probe.read_timeouts.borrow();
        assert_eq!(timeouts.len(), 7);
        assert!(timeouts
            .iter()
            .all(|&ms| ms > 0 && ms <= INITIALIZE_TIMEOUT.as_millis() as i32));
    }

    fn packed_calibration_pair(x: u16, y: u16) -> [u8; 3] {
        [
            (x & 0xff) as u8,
            (((x >> 8) & 0x0f) | ((y & 0x0f) << 4)) as u8,
            (y >> 4) as u8,
        ]
    }

    fn packed_calibration() -> [u8; STICK_CALIBRATION_LEN] {
        let mut data = [0u8; STICK_CALIBRATION_LEN];
        data[0..3].copy_from_slice(&packed_calibration_pair(0x7a5, 0x6b4));
        data[3..6].copy_from_slice(&packed_calibration_pair(0x812, 0x7f3));
        data[6..9].copy_from_slice(&packed_calibration_pair(0x6c8, 0x75e));
        data
    }

    fn deadzone_record(value: u16) -> [u8; STICK_DEADZONE_READ_LEN as usize] {
        let mut data = [0u8; STICK_DEADZONE_READ_LEN as usize];
        data[3] = (value & 0xff) as u8;
        data[4] = ((value >> 8) & 0x0f) as u8;
        data
    }

    fn spi_reply(address: u16, data: &[u8]) -> ReadResult {
        let mut reply = vec![0u8; SPI_REPLY_DATA_OFFSET + data.len()];
        reply[0] = REPORT_ID_SUBCOMMAND_REPLY;
        reply[13] = 0x80;
        reply[14] = SUBCMD_SPI_READ;
        reply[15] = (address & 0x00ff) as u8;
        reply[16] = (address >> 8) as u8;
        reply[SPI_REPLY_DATA_OFFSET..].copy_from_slice(data);
        Ok(reply)
    }

    fn init_acks() -> Vec<ReadResult> {
        vec![
            ack_reply(SUBCMD_ENABLE_IMU),
            ack_reply(SUBCMD_ENABLE_VIBRATION),
        ]
    }

    fn spi_write_addresses(probe: &FakeProbe) -> Vec<u8> {
        probe
            .writes
            .borrow()
            .iter()
            .filter(|packet| packet[10] == SUBCMD_SPI_READ)
            .map(|packet| packet[11])
            .collect()
    }

    #[test]
    fn builds_spi_read_packet_with_little_endian_address_and_length() {
        let packet =
            build_subcommand_packet_with_data(0x03, SUBCMD_SPI_READ, &[0x1d, 0x80, 0x00, 0x00, 9]);
        assert_eq!(packet.len(), OUTPUT_REPORT_LEN);
        assert_eq!(packet[10], SUBCMD_SPI_READ);
        assert_eq!(&packet[11..16], &[0x1d, 0x80, 0x00, 0x00, 9]);
        assert!(packet[16..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn spi_reply_requires_matching_ack_command_address_and_full_length() {
        let data = packed_calibration();
        let mut reply = vec![0xaa; SPI_REPLY_DATA_OFFSET + STICK_CALIBRATION_LEN];
        reply[0] = REPORT_ID_SUBCOMMAND_REPLY;
        reply[13] = 0x80;
        reply[14] = SUBCMD_SPI_READ;
        reply[15] = 0x12;
        reply[16] = 0x80;
        reply[SPI_REPLY_DATA_OFFSET..].copy_from_slice(&data);
        assert_eq!(
            spi_reply_data(&reply, SUBCMD_SPI_READ, 0x12, 0x80, STICK_CALIBRATION_LEN),
            Some(data.as_slice())
        );
        // Wrong address, wrong subcommand, truncated data, or NACK are ignored.
        assert_eq!(spi_reply_data(&reply, SUBCMD_SPI_READ, 0x1d, 0x80, 9), None);
        assert_eq!(
            spi_reply_data(&reply, SUBCMD_ENABLE_IMU, 0x12, 0x80, 9),
            None
        );
        assert_eq!(
            spi_reply_data(
                &reply[..SPI_REPLY_DATA_OFFSET + 8],
                SUBCMD_SPI_READ,
                0x12,
                0x80,
                9
            ),
            None
        );
        reply[13] = 0x00;
        assert_eq!(spi_reply_data(&reply, SUBCMD_SPI_READ, 0x12, 0x80, 9), None);
    }

    #[test]
    fn read_spi_skips_unrelated_replies_and_extracts_data_at_offset_twenty() {
        let calibration = packed_calibration();
        let (device, probe) = FakeHid::new(vec![
            ack_reply(SUBCMD_ENABLE_IMU),
            spi_reply(STICK_CALIBRATION_USER_RIGHT, &calibration),
            spi_reply(STICK_CALIBRATION_USER_LEFT, &calibration),
        ]);
        let mut counter = 0;
        let data = read_spi(
            device.as_ref(),
            &mut counter,
            STICK_CALIBRATION_USER_LEFT,
            STICK_CALIBRATION_LEN as u8,
            Instant::now() + Duration::from_secs(1),
        )
        .unwrap();
        assert_eq!(data, calibration);
        assert_eq!(counter, 1);
        let writes = probe.writes.borrow();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0][10], SUBCMD_SPI_READ);
        assert_eq!(&writes[0][11..16], &[0x12, 0x80, 0x00, 0x00, 9]);
    }

    #[test]
    fn initialize_blank_user_calibration_falls_back_to_factory() {
        let factory = packed_calibration();
        let mut reads = init_acks();
        reads.push(spi_reply(
            STICK_CALIBRATION_USER_LEFT,
            &[0xff; STICK_CALIBRATION_LEN],
        ));
        reads.push(spi_reply(STICK_CALIBRATION_FACTORY_LEFT, &factory));
        reads.push(spi_reply(STICK_DEADZONE_LEFT, &[0xff; 16]));
        reads.push(spi_reply(
            STICK_CALIBRATION_USER_RIGHT,
            &[0xff; STICK_CALIBRATION_LEN],
        ));
        reads.push(spi_reply(STICK_CALIBRATION_FACTORY_RIGHT, &factory));
        reads.push(spi_reply(STICK_DEADZONE_RIGHT, &deadzone_record(300)));
        reads.push(ack_reply(SUBCMD_SET_INPUT_REPORT_MODE));
        let (device, probe) = FakeHid::new(reads);
        let initialized = initialize_controller(device.as_ref()).unwrap();
        assert_eq!(
            initialized.calibrations[0],
            StickCalibration {
                deadzone: FALLBACK_STICK_DEADZONE,
                ..parse_stick_calibration(&factory).unwrap()
            }
        );
        assert_eq!(
            initialized.calibrations[1],
            StickCalibration {
                deadzone: 300,
                ..parse_stick_calibration(&factory).unwrap()
            }
        );
        assert_eq!(
            spi_write_addresses(&probe),
            vec![0x12, 0x3d, 0x86, 0x1d, 0x46, 0x98]
        );
        assert_eq!(initialized.command_counter, 9);
    }

    #[test]
    fn initialize_reads_pro_calibrations_for_both_sticks() {
        let left_cal = packed_calibration();
        let mut right_factory = [0u8; STICK_CALIBRATION_LEN];
        right_factory[0..3].copy_from_slice(&packed_calibration_pair(0x6a0, 0x6b0));
        right_factory[3..6].copy_from_slice(&packed_calibration_pair(0x7f0, 0x800));
        right_factory[6..9].copy_from_slice(&packed_calibration_pair(0x700, 0x6f0));
        let mut reads = init_acks();
        reads.push(spi_reply(STICK_CALIBRATION_USER_LEFT, &left_cal));
        reads.push(spi_reply(STICK_DEADZONE_LEFT, &deadzone_record(180)));
        reads.push(spi_reply(
            STICK_CALIBRATION_USER_RIGHT,
            &[0xff; STICK_CALIBRATION_LEN],
        ));
        reads.push(spi_reply(STICK_CALIBRATION_FACTORY_RIGHT, &right_factory));
        reads.push(spi_reply(STICK_DEADZONE_RIGHT, &deadzone_record(240)));
        reads.push(ack_reply(SUBCMD_SET_INPUT_REPORT_MODE));
        let (device, probe) = FakeHid::new(reads);
        let initialized = initialize_controller(device.as_ref()).unwrap();
        assert_eq!(
            initialized.calibrations[0],
            StickCalibration {
                deadzone: 180,
                ..parse_stick_calibration(&left_cal).unwrap()
            }
        );
        assert_eq!(
            initialized.calibrations[1],
            StickCalibration {
                deadzone: 240,
                ..parse_stick_calibration(&right_factory).unwrap()
            }
        );
        assert_eq!(
            spi_write_addresses(&probe),
            vec![0x12, 0x86, 0x1d, 0x46, 0x98]
        );
        assert_eq!(initialized.command_counter, 8);
    }

    #[test]
    fn initialize_spi_read_failure_falls_back_to_factory_then_default() {
        let factory = packed_calibration();
        let mut reads = init_acks();
        reads.push(Err(disconnect_error()));
        reads.push(spi_reply(STICK_CALIBRATION_FACTORY_LEFT, &factory));
        reads.push(spi_reply(STICK_DEADZONE_LEFT, &deadzone_record(220)));
        reads.push(Err(disconnect_error()));
        reads.push(spi_reply(STICK_CALIBRATION_FACTORY_RIGHT, &factory));
        reads.push(spi_reply(STICK_DEADZONE_RIGHT, &deadzone_record(280)));
        reads.push(ack_reply(SUBCMD_SET_INPUT_REPORT_MODE));
        let (device, probe) = FakeHid::new(reads);
        let initialized = initialize_controller(device.as_ref()).unwrap();
        assert_eq!(
            initialized.calibrations[0],
            StickCalibration {
                deadzone: 220,
                ..parse_stick_calibration(&factory).unwrap()
            }
        );
        assert_eq!(
            initialized.calibrations[1],
            StickCalibration {
                deadzone: 280,
                ..parse_stick_calibration(&factory).unwrap()
            }
        );
        assert_eq!(
            spi_write_addresses(&probe),
            vec![0x12, 0x3d, 0x86, 0x1d, 0x46, 0x98]
        );

        let mut reads = init_acks();
        // Two failed calibration reads plus one failed deadzone read per stick.
        for _ in 0..6 {
            reads.push(Err(disconnect_error()));
        }
        reads.push(ack_reply(SUBCMD_SET_INPUT_REPORT_MODE));
        let (device, probe) = FakeHid::new(reads);
        let initialized = initialize_controller(device.as_ref()).unwrap();
        assert_eq!(
            initialized.calibrations,
            [StickCalibration {
                deadzone: FALLBACK_STICK_DEADZONE,
                ..StickCalibration::default()
            }; 2]
        );
        assert_eq!(
            spi_write_addresses(&probe),
            vec![0x12, 0x3d, 0x86, 0x1d, 0x46, 0x98]
        );
        assert_eq!(initialized.command_counter, 9);
    }

    #[test]
    fn connected_controller_applies_loaded_calibration_to_reports() {
        let left = StickCalibration {
            max_x: 1000,
            max_y: 800,
            center_x: 2000,
            center_y: 2000,
            min_x: 800,
            min_y: 1600,
            deadzone: 0,
        };
        let mut report = vec![0u8; 49];
        report[0] = REPORT_ID_STANDARD_FULL;
        report[2] = 0x80;
        report[6..9].copy_from_slice(&packed_calibration_pair(2500, 1200));
        let second = Ok(report.clone());
        let (device, _) = FakeHid::new(vec![Ok(report), second]);
        let mut pool = ControllerPool::new();
        assert!(pool
            .attach(
                b"calibrated".to_vec(),
                None,
                device,
                0,
                [left, StickCalibration::default()],
            )
            .is_some());
        assert!(pool.poll(Duration::from_millis(1)).is_empty());
        let controllers = pool.controllers();
        let expected = StickCalibration {
            deadzone: FALLBACK_STICK_DEADZONE,
            ..left
        }
        .normalize_stick(2500, 1200);
        assert!((controllers[0].state.sticks[0][0] - expected[0]).abs() < 0.001);
        assert!((controllers[0].state.sticks[0][1] - expected[1]).abs() < 0.001);
        assert!((expected[0] - 0.7317).abs() < 1e-3);
        assert!((expected[1] - 0.2683).abs() < 1e-3);

        // A configured override updates already-connected controllers at once:
        // the same raw report now uses the smaller 100-count deadzone.
        pool.set_stick_deadzones(100, 0);
        assert!(pool.poll(Duration::from_millis(1)).is_empty());
        let controllers = pool.controllers();
        let overridden = StickCalibration {
            deadzone: 100,
            ..left
        }
        .normalize_stick(2500, 1200);
        assert!((controllers[0].state.sticks[0][0] - overridden[0]).abs() < 0.001);
        assert!((controllers[0].state.sticks[0][1] - overridden[1]).abs() < 0.001);
        assert!(overridden[0] > expected[0]);
    }

    #[test]
    fn parses_deadzone_record_and_rejects_invalid_values() {
        assert_eq!(parse_stick_deadzone(&deadzone_record(200)), Some(200));
        assert_eq!(parse_stick_deadzone(&deadzone_record(1000)), Some(1000));
        assert_eq!(parse_stick_deadzone(&deadzone_record(0)), None);
        assert_eq!(parse_stick_deadzone(&deadzone_record(1001)), None);
        assert_eq!(parse_stick_deadzone(&deadzone_record(4095)), None);
        assert_eq!(parse_stick_deadzone(&[0u8; 4]), None);
        assert_eq!(parse_stick_deadzone(&[0xff; 16]), None);
    }

    #[test]
    fn poll_coalesces_pending_rumble_sends_rumble_only_packets_and_advances_counter() {
        let mut pool = ControllerPool::new();
        let probe = attach_fake(&mut pool, b"rumble".to_vec(), vec![]);
        assert!(pool.set_rumble(0, 192));
        // A newer amplitude replaces the pending one before the next poll.
        assert!(pool.set_rumble(0, 128));
        assert!(!pool.set_rumble(9, 255));

        assert!(pool.poll(Duration::from_millis(1)).is_empty());
        {
            let writes = probe.writes.borrow();
            assert_eq!(writes.len(), 1);
            assert_eq!(writes[0].len(), OUTPUT_REPORT_LEN);
            assert_eq!(writes[0][0], 0x10);
            assert_eq!(writes[0][1], 0);
            assert_eq!(&writes[0][2..10], &encode_switch_rumble(128, 40.0, 120.0));
            assert!(writes[0][10..].iter().all(|&byte| byte == 0));
        }

        // Nothing pending means no further HID writes.
        assert!(pool.poll(Duration::from_millis(1)).is_empty());
        assert_eq!(probe.writes.borrow().len(), 1);

        // Amplitude zero still sends a neutral packet, incrementing the counter.
        assert!(pool.set_rumble(0, 0));
        assert!(pool.poll(Duration::from_millis(1)).is_empty());
        let writes = probe.writes.borrow();
        assert_eq!(writes.len(), 2);
        assert_eq!(writes[1][1], 1);
        assert_eq!(&writes[1][2..10], &NEUTRAL_RUMBLE);
    }

    #[test]
    fn led_mask_includes_home_led_and_player_lights() {
        let mut pool = ControllerPool::new();
        assert_eq!(pool.led_mask(0), 0x11);
        assert_eq!(pool.led_mask(3), 0x1f);
        pool.home_led_on = false;
        pool.use_incremental_lights = false;
        assert_eq!(pool.led_mask(2), 0x04);
    }

    #[test]
    fn power_off_sends_hci_subcommand_and_releases_the_pad() {
        let mut pool = ControllerPool::new();
        let probe = attach_fake(&mut pool, b"power-off".to_vec(), vec![]);
        assert!(pool.power_off(0));
        assert!(!pool.power_off(9));
        let messages = pool.poll(Duration::from_millis(1));
        assert!(messages.iter().any(|message| message.contains("电源")));
        {
            let writes = probe.writes.borrow();
            assert_eq!(writes.len(), 1);
            assert_eq!(writes[0][0], 0x01);
            assert_eq!(writes[0][10], SUBCMD_SET_HCI_STATE);
            assert_eq!(writes[0][11], 0x00);
        }
        assert!(pool.connected.is_empty());
    }

    #[test]
    fn rumble_write_failure_removes_controller_without_panicking() {
        let mut pool = ControllerPool::new();
        let probe = attach_fake(&mut pool, b"rumble-fail".to_vec(), vec![]);
        assert!(pool.set_rumble(0, 255));
        probe.write_fails.set(true);

        let messages = pool.poll(Duration::from_millis(1));
        assert_eq!(messages.len(), 1);
        assert!(messages[0].contains("震动"));
        assert!(probe.writes.borrow().is_empty());
        assert!(pool.connected.is_empty());
        assert!(pool.connected_paths.is_empty());
    }

    /// Build a 49-byte 0x30 report with a timer tick (5 ms units), gravity on
    /// +Z and an optional +Z gyro sample.
    fn imu_full_report(timer: u8, gyro_z_raw: i16) -> ReadResult {
        let mut report = vec![0u8; FULL_REPORT_IMU_MIN_LEN];
        report[0] = REPORT_ID_STANDARD_FULL;
        report[1] = timer;
        let offset = 13 + 2 * 12;
        report[offset + 4..offset + 6].copy_from_slice(&4096i16.to_le_bytes());
        report[offset + 10..offset + 12].copy_from_slice(&gyro_z_raw.to_le_bytes());
        Ok(report)
    }

    fn orientation_norm(q: [f32; 4]) -> f32 {
        q.iter().map(|value| value * value).sum::<f32>().sqrt()
    }

    #[test]
    fn connected_static_imu_reports_keep_unit_identity_orientation() {
        let mut pool = ControllerPool::new();
        let _probe = attach_fake(
            &mut pool,
            b"static".to_vec(),
            vec![
                imu_full_report(0, 0),
                imu_full_report(3, 0),
                imu_full_report(6, 0),
            ],
        );
        for _ in 0..3 {
            assert!(pool.poll(Duration::from_millis(1)).is_empty());
        }
        let state = &pool.controllers()[0].state;
        assert_eq!(state.orientation, [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(state.motion_timestamp_us, 30_000);
    }

    #[test]
    fn connected_imu_reports_fuse_orientation_into_controller_state() {
        let mut pool = ControllerPool::new();
        let _probe = attach_fake(
            &mut pool,
            b"rotating".to_vec(),
            vec![
                imu_full_report(0, 4000),
                imu_full_report(3, 4000),
                imu_full_report(6, 4000),
            ],
        );
        // Each report integrates all three IMU samples, so the first report
        // already produces a unit orientation rotated around Z.
        pool.poll(Duration::from_millis(1));
        let first = pool.controllers()[0].state.orientation;
        assert_ne!(first, [1.0, 0.0, 0.0, 0.0]);
        assert!((orientation_norm(first) - 1.0).abs() < 1e-4);
        pool.poll(Duration::from_millis(1));
        let orientation = pool.controllers()[0].state.orientation;
        assert_ne!(orientation, first);
        assert!((orientation_norm(orientation) - 1.0).abs() < 1e-4);
        pool.poll(Duration::from_millis(1));
        let next = pool.controllers()[0].state.orientation;
        assert_ne!(next, orientation);
        assert!((orientation_norm(next) - 1.0).abs() < 1e-4);
        assert_eq!(pool.controllers()[0].state.motion_timestamp_us, 30_000);
        let diagnostics = pool.diagnostics();
        assert_eq!(diagnostics[0].last_report_interval_us, Some(15_000));
        assert_eq!(diagnostics[0].min_report_interval_us, Some(15_000));
        assert_eq!(diagnostics[0].average_report_interval_us, Some(15_000));
        assert_eq!(diagnostics[0].max_report_interval_us, Some(15_000));
    }

    #[test]
    fn raw_mode_skips_orientation_fusion_but_keeps_averaged_gyro() {
        let mut pool = ControllerPool::new();
        pool.use_filtered_imu = false;
        let _probe = attach_fake(
            &mut pool,
            b"raw-mode".to_vec(),
            vec![imu_full_report(0, 4000), imu_full_report(3, 4000)],
        );
        pool.poll(Duration::from_millis(1));
        pool.poll(Duration::from_millis(1));
        let state = &pool.controllers()[0].state;
        assert_eq!(state.orientation, [1.0, 0.0, 0.0, 0.0]);
        assert!(state.gyro[2] > 0.0);
        assert_eq!(state.motion_timestamp_us, 15_000);
    }

    #[test]
    fn reconnect_resets_motion_fusion_to_identity() {
        let mut pool = ControllerPool::new();
        attach_fake(
            &mut pool,
            b"same-path".to_vec(),
            vec![
                imu_full_report(0, 4000),
                imu_full_report(3, 4000),
                Err(disconnect_error()),
            ],
        );
        pool.poll(Duration::from_millis(1));
        pool.poll(Duration::from_millis(1));
        assert_ne!(
            pool.controllers()[0].state.orientation,
            [1.0, 0.0, 0.0, 0.0]
        );
        let messages = pool.poll(Duration::from_millis(1));
        assert_eq!(messages.len(), 1);
        assert!(pool.connected.is_empty());

        // Reattaching the same HID path starts a fresh filter and timing.
        let _probe = attach_fake(
            &mut pool,
            b"same-path".to_vec(),
            vec![imu_full_report(0, 0), imu_full_report(3, 0)],
        );
        pool.poll(Duration::from_millis(1));
        pool.poll(Duration::from_millis(1));
        let state = &pool.controllers()[0].state;
        assert_eq!(state.orientation, [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(state.motion_timestamp_us, 15_000);
    }
}
