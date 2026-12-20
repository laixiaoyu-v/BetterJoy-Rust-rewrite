//! DSU (Cemuhook) packet framing and validation.

use crate::controller::ControllerInfo;

pub const MAX_PROTOCOL_VERSION: u16 = 1001;
pub const HEADER_LEN: usize = 16;
pub const VERSION_REQUEST: u32 = 0x0010_0000;
pub const VERSION_RESPONSE: u32 = 0x0010_0000;
pub const PORTS_REQUEST: u32 = 0x0010_0001;
pub const PORT_INFO: u32 = 0x0010_0001;
pub const PAD_DATA_REQUEST: u32 = 0x0010_0002;
pub const PAD_DATA_RESPONSE: u32 = 0x0010_0002;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscription {
    pub all_pads: bool,
    pub slots: [bool; 4],
    pub macs: Vec<[u8; 6]>,
    pub last_seen: std::time::Instant,
}

impl Default for Subscription {
    fn default() -> Self {
        Self {
            all_pads: false,
            slots: [false; 4],
            macs: Vec::new(),
            last_seen: std::time::Instant::now(),
        }
    }
}

impl Subscription {
    pub fn update(&mut self, payload: &[u8]) -> bool {
        if payload.len() < 8 {
            return false;
        }
        let flags = payload[0];
        if flags == 0 {
            self.all_pads = true;
        } else {
            if flags & 1 != 0 && payload[1] < 4 {
                self.slots[payload[1] as usize] = true;
            }
            if flags & 2 != 0 {
                let mac: [u8; 6] = payload[2..8].try_into().unwrap();
                if !self.macs.contains(&mac) {
                    self.macs.push(mac);
                }
            }
        }
        self.last_seen = std::time::Instant::now();
        true
    }

    pub fn wants(&self, pad: &ControllerInfo) -> bool {
        self.all_pads
            || self.slots.get(pad.slot as usize).copied().unwrap_or(false)
            || self.macs.contains(&pad.mac)
    }
}

/// Encode BetterJoy's DSU pad report payload for one live controller.
pub fn pad_data_response(
    request: &Packet,
    server_id: u32,
    pad: &ControllerInfo,
    packet_counter: u32,
) -> Vec<u8> {
    let mut payload = Vec::with_capacity(75);
    payload.extend_from_slice(&[
        pad.slot,
        if pad.state.connected { 2 } else { 0 },
        pad.kind.dsu_model(),
        3,
    ]);
    payload.extend_from_slice(&pad.mac);
    payload.extend_from_slice(&[pad.state.battery, 1]);
    payload.extend_from_slice(&packet_counter.to_le_bytes());

    let buttons = pad.state.buttons;
    let pressed = |index: u8| buttons & (1 << index) != 0;
    let mut flags = 0u8;
    if pressed(0) {
        flags |= 0x40;
    }
    if pressed(1) {
        flags |= 0x20;
    }
    if pressed(2) {
        flags |= 0x80;
    }
    if pressed(3) {
        flags |= 0x10;
    }
    if pressed(9) {
        flags |= 0x01;
    }
    if pressed(8) {
        flags |= 0x08;
    }
    if pressed(10) {
        flags |= 0x02;
    }
    if pressed(17) {
        flags |= 0x04;
    }
    payload.push(flags);

    let mut face = 0u8;
    for (index, mask) in [(15, 0x80), (13, 0x40), (14, 0x20), (16, 0x10)] {
        if pressed(index) {
            face |= mask;
        }
    }
    if pressed(18) || pressed(11) {
        face |= 0x04;
    }
    if pressed(19) || pressed(12) {
        face |= 0x08;
    }
    payload.extend_from_slice(&[face, u8::from(pressed(7)), u8::from(pressed(6))]);
    payload.extend_from_slice(&pad.state.sticks[0].map(axis_to_u8));
    payload.extend_from_slice(&pad.state.sticks[1].map(axis_to_u8));
    payload.extend_from_slice(&[
        bool_to_u8(pressed(2)),
        bool_to_u8(pressed(0)),
        bool_to_u8(pressed(1)),
        bool_to_u8(pressed(3)),
        bool_to_u8(pressed(15)),
        bool_to_u8(pressed(13)),
        bool_to_u8(pressed(14)),
        bool_to_u8(pressed(16)),
        bool_to_u8(pressed(18) || pressed(11)),
        bool_to_u8(pressed(12) || pressed(19)),
        bool_to_u8(pressed(19) || pressed(12)),
        bool_to_u8(pressed(18) || pressed(11)),
    ]);
    payload.push(0); // reserved
    payload.extend_from_slice(&[0; 12]); // two touch points
    payload.extend_from_slice(&pad.state.motion_timestamp_us.to_le_bytes());
    for value in [
        pad.state.accel[1],
        -pad.state.accel[2],
        pad.state.accel[0],
        pad.state.gyro[1],
        pad.state.gyro[2],
        pad.state.gyro[0],
    ] {
        payload.extend_from_slice(&value.to_le_bytes());
    }

    encode(&Packet {
        protocol_version: request.protocol_version.min(MAX_PROTOCOL_VERSION),
        client_id: server_id,
        message_type: PAD_DATA_RESPONSE,
        payload,
    })
    .unwrap_or_default()
}

