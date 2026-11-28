//! The 23-byte (184-bit) tripwire payload sent by the KIM1 + Grove kit.
//!
//! All multi-byte fields are **big-endian**. The firmware in the Arduino sketch
//! must write bytes in exactly this order.
//!
//! | Offset | Size | Field                                         |
//! |-------:|-----:|-----------------------------------------------|
//! | 0      | 1    | event type (0 engine, 1 manual, 2 tamper, 3 heartbeat) |
//! | 1      | 4    | event timestamp, Unix seconds (u32)           |
//! | 5      | 2    | peak sound level (u16, raw Grove ADC)         |
//! | 7      | 2    | how long the sound lasted, seconds (u16)      |
//! | 9      | 2    | light level (u16, raw Grove ADC)              |
//! | 11     | 1    | tamper flag (0/1)                             |
//! | 12     | 2    | temperature, centi-°C (i16)                   |
//! | 14     | 1    | battery, percent (u8)                         |
//! | 15     | 2    | sequence number (u16)                         |
//! | 17     | 2    | node id (u16), maps to a registered tripwire  |
//! | 19     | 4    | reserved (zero)                               |

use thiserror::Error;

pub const PAYLOAD_LEN: usize = 23;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventType {
    Engine,
    ManualReport,
    Tamper,
    Heartbeat,
    Unknown(u8),
}

impl EventType {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Engine,
            1 => Self::ManualReport,
            2 => Self::Tamper,
            3 => Self::Heartbeat,
            x => Self::Unknown(x),
        }
    }
    pub fn to_u8(self) -> u8 {
        match self {
            Self::Engine => 0,
            Self::ManualReport => 1,
            Self::Tamper => 2,
            Self::Heartbeat => 3,
            Self::Unknown(x) => x,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TripwirePayload {
    pub event_type: EventType,
    pub timestamp: u32,
    pub peak_sound: u16,
    pub duration_s: u16,
    pub light: u16,
    pub tamper: bool,
    /// Degrees Celsius (stored as centi-degrees on the wire).
    pub temperature_c: f32,
    pub battery_pct: u8,
    pub seq: u16,
    pub node_id: u16,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DecodeError {
    #[error("payload must be {PAYLOAD_LEN} bytes, got {0}")]
    Length(usize),
    #[error("invalid hex: {0}")]
    Hex(String),
}

impl TripwirePayload {
    pub fn decode(b: &[u8]) -> Result<Self, DecodeError> {
        if b.len() != PAYLOAD_LEN {
            return Err(DecodeError::Length(b.len()));
        }
        let u16_at = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
        Ok(Self {
            event_type: EventType::from_u8(b[0]),
            timestamp: u32::from_be_bytes([b[1], b[2], b[3], b[4]]),
            peak_sound: u16_at(5),
            duration_s: u16_at(7),
            light: u16_at(9),
            tamper: b[11] != 0,
            temperature_c: i16::from_be_bytes([b[12], b[13]]) as f32 / 100.0,
            battery_pct: b[14],
            seq: u16_at(15),
            node_id: u16_at(17),
        })
    }

    /// Decode from a hex string (spaces, `0x` prefix and case are ignored).
    pub fn decode_hex(s: &str) -> Result<Self, DecodeError> {
        let clean: String = s.trim().trim_start_matches("0x").chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = hex::decode(&clean).map_err(|e| DecodeError::Hex(e.to_string()))?;
        Self::decode(&bytes)
    }

    pub fn encode(&self) -> [u8; PAYLOAD_LEN] {
        let mut b = [0u8; PAYLOAD_LEN];
        b[0] = self.event_type.to_u8();
        b[1..5].copy_from_slice(&self.timestamp.to_be_bytes());
        b[5..7].copy_from_slice(&self.peak_sound.to_be_bytes());
        b[7..9].copy_from_slice(&self.duration_s.to_be_bytes());
        b[9..11].copy_from_slice(&self.light.to_be_bytes());
        b[11] = self.tamper as u8;
        let t = (self.temperature_c * 100.0).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        b[12..14].copy_from_slice(&t.to_be_bytes());
        b[14] = self.battery_pct;
        b[15..17].copy_from_slice(&self.seq.to_be_bytes());
        b[17..19].copy_from_slice(&self.node_id.to_be_bytes());
        b
    }

    pub fn encode_hex(&self) -> String {
        hex::encode(self.encode())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> TripwirePayload {
        TripwirePayload {
            event_type: EventType::Engine,
            timestamp: 1_795_000_000,
            peak_sound: 712,
            duration_s: 95,
            light: 12,
            tamper: false,
            temperature_c: -3.25,
            battery_pct: 87,
            seq: 4242,
            node_id: 1,
        }
    }

    #[test]
    fn roundtrip() {
        let p = sample();
        assert_eq!(TripwirePayload::decode(&p.encode()).unwrap(), p);
        assert_eq!(TripwirePayload::decode_hex(&p.encode_hex()).unwrap(), p);
    }

    #[test]
    fn is_184_bits() {
        assert_eq!(sample().encode().len() * 8, 184);
    }

    #[test]
    fn rejects_wrong_length() {
        assert_eq!(TripwirePayload::decode(&[0; 22]), Err(DecodeError::Length(22)));
    }

    #[test]
    fn hex_with_prefix_and_spaces() {
        let h = format!("0x{}", sample().encode_hex().to_uppercase());
        let spaced: String = h.chars().flat_map(|c| [c, ' ']).collect();
        assert!(TripwirePayload::decode_hex(&spaced.replacen("0 x ", "0x", 1)).is_ok());
    }
}
