//! Nintendo Switch input report decoding (full 0x30 and simple HID 0x3F).

use crate::controller::ControllerState;

pub const REPORT_ID_SUBCOMMAND_REPLY: u8 = 0x21;
pub const REPORT_ID_STANDARD_FULL: u8 = 0x30;
pub const REPORT_ID_SIMPLE_HID: u8 = 0x3f;
const STANDARD_REPORT_MIN_LEN: usize = 12;
const IMU_REPORT_MIN_LEN: usize = 49;
const SIMPLE_REPORT_LEN: usize = 12;
/// Length of the packed stick calibration blob stored in controller SPI flash.
pub const STICK_CALIBRATION_LEN: usize = 9;

/// Stick calibration read from controller SPI flash.
///
/// `max_*` and `min_*` are travel distances above and below `center_*`, as
/// encoded by Nintendo's packed 12-bit calibration format rather than
/// absolute endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StickCalibration {
    pub max_x: u16,
    pub max_y: u16,
    pub center_x: u16,
    pub center_y: u16,
    pub min_x: u16,
    pub min_y: u16,
}

impl StickCalibration {
    /// Neutral 12-bit midpoint calibration used when SPI calibration is
    /// unavailable. It maps raw 0..=4095 linearly to 0.0..=1.0 with 2048 at 0.5.
    pub const DEFAULT: Self = Self {
        max_x: 2047,
        max_y: 2047,
        center_x: 2048,
        center_y: 2048,
        min_x: 2048,
        min_y: 2048,
    };

    /// Whether the calibration can safely be used to scale stick travel.
    pub fn is_valid(&self) -> bool {
        self.max_x > 0 && self.max_y > 0 && self.min_x > 0 && self.min_y > 0
    }

    fn normalize_x(self, value: u16) -> f32 {
        normalize_axis(value, self.max_x, self.center_x, self.min_x)
    }

    fn normalize_y(self, value: u16) -> f32 {
        normalize_axis(value, self.max_y, self.center_y, self.min_y)
    }
}

impl Default for StickCalibration {
    fn default() -> Self {
        Self::DEFAULT
    }
}

const DEFAULT_CALIBRATIONS: [StickCalibration; 2] = [StickCalibration::DEFAULT; 2];

/// Parse the 9-byte packed stick calibration blob returned by SPI address
/// `0x8012`/`0x801D` (user) or `0x603D`/`0x6046` (factory).
///
/// The blob stores three packed 12-bit pairs (max above center, center, min
/// below center), each laid out as `[x_low, x_high_nibble | y_low_nibble,
/// y_high]`. Short data, all-`0xFF` blank user slots, and calibrations with a
/// zero travel span are rejected with `None`.
pub fn parse_stick_calibration(data: &[u8]) -> Option<StickCalibration> {
    let data = data.get(..STICK_CALIBRATION_LEN)?;
    if data.iter().all(|&byte| byte == 0xff) {
        return None;
    }
    let max_x = u16::from(data[0]) | (u16::from(data[1] & 0x0f) << 8);
    let max_y = (u16::from(data[1]) >> 4) | (u16::from(data[2]) << 4);
    let center_x = u16::from(data[3]) | (u16::from(data[4] & 0x0f) << 8);
    let center_y = (u16::from(data[4]) >> 4) | (u16::from(data[5]) << 4);
    let min_x = u16::from(data[6]) | (u16::from(data[7] & 0x0f) << 8);
    let min_y = (u16::from(data[7]) >> 4) | (u16::from(data[8]) << 4);
    let calibration = StickCalibration {
        max_x,
        max_y,
        center_x,
        center_y,
        min_x,
        min_y,
    };
    calibration.is_valid().then_some(calibration)
}

/// Button indices are kept compatible with the original BetterJoy mapping.
/// Indices 4 and 5 are intentionally unused for Pro pads so later bits keep
/// the original BetterJoy positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Button {
    DpadDown = 0,
    DpadRight = 1,
    DpadLeft = 2,
    DpadUp = 3,
    Minus = 6,
    Home = 7,
    Plus = 8,
    Capture = 9,
    Stick = 10,
    Shoulder1 = 11,
    Shoulder2 = 12,
    B = 13,
    A = 14,
    Y = 15,
    X = 16,
    Stick2 = 17,
    Shoulder2_1 = 18,
    Shoulder2_2 = 19,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportError {
    TooShort,
    UnsupportedReportId(u8),
}

