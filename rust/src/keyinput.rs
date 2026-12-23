//! Windows input injection for the pure [`crate::keymap`] state machine.

use crate::keymap::{Action, Event};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_XDOWN,
    MOUSEEVENTF_XUP, MOUSEINPUT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SetCursorPos, SM_CXSCREEN, SM_CYSCREEN,
};

/// 查询某个虚拟键当前是否按下（用于体感激活/重新居中触发）。
pub fn is_key_down(vk: u16) -> bool {
    if vk == 0 || vk > 0xfe {
        return false;
    }
    unsafe { (GetAsyncKeyState(i32::from(vk)) as u16 & 0x8000) != 0 }
}

/// WindowsInput `ButtonCode`（1 左/2 右/3 中/4、5 侧键）对应的虚拟键。
fn mouse_button_vk(button: u16) -> Option<u16> {
    match button {
        1 => Some(0x01), // VK_LBUTTON
        2 => Some(0x02), // VK_RBUTTON
        3 => Some(0x04), // VK_MBUTTON
        4 => Some(0x05), // VK_XBUTTON1
        5 => Some(0x06), // VK_XBUTTON2
        _ => None,
    }
}

/// 查询某个 WindowsInput 鼠标按钮当前是否按下。
pub fn is_mouse_button_down(button: u16) -> bool {
    mouse_button_vk(button).is_some_and(is_key_down)
}

/// 把系统鼠标移动到主显示器中心（原版“Re-Centre Gyro”）。
pub fn recenter_cursor() {
    unsafe {
        let center_x = GetSystemMetrics(SM_CXSCREEN) / 2;
        let center_y = GetSystemMetrics(SM_CYSCREEN) / 2;
        SetCursorPos(center_x, center_y);
    }
}

/// Invalid mouse button identifier or a failed Windows `SendInput` call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputError {
    InvalidMouseButton {
        event_index: usize,
        button: u16,
    },
    SendInputFailed {
        event_index: usize,
        retry_event: Option<Event>,
    },
}

/// Apply keyboard and mouse events returned by [`crate::keymap::Keymap`].
/// Target-button transitions are intentionally ignored here; the caller
/// incorporates those into its virtual-controller button mask.
pub fn apply(events: &[Event]) -> Result<(), InputError> {
    for (event_index, event) in events.iter().enumerate() {
        let mut inputs = Vec::with_capacity(2);
        match *event {
            Event::Key { code, action } => {
                append_key(&mut inputs, code, action);
            }
            Event::Mouse { button, action } => {
                append_mouse(&mut inputs, button, action).map_err(|button| {
                    InputError::InvalidMouseButton {
                        event_index,
                        button,
                    }
                })?;
            }
            Event::TargetButton { .. } => {}
        }
        if inputs.len() == 2 {
            if !send_one(&inputs[0]) {
                return Err(InputError::SendInputFailed {
                    event_index,
                    retry_event: None,
                });
            }
            if !send_one(&inputs[1]) && !send_one(&inputs[1]) {
                // The click's down was accepted. Retry only its up event so
                // a transient failure cannot replay the click on the next pass.
                return Err(InputError::SendInputFailed {
                    event_index,
                    retry_event: release_event(*event),
                });
            }
        } else if let Some(input) = inputs.first() {
            if !send_one(input) {
                return Err(InputError::SendInputFailed {
                    event_index,
                    retry_event: None,
                });
            }
        }
    }
    Ok(())
}

fn release_event(event: Event) -> Option<Event> {
    match event {
        Event::Key { code, .. } => Some(Event::Key {
            code,
            action: Action::Up,
        }),
        Event::Mouse { button, .. } => Some(Event::Mouse {
            button,
            action: Action::Up,
        }),
        Event::TargetButton { .. } => None,
    }
}

fn send_one(input: &INPUT) -> bool {
    unsafe { SendInput(1, input, size_of::<INPUT>() as i32) == 1 }
}

fn append_key(inputs: &mut Vec<INPUT>, code: u16, action: Action) {
    let make = || INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: code,
                wScan: 0,
                dwFlags: 0,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let mut release = make();
    release.Anonymous.ki.dwFlags = KEYEVENTF_KEYUP;
    match action {
        Action::Click => {
            inputs.push(make());
            inputs.push(release);
        }
        Action::Down => inputs.push(make()),
        Action::Up => inputs.push(release),
    }
}

fn append_mouse(inputs: &mut Vec<INPUT>, button: u16, action: Action) -> Result<(), u16> {
    let (down, up, data) = match button {
        // Match WindowsInput.Events.ButtonCode values used by legacy config:
        // None=0, Left=1, Right=2, Middle=3, XButton1=4, XButton2=5.
        0 => return Ok(()),
        1 => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        2 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        3 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        4 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 1),
        5 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 2),
        _ => return Err(button),
    };
    let make = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    match action {
        Action::Click => {
            inputs.push(make(down));
            inputs.push(make(up));
        }
        Action::Down => inputs.push(make(down)),
        Action::Up => inputs.push(make(up)),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_button_ids_match_windowsinput_buttoncode() {
        let expected = [
            (1, MOUSEEVENTF_LEFTDOWN, 0),
            (2, MOUSEEVENTF_RIGHTDOWN, 0),
            (3, MOUSEEVENTF_MIDDLEDOWN, 0),
            (4, MOUSEEVENTF_XDOWN, 1),
            (5, MOUSEEVENTF_XDOWN, 2),
        ];
        for (button, flag, data) in expected {
            let mut inputs = Vec::new();
            append_mouse(&mut inputs, button, Action::Down).unwrap();
            assert_eq!(inputs.len(), 1);
            unsafe {
                assert_eq!(inputs[0].Anonymous.mi.dwFlags, flag);
                assert_eq!(inputs[0].Anonymous.mi.mouseData, data);
            }
        }
        let mut none = Vec::new();
        append_mouse(&mut none, 0, Action::Click).unwrap();
        assert!(none.is_empty());
        assert_eq!(append_mouse(&mut none, 6, Action::Down), Err(6));
    }

    #[test]
    fn maps_windows_input_mouse_buttons_to_virtual_keys() {
        assert_eq!(mouse_button_vk(0), None);
        assert_eq!(mouse_button_vk(1), Some(0x01));
        assert_eq!(mouse_button_vk(2), Some(0x02));
        assert_eq!(mouse_button_vk(3), Some(0x04));
        assert_eq!(mouse_button_vk(4), Some(0x05));
        assert_eq!(mouse_button_vk(5), Some(0x06));
        assert_eq!(mouse_button_vk(6), None);
        assert!(!is_key_down(0));
        assert!(!is_key_down(0xff));
    }

    #[test]
    fn failed_click_cleanup_retries_only_the_release_action() {
        assert_eq!(
            release_event(Event::Key {
                code: 0x41,
                action: Action::Click,
            }),
            Some(Event::Key {
                code: 0x41,
                action: Action::Up,
            })
        );
        assert_eq!(
            release_event(Event::Mouse {
                button: 1,
                action: Action::Click,
            }),
            Some(Event::Mouse {
                button: 1,
                action: Action::Up,
            })
        );
    }
}
