//! Nintendo Switch input report decoding (report id 0x30).

use crate::controller::ControllerState;

const REPORT_ID_STANDARD_FULL: u8 = 0x30;
const STANDARD_REPORT_MIN_LEN: usize = 12;
const IMU_REPORT_MIN_LEN: usize = 49;

/// Physical layout selected by a detected device's product id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerSide {
    LeftJoyCon,
    RightJoyCon,
    ProController,
}

/// Button indices are kept compatible with the original BetterJoy mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Button {
    DpadDown = 0,
    DpadRight = 1,
    DpadLeft = 2,
    DpadUp = 3,
    Sl = 4,
    Sr = 5,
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

/// Decode a 0x30 controller report into the normalized state shared by outputs.
/// Stick calibration uses the 12-bit midpoint until SPI calibration is loaded.
pub fn parse_standard_report(
    report: &[u8],
    side: ControllerSide,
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

    match side {
        ControllerSide::LeftJoyCon => {
            add_left_joycon_buttons(&mut state.buttons, left_buttons, shared);
            state.sticks[0] = decode_stick(&report[6..9]);
        }
        ControllerSide::RightJoyCon => {
            add_right_joycon_buttons(&mut state.buttons, right_buttons, shared);
            state.sticks[1] = decode_stick(&report[9..12]);
        }
        ControllerSide::ProController => {
            add_left_joycon_buttons(&mut state.buttons, left_buttons, shared);
            add_pro_face_buttons(&mut state.buttons, right_buttons, shared);
            state.sticks[0] = decode_stick(&report[6..9]);
            state.sticks[1] = decode_stick(&report[9..12]);
        }
    }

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

fn set_button(buttons: &mut u32, button: Button, pressed: bool) {
    if pressed {
        *buttons |= 1 << button as u8;
    }
}

fn add_left_joycon_buttons(buttons: &mut u32, left: u8, shared: u8) {
    set_button(buttons, Button::DpadDown, left & 0x01 != 0);
    set_button(buttons, Button::DpadUp, left & 0x02 != 0);
    set_button(buttons, Button::DpadRight, left & 0x04 != 0);
    set_button(buttons, Button::DpadLeft, left & 0x08 != 0);
    set_button(buttons, Button::Sl, left & 0x20 != 0);
    set_button(buttons, Button::Sr, left & 0x10 != 0);
    set_button(buttons, Button::Shoulder1, left & 0x40 != 0);
    set_button(buttons, Button::Shoulder2, left & 0x80 != 0);
    add_shared_buttons(buttons, shared, true);
}

fn add_right_joycon_buttons(buttons: &mut u32, right: u8, shared: u8) {
    // A single right Joy-Con's face buttons occupy the traditional d-pad slots.
    set_button(buttons, Button::DpadDown, right & 0x04 != 0); // B
    set_button(buttons, Button::DpadRight, right & 0x08 != 0); // A
    set_button(buttons, Button::DpadUp, right & 0x02 != 0); // X
    set_button(buttons, Button::DpadLeft, right & 0x01 != 0); // Y
    set_button(buttons, Button::Sl, right & 0x20 != 0);
    set_button(buttons, Button::Sr, right & 0x10 != 0);
    set_button(buttons, Button::Shoulder1, right & 0x40 != 0);
    set_button(buttons, Button::Shoulder2, right & 0x80 != 0);
    add_shared_buttons(buttons, shared, false);
}

fn add_pro_face_buttons(buttons: &mut u32, right: u8, shared: u8) {
    set_button(buttons, Button::B, right & 0x04 != 0);
    set_button(buttons, Button::A, right & 0x08 != 0);
    set_button(buttons, Button::X, right & 0x02 != 0);
    set_button(buttons, Button::Y, right & 0x01 != 0);
    set_button(buttons, Button::Stick2, shared & 0x04 != 0);
    set_button(buttons, Button::Shoulder2_1, right & 0x40 != 0);
    set_button(buttons, Button::Shoulder2_2, right & 0x80 != 0);
}

fn add_shared_buttons(buttons: &mut u32, shared: u8, left_layout: bool) {
    set_button(buttons, Button::Minus, shared & 0x01 != 0);
    set_button(buttons, Button::Plus, shared & 0x02 != 0);
    set_button(
        buttons,
        Button::Stick,
        shared & if left_layout { 0x08 } else { 0x04 } != 0,
    );
    set_button(buttons, Button::Home, shared & 0x10 != 0);
    set_button(buttons, Button::Capture, shared & 0x20 != 0);
}

fn decode_stick(bytes: &[u8]) -> [f32; 2] {
    let x = u16::from(bytes[0]) | (u16::from(bytes[1] & 0x0f) << 8);
    let y = (u16::from(bytes[1]) >> 4) | (u16::from(bytes[2]) << 4);
    [normalize_axis(x), normalize_axis(y)]
}

fn normalize_axis(value: u16) -> f32 {
    (value.min(4095) as f32 / 4095.0).clamp(0.0, 1.0)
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
    fn decodes_left_joycon_buttons_battery_and_stick() {
        let mut report = neutral_report();
        report[5] = 0x41; // down + L
        report[4] = 0x10; // HOME
        report[6..9].copy_from_slice(&[0xff, 0x0f, 0xff]);

        let state = parse_standard_report(&report, ControllerSide::LeftJoyCon).unwrap();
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

        let state = parse_standard_report(&report, ControllerSide::ProController).unwrap();
        assert!(state.buttons & (1 << Button::A as u8) != 0);
        assert!(state.buttons & (1 << Button::B as u8) != 0);
        assert!((state.accel[0] - 9.80665).abs() < 0.001);
        assert!(state.gyro[0] > 0.0);
        assert_eq!(state.motion_timestamp_us, 60_000);
    }

    #[test]
    fn decodes_right_joycon_face_layout_and_right_stick() {
        let mut report = neutral_report();
        report[3] = 0x0e; // B, A, and X on the right Joy-Con
        report[9..12].copy_from_slice(&[0xff, 0x0f, 0xff]);

        let state = parse_standard_report(&report, ControllerSide::RightJoyCon).unwrap();
        assert!(state.buttons & (1 << Button::DpadDown as u8) != 0);
        assert!(state.buttons & (1 << Button::DpadRight as u8) != 0);
        assert!(state.buttons & (1 << Button::DpadUp as u8) != 0);
        assert!(state.sticks[1][0] > 0.99);
        assert_eq!(state.sticks[0], [0.5, 0.5]);
    }

    #[test]
    fn rejects_short_or_unrecognized_reports() {
        assert_eq!(
            parse_standard_report(&[0; 4], ControllerSide::LeftJoyCon),
            Err(ReportError::TooShort)
        );
        let mut report = neutral_report();
        report[0] = 0x3f;
        assert_eq!(
            parse_standard_report(&report, ControllerSide::LeftJoyCon),
            Err(ReportError::UnsupportedReportId(0x3f))
        );
    }
}
