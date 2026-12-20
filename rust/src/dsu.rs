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
}