/// Decode a 0x30 Pro Controller report into the normalized state shared by
/// outputs. Uses the neutral 12-bit midpoint calibration; use
/// [`parse_standard_report_with_calibrations`] to supply SPI calibration.
pub fn parse_standard_report(report: &[u8]) -> Result<ControllerState, ReportError> {
    parse_standard_report_with_calibrations(report, &DEFAULT_CALIBRATIONS)
}

/// Decode a 0x30 Pro Controller report using per-stick SPI calibration.
///
/// `calibrations[0]` applies to the left stick and `calibrations[1]` to the
/// right stick. Each axis is normalized to `[0, 1]` with the calibrated
/// center at `0.5` and the calibrated max/min travel at `1.0`/`0.0`.
pub fn parse_standard_report_with_calibrations(
    report: &[u8],
    calibrations: &[StickCalibration; 2],
) -> Result<ControllerState, ReportError> {
    if report.len() < STANDARD_REPORT_MIN_LEN {
        return Err(ReportError::TooShort);
    }
    if report[0] != REPORT_ID_STANDARD_FULL {
        return Err(ReportError::UnsupportedReportId(report[0]));
    }

    let left_buttons = report[5];
    let right_buttons = report[3];
    let shared = report[4];
    let mut state = ControllerState {
        connected: true,
        battery: ((report[2] >> 4) / 2).min(4),
        ..ControllerState::default()
    };
    add_pro_buttons(&mut state.buttons, left_buttons, right_buttons, shared);
    state.sticks[0] = decode_stick(&report[6..9], &calibrations[0]);
    state.sticks[1] = decode_stick(&report[9..12], &calibrations[1]);

    if report.len() >= IMU_REPORT_MIN_LEN {
        // The Switch report carries three 5 ms samples; publish the newest one.
        let sample = 2;
        let offset = 13 + sample * 12;
        let accel_raw = [
            read_i16(report, offset),
            read_i16(report, offset + 2),
            read_i16(report, offset + 4),
        ];
        let gyro_raw = [
            read_i16(report, offset + 6),
            read_i16(report, offset + 8),
            read_i16(report, offset + 10),
        ];
        state.accel = accel_raw.map(|value| value as f32 * (9.80665 * 4.0 / 16384.0));
        state.gyro =
            gyro_raw.map(|value| value as f32 * (816.0 / 18642.0) * (std::f32::consts::PI / 180.0));
        state.motion_timestamp_us = report[1] as u64 * 5_000;
    }

    Ok(state)
}

/// Decode either a standard full report (0x30) or the 12-byte simple HID
/// report (0x3F) that Switch Pro Controllers stream over Bluetooth while in
/// simple mode or before the host switches them to full mode.
pub fn parse_report(report: &[u8]) -> Result<ControllerState, ReportError> {
    parse_report_with_calibrations(report, &DEFAULT_CALIBRATIONS)
}

/// Decode either a standard full report (0x30) or a simple HID report (0x3F)
/// using the supplied left/right stick calibrations.
pub fn parse_report_with_calibrations(
    report: &[u8],
    calibrations: &[StickCalibration; 2],
) -> Result<ControllerState, ReportError> {
    match report.first() {
        Some(&REPORT_ID_STANDARD_FULL) => {
            parse_standard_report_with_calibrations(report, calibrations)
        }
        Some(&REPORT_ID_SIMPLE_HID) => parse_simple_report_with_calibrations(report, calibrations),
        Some(&report_id) => Err(ReportError::UnsupportedReportId(report_id)),
        None => Err(ReportError::TooShort),
    }
}