fn axis_to_u8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn bool_to_u8(value: bool) -> u8 {
    if value {
        0xff
    } else {
        0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub protocol_version: u16,
    pub client_id: u32,
    pub message_type: u32,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PacketError {
    TooShort,
    BadMagic,
    UnsupportedVersion,
    InvalidLength,
    BadChecksum,
}

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (0u32.wrapping_sub(crc & 1)));
        }
    }
    !crc
}

pub fn decode(bytes: &[u8]) -> Result<Packet, PacketError> {
    if bytes.len() < HEADER_LEN + 4 {
        return Err(PacketError::TooShort);
    }
    if &bytes[0..4] != b"DSUC" && &bytes[0..4] != b"DSUS" {
        return Err(PacketError::BadMagic);
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version == 0 || version > MAX_PROTOCOL_VERSION {
        return Err(PacketError::UnsupportedVersion);
    }
    let payload_len = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
    if bytes.len() != HEADER_LEN + payload_len {
        return Err(PacketError::InvalidLength);
    }
    let expected_crc = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let mut checked = bytes.to_vec();
    checked[8..12].fill(0);
    if crc32(&checked) != expected_crc {
        return Err(PacketError::BadChecksum);
    }
    let client_id = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
    let message_type = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
    Ok(Packet {
        protocol_version: version,
        client_id,
        message_type,
        payload: bytes[20..].to_vec(),
    })
}

pub fn encode(packet: &Packet) -> Result<Vec<u8>, PacketError> {
    let payload_len = packet
        .payload
        .len()
        .checked_add(4)
        .ok_or(PacketError::InvalidLength)?;
    if payload_len > u16::MAX as usize {
        return Err(PacketError::InvalidLength);
    }
    let mut bytes = Vec::with_capacity(HEADER_LEN + payload_len);
    bytes.extend_from_slice(b"DSUS");
    bytes.extend_from_slice(&packet.protocol_version.to_le_bytes());
    bytes.extend_from_slice(&(payload_len as u16).to_le_bytes());
    bytes.extend_from_slice(&[0; 4]);
    bytes.extend_from_slice(&packet.client_id.to_le_bytes());
    bytes.extend_from_slice(&packet.message_type.to_le_bytes());
    bytes.extend_from_slice(&packet.payload);
    let checksum = crc32(&bytes);
    bytes[8..12].copy_from_slice(&checksum.to_le_bytes());
    Ok(bytes)
}

/// Build the DSU response for currently supported discovery requests.
/// Pad-data streaming is intentionally separate because it requires live HID reports.
pub fn respond(request: &Packet, server_id: u32, controllers: &[ControllerInfo]) -> Vec<Vec<u8>> {
    let response = |message_type, payload| Packet {
        protocol_version: request.protocol_version.min(MAX_PROTOCOL_VERSION),
        client_id: server_id,
        message_type,
        payload,
    };

    match request.message_type {
        VERSION_REQUEST => {
            let mut payload = Vec::with_capacity(4);
            payload.extend_from_slice(&MAX_PROTOCOL_VERSION.to_le_bytes());
            payload.extend_from_slice(&[0, 0]);
            encode(&response(VERSION_RESPONSE, payload))
                .into_iter()
                .collect()
        }
        PORTS_REQUEST => {
            if request.payload.len() < 4 {
                return Vec::new();
            }
            let count = u32::from_le_bytes(request.payload[0..4].try_into().unwrap()) as usize;
            if count > 4 || request.payload.len() < 4 + count {
                return Vec::new();
            }
            request.payload[4..4 + count]
                .iter()
                .map(|&requested_slot| {
                    let mut payload = Vec::with_capacity(12);
                    let pad = controllers.iter().find(|pad| pad.slot == requested_slot);
                    if let Some(pad) = pad {
                        payload.extend_from_slice(&[
                            pad.slot,
                            if pad.state.connected { 2 } else { 0 },
                            pad.kind.dsu_model(),
                            3,
                        ]);
                        payload.extend_from_slice(&pad.mac);
                        payload.extend_from_slice(&[pad.state.battery, 0]);
                    } else {
                        payload.extend_from_slice(&[requested_slot, 0, 0, 0]);
                        payload.extend_from_slice(&[0; 8]);
                    }
                    encode(&response(PORT_INFO, payload)).unwrap_or_default()
                })
                .collect()
        }
        // A subscription is acknowledged by recording the client in the full server.
        PAD_DATA_REQUEST => Vec::new(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn packet_round_trip_and_checksum_validation() {
        let packet = Packet {
            protocol_version: MAX_PROTOCOL_VERSION,
            client_id: 42,
            message_type: VERSION_REQUEST,
            payload: vec![1, 2, 3],
        };
        let encoded = encode(&packet).unwrap();
        let decoded = decode(&encoded).unwrap();
        assert_eq!(decoded, packet);
        let mut corrupted = encoded;
        *corrupted.last_mut().unwrap() ^= 1;
        assert_eq!(decode(&corrupted), Err(PacketError::BadChecksum));
    }

    #[test]
    fn version_request_returns_protocol_version() {
        let request = Packet {
            protocol_version: MAX_PROTOCOL_VERSION,
            client_id: 7,
            message_type: VERSION_REQUEST,
            payload: vec![],
        };
        let response = decode(&respond(&request, 99, &[])[0]).unwrap();
        assert_eq!(response.client_id, 99);
        assert_eq!(response.message_type, VERSION_RESPONSE);
        assert_eq!(
            response.payload,
            [MAX_PROTOCOL_VERSION.to_le_bytes().as_slice(), &[0, 0]].concat()
        );
    }

    #[test]
    fn subscription_tracks_all_pads_slots_and_macs() {
        let mut subscription = Subscription::default();
        assert!(subscription.update(&[1, 2, 1, 2, 3, 4, 5, 6]));
        let pad = ControllerInfo {
            slot: 2,
            kind: crate::controller::ControllerKind::Pro,
            mac: [1, 2, 3, 4, 5, 6],
            state: Default::default(),
        };
        assert!(subscription.wants(&pad));
        assert!(!subscription.update(&[1, 2]));

        let mut all_pads = Subscription::default();
        assert!(all_pads.update(&[0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(all_pads.wants(&pad));
    }

    #[test]
    fn pad_data_response_has_valid_framing_and_live_state() {
        let request = Packet {
            protocol_version: MAX_PROTOCOL_VERSION,
            client_id: 7,
            message_type: PAD_DATA_REQUEST,
            payload: vec![],
        };
        let pad = ControllerInfo {
            slot: 1,
            kind: crate::controller::ControllerKind::Pro,
            mac: [1, 2, 3, 4, 5, 6],
            state: crate::controller::ControllerState {
                connected: true,
                battery: 4,
                buttons: 0x1234,
                motion_timestamp_us: 55_000,
                ..Default::default()
            },
        };
        let packet = decode(&pad_data_response(&request, 99, &pad, 11)).unwrap();
        assert_eq!(packet.message_type, PAD_DATA_RESPONSE);
        assert_eq!(packet.client_id, 99);
        assert_eq!(packet.payload[0..4], [1, 2, 2, 3]);
        assert_eq!(packet.payload[12..16], 11u32.to_le_bytes());
        assert_eq!(packet.payload[16..20], [0x81, 0x08, 0, 0]);
    }
}
