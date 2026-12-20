//! Xbox 360 virtual controller output through the ViGEmBus driver.

use std::time::{Duration, Instant};

use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};

use crate::controller::{ControllerInfo, ControllerKind, ControllerState};

struct VirtualPad {
    slot: u8,
    target: Xbox360Wired<Client>,
    last_report: Option<XGamepad>,
}

/// Mirrors each connected physical controller to a virtual Xbox 360 pad.
#[derive(Default)]
pub struct XboxOutput {
    pads: Vec<VirtualPad>,
    retry_after: Option<Instant>,
}

impl XboxOutput {
    pub fn update(&mut self, controllers: &[ControllerInfo]) -> Vec<String> {
        self.pads.retain(|pad| {
            controllers
                .iter()
                .any(|controller| controller.slot == pad.slot && controller.state.connected)
        });

        let mut messages = Vec::new();
        for controller in controllers.iter().filter(|pad| pad.state.connected) {
            if self.pads.iter().all(|pad| pad.slot != controller.slot) {
                if self
                    .retry_after
                    .is_some_and(|deadline| Instant::now() < deadline)
                {
                    continue;
                }
                match attach(controller.slot) {
                    Ok(target) => {
                        self.pads.push(VirtualPad {
                            slot: controller.slot,
                            target,
                            last_report: None,
                        });
                        self.retry_after = None;
                        messages.push(format!(
                            "已为控制器 {} 创建虚拟 Xbox 360 手柄。",
                            controller.slot
                        ));
                    }
                    Err(error) => {
                        self.retry_after = Some(Instant::now() + Duration::from_secs(5));
                        messages.push(format!("ViGEm 虚拟手柄连接失败：{error:?}"));
                        break;
                    }
                }
            }

            let Some(pad) = self.pads.iter_mut().find(|pad| pad.slot == controller.slot) else {
                continue;
            };
            let report = map_to_xbox(&controller.kind, &controller.state);
            if pad.last_report != Some(report) {
                match pad.target.update(&report) {
                    Ok(()) => pad.last_report = Some(report),
                    Err(error) => messages.push(format!(
                        "虚拟 Xbox 360 手柄 {} 更新失败：{error:?}",
                        controller.slot
                    )),
                }
            }
        }
        messages
    }
}

fn attach(slot: u8) -> Result<VirtualPad, vigem_client::Error> {
    let client = Client::connect()?;
    let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
    target.plugin()?;
    target.wait_ready()?;
    Ok(VirtualPad {
        slot,
        target,
        last_report: None,
    })
}

/// Map the normalized BetterJoy state using the original single Joy-Con and
/// Pro Controller button assignments.
pub fn map_to_xbox(kind: &ControllerKind, state: &ControllerState) -> XGamepad {
    let pressed = |index: u8| state.buttons & (1 << index) != 0;
    let mut bits = 0u16;
    let mut set = |index: u8, flag: u16| {
        if pressed(index) {
            bits |= flag;
        }
    };

    match kind {
        ControllerKind::Pro | ControllerKind::Snes | ControllerKind::ThirdParty => {
            set(3, XButtons::UP);
            set(0, XButtons::DOWN);
            set(2, XButtons::LEFT);
            set(1, XButtons::RIGHT);
            set(8, XButtons::START);
            set(6, XButtons::BACK);
            set(10, XButtons::LTHUMB);
            set(17, XButtons::RTHUMB);
            set(11, XButtons::LB);
            set(18, XButtons::RB);
            set(7, XButtons::GUIDE);
            set(14, XButtons::A);
            set(13, XButtons::B);
            set(16, XButtons::X);
            set(15, XButtons::Y);
        }
        ControllerKind::JoyConLeft => {
            set(8, XButtons::START);
            set(9, XButtons::START);
            set(6, XButtons::BACK);
            set(7, XButtons::BACK | XButtons::GUIDE);
            set(4, XButtons::LB);
            set(5, XButtons::RB);
            set(10, XButtons::LTHUMB);
            set(2, XButtons::A);
            set(0, XButtons::B);
            set(3, XButtons::X);
            set(1, XButtons::Y);
        }
        ControllerKind::JoyConRight => {
            set(8, XButtons::START);
            set(9, XButtons::START);
            set(6, XButtons::BACK);
            set(7, XButtons::BACK | XButtons::GUIDE);
            set(4, XButtons::LB);
            set(5, XButtons::RB);
            set(0, XButtons::B);
            set(1, XButtons::A);
            set(3, XButtons::X);
            set(2, XButtons::Y);
        }
    }

    let (left_x, left_y, right_x, right_y) = match kind {
        ControllerKind::JoyConLeft => (
            -stick_signed(state.sticks[0][1]),
            stick_signed(state.sticks[0][0]),
            0.0,
            0.0,
        ),
        ControllerKind::JoyConRight => (
            stick_signed(state.sticks[1][1]),
            -stick_signed(state.sticks[1][0]),
            0.0,
            0.0,
        ),
        _ => (
            stick_signed(state.sticks[0][0]),
            stick_signed(state.sticks[0][1]),
            stick_signed(state.sticks[1][0]),
            stick_signed(state.sticks[1][1]),
        ),
    };

    let (left_trigger, right_trigger) = match kind {
        ControllerKind::Pro | ControllerKind::Snes | ControllerKind::ThirdParty => (
            if pressed(12) { u8::MAX } else { 0 },
            if pressed(19) { u8::MAX } else { 0 },
        ),
        ControllerKind::JoyConLeft => (
            if pressed(12) { u8::MAX } else { 0 },
            if pressed(11) { u8::MAX } else { 0 },
        ),
        ControllerKind::JoyConRight => (
            if pressed(11) { u8::MAX } else { 0 },
            if pressed(12) { u8::MAX } else { 0 },
        ),
    };

    XGamepad {
        buttons: XButtons::from(bits),
        left_trigger,
        right_trigger,
        thumb_lx: signed_axis_to_i16(left_x),
        thumb_ly: signed_axis_to_i16(left_y),
        thumb_rx: signed_axis_to_i16(right_x),
        thumb_ry: signed_axis_to_i16(right_y),
    }
}

fn stick_signed(value: f32) -> f32 {
    value.clamp(0.0, 1.0) * 2.0 - 1.0
}

fn signed_axis_to_i16(value: f32) -> i16 {
    (value.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_pro_buttons_triggers_and_centered_sticks() {
        let state = ControllerState {
            buttons: (1 << 3) | (1 << 14) | (1 << 18) | (1 << 12),
            sticks: [[0.5, 0.5]; 2],
            ..ControllerState::default()
        };
        let mapped = map_to_xbox(&ControllerKind::Pro, &state);
        assert_eq!(
            mapped.buttons.raw,
            XButtons::UP | XButtons::A | XButtons::RB
        );
        assert_eq!(mapped.left_trigger, 255);
        assert_eq!(mapped.thumb_lx, 0);
        assert_eq!(mapped.thumb_ly, 0);
        assert_eq!(mapped.thumb_rx, 0);
        assert_eq!(mapped.thumb_ry, 0);
    }

    #[test]
    fn maps_left_joycon_face_buttons_and_rotated_stick() {
        let state = ControllerState {
            buttons: (1 << 2) | (1 << 4),
            sticks: [[1.0, 0.5], [0.5, 0.5]],
            ..ControllerState::default()
        };
        let mapped = map_to_xbox(&ControllerKind::JoyConLeft, &state);
        assert_eq!(mapped.buttons.raw, XButtons::A | XButtons::LB);
        assert_eq!(mapped.thumb_lx, 0);
        assert_eq!(mapped.thumb_ly, i16::MAX);
    }
}