/// Decode a simple HID-mode Pro Controller report (report id 0x3F).
///
/// Layout: buttons in bytes 1-2, hat switch in the low nibble of byte 3, and
/// four unsigned 16-bit little-endian axes (left X/Y, right X/Y) in bytes
/// 4-11 with 0x8000 as the neutral value. Simple reports carry no battery or
/// IMU data. Bytes beyond 12 are ignored because Windows' HID class driver
/// zero-pads Bluetooth reads up to the descriptor's InputReportByteLength.
/// Uses the neutral 12-bit midpoint calibration; use
/// [`parse_simple_report_with_calibrations`] to supply SPI calibration.
pub fn parse_simple_report(report: &[u8]) -> Result<ControllerState, ReportError> {
    parse_simple_report_with_calibrations(report, &DEFAULT_CALIBRATIONS)
}

/// Decode a simple HID-mode Pro Controller report (report id 0x3F) using
/// per-stick calibrations. The 16-bit axes are reduced to the 12-bit
/// calibration scale before applying the center/max/min mapping.
pub fn parse_simple_report_with_calibrations(
    report: &[u8],
    calibrations: &[StickCalibration; 2],
) -> Result<ControllerState, ReportError> {
    if report.len() < SIMPLE_REPORT_LEN {
        return Err(ReportError::TooShort);
    }
    if report[0] != REPORT_ID_SIMPLE_HID {
        return Err(ReportError::UnsupportedReportId(report[0]));
    }

    let low = report[1];
    let high = report[2];
    let hat = report[3] & 0x0f;
    let mut state = ControllerState {
        connected: true,
        ..ControllerState::default()
    };
    set_button(&mut state.buttons, Button::B, low & 0x01 != 0);
    set_button(&mut state.buttons, Button::A, low & 0x02 != 0);
    set_button(&mut state.buttons, Button::Y, low & 0x04 != 0);
    set_button(&mut state.buttons, Button::X, low & 0x08 != 0);
    set_button(&mut state.buttons, Button::Shoulder1, low & 0x10 != 0);
    set_button(&mut state.buttons, Button::Shoulder2_1, low & 0x20 != 0);
    set_button(&mut state.buttons, Button::Shoulder2, low & 0x40 != 0);
    set_button(&mut state.buttons, Button::Shoulder2_2, low & 0x80 != 0);
    set_button(&mut state.buttons, Button::Minus, high & 0x01 != 0);
    set_button(&mut state.buttons, Button::Plus, high & 0x02 != 0);
    set_button(&mut state.buttons, Button::Stick, high & 0x04 != 0);
    set_button(&mut state.buttons, Button::Stick2, high & 0x08 != 0);
    set_button(&mut state.buttons, Button::Home, high & 0x10 != 0);
    set_button(&mut state.buttons, Button::Capture, high & 0x20 != 0);
    add_hat_buttons(&mut state.buttons, hat);
    state.sticks[0] = decode_simple_stick(&report[4..8], &calibrations[0]);
    state.sticks[1] = decode_simple_stick(&report[8..12], &calibrations[1]);

    Ok(state)
}

fn add_hat_buttons(buttons: &mut u32, hat: u8) {
    let (up, right, down, left) = match hat & 0x0f {
        0 => (true, false, false, false),
        1 => (true, true, false, false),
        2 => (false, true, false, false),
        3 => (false, true, true, false),
        4 => (false, false, true, false),
        5 => (false, false, true, true),
        6 => (false, false, false, true),
        7 => (true, false, false, true),
        _ => (false, false, false, false),
    };
    set_button(buttons, Button::DpadUp, up);
    set_button(buttons, Button::DpadRight, right);
    set_button(buttons, Button::DpadDown, down);
    set_button(buttons, Button::DpadLeft, left);
}

fn decode_simple_stick(bytes: &[u8], calibration: &StickCalibration) -> [f32; 2] {
    let x = u16::from_le_bytes([bytes[0], bytes[1]]) >> 4;
    let y = u16::from_le_bytes([bytes[2], bytes[3]]) >> 4;
    [calibration.normalize_x(x), calibration.normalize_y(y)]
}

fn set_button(buttons: &mut u32, button: Button, pressed: bool) {
    if pressed {
        *buttons |= 1 << button as u8;
    }
}

