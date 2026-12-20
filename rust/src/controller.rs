use std::net::SocketAddr;

/// Controller families supported by the original BetterJoy project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerKind {
    JoyConLeft,
    JoyConRight,
    Pro,
    Snes,
    ThirdParty,
}

impl ControllerKind {
    pub fn dsu_model(self) -> u8 {
        match self {
            Self::JoyConLeft => 3,
            Self::JoyConRight => 4,
            Self::Pro => 2,
            Self::Snes | Self::ThirdParty => 0,
        }
    }
}

/// Normalized input and motion state shared by HID, XInput/DS4 and DSU backends.
#[derive(Debug, Clone, PartialEq)]
pub struct ControllerState {
    pub connected: bool,
    pub battery: u8,
    pub buttons: u32,
    /// Left and right sticks as normalized [0, 1] coordinates.
    pub sticks: [[f32; 2]; 2],
    /// Acceleration in m/s², ordered x/y/z.
    pub accel: [f32; 3],
    /// Angular velocity in rad/s, ordered x/y/z.
    pub gyro: [f32; 3],
    /// Fused quaternion in w/x/y/z order.
    pub orientation: [f32; 4],
    pub motion_timestamp_us: u64,
}

impl Default for ControllerState {
    fn default() -> Self {
        Self {
            connected: false,
            battery: 0,
            buttons: 0,
            sticks: [[0.5, 0.5]; 2],
            accel: [0.0; 3],
            gyro: [0.0; 3],
            orientation: [1.0, 0.0, 0.0, 0.0],
            motion_timestamp_us: 0,
        }
    }
}

/// A stable slot exposed to clients. The MAC is the Bluetooth address when known.
#[derive(Debug, Clone, PartialEq)]
pub struct ControllerInfo {
    pub slot: u8,
    pub kind: ControllerKind,
    pub mac: [u8; 6],
    pub state: ControllerState,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DsuClient {
    pub address: SocketAddr,
    pub last_seen_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_state_is_neutral_and_disconnected() {
        let state = ControllerState::default();
        assert!(!state.connected);
        assert_eq!(state.sticks, [[0.5, 0.5]; 2]);
        assert_eq!(state.orientation, [1.0, 0.0, 0.0, 0.0]);
    }
}