fn add_pro_buttons(buttons: &mut u32, left: u8, right: u8, shared: u8) {
    set_button(buttons, Button::DpadDown, left & 0x01 != 0);
    set_button(buttons, Button::DpadUp, left & 0x02 != 0);
    set_button(buttons, Button::DpadRight, left & 0x04 != 0);
    set_button(buttons, Button::DpadLeft, left & 0x08 != 0);
    set_button(buttons, Button::Shoulder1, left & 0x40 != 0);
    set_button(buttons, Button::Shoulder2, left & 0x80 != 0);
    set_button(buttons, Button::B, right & 0x04 != 0);
    set_button(buttons, Button::A, right & 0x08 != 0);
    set_button(buttons, Button::X, right & 0x02 != 0);
    set_button(buttons, Button::Y, right & 0x01 != 0);
    set_button(buttons, Button::Shoulder2_1, right & 0x40 != 0);
    set_button(buttons, Button::Shoulder2_2, right & 0x80 != 0);
    set_button(buttons, Button::Minus, shared & 0x01 != 0);
    set_button(buttons, Button::Plus, shared & 0x02 != 0);
    set_button(buttons, Button::Stick2, shared & 0x04 != 0);
    set_button(buttons, Button::Stick, shared & 0x08 != 0);
    set_button(buttons, Button::Home, shared & 0x10 != 0);
    set_button(buttons, Button::Capture, shared & 0x20 != 0);
}

fn decode_stick(bytes: &[u8], calibration: &StickCalibration) -> [f32; 2] {
    let x = u16::from(bytes[0]) | (u16::from(bytes[1] & 0x0f) << 8);
    let y = (u16::from(bytes[1]) >> 4) | (u16::from(bytes[2]) << 4);
    [calibration.normalize_x(x), calibration.normalize_y(y)]
}

fn normalize_axis(value: u16, max: u16, center: u16, min: u16) -> f32 {
    let value = value.min(4095);
    let offset = value as f32 - center as f32;
    let travel = if offset >= 0.0 { max } else { min };
    let normalized = if travel == 0 {
        value as f32 / 4095.0
    } else {
        0.5 + 0.5 * offset / travel as f32
    };
    normalized.clamp(0.0, 1.0)
}

fn read_i16(report: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes([report[offset], report[offset + 1]])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn neutral_report() -> [u8; IMU_REPORT_MIN_LEN] {
        let mut report = [0; IMU_REPORT_MIN_LEN];
        report[0] = REPORT_ID_STANDARD_FULL;
        report[2] = 0x80; // full battery
        report
    }

    #[test]
    fn decodes_pro_dpad_shoulder_battery_and_left_stick() {
        let mut report = neutral_report();
        report[5] = 0x41; // down + L
        report[4] = 0x10; // HOME
        report[6..9].copy_from_slice(&[0xff, 0x0f, 0xff]);
        report[9..12].copy_from_slice(&[0x00, 0x08, 0x80]);

        let state = parse_standard_report(&report).unwrap();
        assert!(state.connected);
        assert_eq!(state.battery, 4);
        assert!(state.buttons & (1 << Button::DpadDown as u8) != 0);
        assert!(state.buttons & (1 << Button::Shoulder1 as u8) != 0);
        assert!(state.buttons & (1 << Button::Home as u8) != 0);
        assert!(state.sticks[0][0] > 0.99);
        assert_eq!(state.sticks[1], [0.5, 0.5]);
    }

    #[test]
    fn decodes_pro_face_buttons_and_imu_sample() {
        let mut report = neutral_report();
        report[1] = 12;
        report[3] = 0x0c; // A + B
        let sample = 13 + 2 * 12;
        report[sample..sample + 2].copy_from_slice(&4096i16.to_le_bytes());
        report[sample + 6..sample + 8].copy_from_slice(&100i16.to_le_bytes());

        let state = parse_standard_report(&report).unwrap();
        assert!(state.buttons & (1 << Button::A as u8) != 0);
        assert!(state.buttons & (1 << Button::B as u8) != 0);
        assert!((state.accel[0] - 9.80665).abs() < 0.001);
        assert!(state.gyro[0] > 0.0);
        assert_eq!(state.motion_timestamp_us, 60_000);
    }

    #[test]
    fn rejects_short_or_unrecognized_reports() {
        assert_eq!(parse_standard_report(&[0; 4]), Err(ReportError::TooShort));
        let mut report = neutral_report();
        report[0] = 0x3f;
        assert_eq!(
            parse_standard_report(&report),
            Err(ReportError::UnsupportedReportId(0x3f))
        );
        assert_eq!(parse_report(&[]), Err(ReportError::TooShort));
        assert_eq!(
            parse_report(&[0; 4]),
            Err(ReportError::UnsupportedReportId(0))
        );
        assert_eq!(
            parse_report(&[0x31, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            Err(ReportError::UnsupportedReportId(0x31))
        );
    }

    #[test]
    fn decodes_pro_simple_hid_report() {
        let mut report = [0u8; SIMPLE_REPORT_LEN];
        report[0] = REPORT_ID_SIMPLE_HID;
        report[1] = 0x21; // B (0x01) + R (0x20)
        report[2] = 0x0d; // Minus (0x01), Left Stick (0x04), Right Stick (0x08)
        report[3] = 0x02; // hat right
        report[4..6].copy_from_slice(&0xffffu16.to_le_bytes());
        report[6..8].copy_from_slice(&0x0000u16.to_le_bytes());
        report[8..10].copy_from_slice(&0x8000u16.to_le_bytes());
        report[10..12].copy_from_slice(&0x4000u16.to_le_bytes());

        let state = parse_report(&report).unwrap();
        assert!(state.connected);
        assert!(state.buttons & (1 << Button::B as u8) != 0);
        assert!(state.buttons & (1 << Button::Shoulder2_1 as u8) != 0);
        assert!(state.buttons & (1 << Button::Minus as u8) != 0);
        assert!(state.buttons & (1 << Button::Stick as u8) != 0);
        assert!(state.buttons & (1 << Button::Stick2 as u8) != 0);
        assert!(state.buttons & (1 << Button::DpadRight as u8) != 0);
        assert!(state.buttons & (1 << Button::DpadUp as u8) == 0);
        assert_eq!(state.sticks[0], [1.0, 0.0]);
        assert!((state.sticks[1][0] - 0.5).abs() < 0.001);
        assert!((state.sticks[1][1] - 0.25).abs() < 0.001);
        assert_eq!(state.battery, 0);
        assert_eq!(state.motion_timestamp_us, 0);
    }

    #[test]
    fn decodes_padded_simple_hid_report_like_windows_bluetooth() {
        // Windows zero-pads Bluetooth reads to the 362-byte descriptor length.
        let mut report = [0u8; 362];
        report[0] = REPORT_ID_SIMPLE_HID;
        report[1] = 0x02; // A
        report[3] = 0x08; // hat neutral
        report[4..6].copy_from_slice(&0x8000u16.to_le_bytes());
        report[6..8].copy_from_slice(&0x8000u16.to_le_bytes());
        report[8..10].copy_from_slice(&0x8000u16.to_le_bytes());
        report[10..12].copy_from_slice(&0x8000u16.to_le_bytes());

        let state = parse_report(&report).unwrap();
        assert!(state.buttons & (1 << Button::A as u8) != 0);
        assert_eq!(state.buttons & (1 << Button::DpadUp as u8), 0);
        assert!((state.sticks[0][0] - 0.5).abs() < 0.001);
        assert!((state.sticks[1][1] - 0.5).abs() < 0.001);
    }

    #[test]
    fn simple_hid_report_rejects_short_samples() {
        assert_eq!(
            parse_simple_report(&[REPORT_ID_SIMPLE_HID, 0, 0, 8]),
            Err(ReportError::TooShort)
        );
    }

    fn pack_12_bit_pair(x: u16, y: u16) -> [u8; 3] {
        [
            (x & 0xff) as u8,
            (((x >> 8) & 0x0f) | ((y & 0x0f) << 4)) as u8,
            (y >> 4) as u8,
        ]
    }

    fn pack_stick_calibration(
        max_xy: (u16, u16),
        center_xy: (u16, u16),
        min_xy: (u16, u16),
    ) -> [u8; STICK_CALIBRATION_LEN] {
        let mut data = [0u8; STICK_CALIBRATION_LEN];
        data[0..3].copy_from_slice(&pack_12_bit_pair(max_xy.0, max_xy.1));
        data[3..6].copy_from_slice(&pack_12_bit_pair(center_xy.0, center_xy.1));
        data[6..9].copy_from_slice(&pack_12_bit_pair(min_xy.0, min_xy.1));
        data
    }

    #[test]
    fn parses_packed_twelve_bit_stick_calibration_and_rejects_invalid_blobs() {
        let data = pack_stick_calibration((0x7a5, 0x6b4), (0x812, 0x7f3), (0x6c8, 0x75e));
        let calibration = parse_stick_calibration(&data).unwrap();
        assert_eq!(calibration.max_x, 0x7a5);
        assert_eq!(calibration.max_y, 0x6b4);
        assert_eq!(calibration.center_x, 0x812);
        assert_eq!(calibration.center_y, 0x7f3);
        assert_eq!(calibration.min_x, 0x6c8);
        assert_eq!(calibration.min_y, 0x75e);
        assert!(calibration.is_valid());

        assert_eq!(parse_stick_calibration(&data[..8]), None);
        assert_eq!(
            parse_stick_calibration(&[0xff; STICK_CALIBRATION_LEN]),
            None
        );
        assert_eq!(parse_stick_calibration(&[0; STICK_CALIBRATION_LEN]), None);

        // A zero max travel is unusable because it would divide by zero.
        let mut zero_max = data;
        zero_max[0] = 0;
        zero_max[1] &= 0xf0;
        assert_eq!(parse_stick_calibration(&zero_max), None);
    }

    #[test]
    fn applies_per_stick_calibration_to_standard_reports() {
        let left = StickCalibration {
            max_x: 1600,
            max_y: 1500,
            center_x: 2100,
            center_y: 2000,
            min_x: 1400,
            min_y: 1700,
        };
        let right = StickCalibration {
            max_x: 1700,
            max_y: 1800,
            center_x: 1900,
            center_y: 2100,
            min_x: 1600,
            min_y: 1500,
        };
        let calibrations = [left, right];
        let mut report = neutral_report();
        // Left stick: half travel up/right and down/left -> [0.75, 0.25].
        report[6..9].copy_from_slice(&pack_12_bit_pair(2100 + 800, 2000 - 850));
        // Right stick: full max X and full min Y -> [1.0, 0.0].
        report[9..12].copy_from_slice(&pack_12_bit_pair(1900 + 1700, 2100 - 1500));

        let state = parse_report_with_calibrations(&report, &calibrations).unwrap();
        assert!((state.sticks[0][0] - 0.75).abs() < 0.001);
        assert!((state.sticks[0][1] - 0.25).abs() < 0.001);
        assert_eq!(state.sticks[1], [1.0, 0.0]);

        report[6..9].copy_from_slice(&pack_12_bit_pair(2100, 2000));
        let centered = parse_standard_report_with_calibrations(&report, &calibrations).unwrap();
        assert_eq!(centered.sticks[0], [0.5, 0.5]);
    }

    #[test]
    fn applies_calibration_to_simple_hid_report_axes() {
        let left = StickCalibration {
            max_x: 1600,
            max_y: 1500,
            center_x: 2000,
            center_y: 2000,
            min_x: 1600,
            min_y: 1600,
        };
        let calibrations = [left, StickCalibration::DEFAULT];
        let mut report = [0u8; SIMPLE_REPORT_LEN];
        report[0] = REPORT_ID_SIMPLE_HID;
        report[3] = 0x08;
        // 12-bit raw x = 2400 (center + max/4) -> 0.625; y = 1200 -> 0.25.
        report[4..6].copy_from_slice(&(2400u16 << 4).to_le_bytes());
        report[6..8].copy_from_slice(&(1200u16 << 4).to_le_bytes());

        let state = parse_report_with_calibrations(&report, &calibrations).unwrap();
        assert!((state.sticks[0][0] - 0.625).abs() < 0.001);
        assert!((state.sticks[0][1] - 0.25).abs() < 0.001);
    }
}
