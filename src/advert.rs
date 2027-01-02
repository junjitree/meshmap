//! Node adverts: how a node announces its name, role and position.

use ed25519_dalek::{Signature, VerifyingKey};

use crate::packet::{DecodeError, take_array};

/// `MAX_ADVERT_DATA_SIZE` in MeshCore. The firmware signs and reads only this
/// much, and ignores anything after it.
const MAX_APP_DATA: usize = 32;
const HAS_POSITION: u8 = 0x10;
const HAS_FEATURE_1: u8 = 0x20;
const HAS_FEATURE_2: u8 = 0x40;
const HAS_NAME: u8 = 0x80;
/// Positions are sent as whole millionths of a degree.
const DEGREE: f64 = 1e6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Companion,
    Repeater,
    Room,
    Sensor,
    /// None given, or a number MeshCore has not given a meaning.
    Unknown(u8),
}

impl Role {
    /// The number MeshCore sends for a role.
    pub fn number(self) -> u8 {
        match self {
            Self::Companion => 1,
            Self::Repeater => 2,
            Self::Room => 3,
            Self::Sensor => 4,
            Self::Unknown(n) => n,
        }
    }

    pub fn from_number(number: u8) -> Self {
        match number {
            1 => Self::Companion,
            2 => Self::Repeater,
            3 => Self::Room,
            4 => Self::Sensor,
            other => Self::Unknown(other),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Advert {
    pub public_key: [u8; 32],
    /// Unix time by the node's own clock, which may be wrong.
    pub timestamp: u32,
    pub role: Role,
    pub position: Option<Position>,
    pub name: Option<String>,
}

impl Advert {
    /// Decodes an advert payload, and fails unless its own key signed it.
    pub(crate) fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let mut rest = payload;
        let public_key: [u8; 32] = take_array(&mut rest)?;
        let timestamp: [u8; 4] = take_array(&mut rest)?;
        let signature: [u8; 64] = take_array(&mut rest)?;
        let app_data = &rest[..rest.len().min(MAX_APP_DATA)];

        let message = [&public_key[..], &timestamp, app_data].concat();
        VerifyingKey::from_bytes(&public_key)
            .and_then(|key| key.verify_strict(&message, &Signature::from_bytes(&signature)))
            .map_err(|_| DecodeError::BadSignature)?;

        let mut rest = app_data;
        // Everything after the signature is optional, the flags included.
        let flags = match rest.is_empty() {
            true => 0,
            false => take_array::<1>(&mut rest)?[0],
        };
        let position = match flags & HAS_POSITION {
            0 => None,
            _ => {
                let lat = i32::from_le_bytes(take_array(&mut rest)?);
                let lon = i32::from_le_bytes(take_array(&mut rest)?);
                position(lat, lon)
            }
        };
        for feature in [HAS_FEATURE_1, HAS_FEATURE_2] {
            if flags & feature != 0 {
                take_array::<2>(&mut rest)?;
            }
        }
        let name = match flags & HAS_NAME {
            0 => None,
            _ => clean_name(rest),
        };
        Ok(Self {
            public_key,
            timestamp: u32::from_le_bytes(timestamp),
            role: Role::from_number(flags & 0x0F),
            position,
            name,
        })
    }
}

/// Nodes without a fix send 0,0, which is open sea, so it means no position.
fn position(lat: i32, lon: i32) -> Option<Position> {
    let (lat, lon) = (f64::from(lat) / DEGREE, f64::from(lon) / DEGREE);
    let valid = lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat, lon) != (0.0, 0.0);
    valid.then_some(Position { lat, lon })
}

/// A name ends at the first zero byte, as in the firmware. Control characters
/// and the ones that reorder text are dropped, so a name cannot disturb the
/// page around it.
pub(crate) fn clean_name(bytes: &[u8]) -> Option<String> {
    let bytes = bytes.split(|&b| b == 0).next().unwrap_or_default();
    let name: String = String::from_utf8_lossy(bytes)
        .chars()
        .filter(|&c| !c.is_control() && !reorders_text(c))
        .collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Unicode's `Bidi_Control` characters.
fn reorders_text(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
pub(crate) mod tests {
    use ed25519_dalek::{Signer, SigningKey};

    use super::*;

    const TIMESTAMP: u32 = 1_798_761_600;

    /// An advert payload signed by a fixed test key.
    pub(crate) fn signed_payload(app_data: &[u8]) -> Vec<u8> {
        let key = SigningKey::from_bytes(&[7; 32]);
        let public_key = key.verifying_key().to_bytes();
        let time = TIMESTAMP.to_le_bytes();
        let signed = &app_data[..app_data.len().min(MAX_APP_DATA)];
        let signature = key.sign(&[&public_key[..], &time, signed].concat());
        [&public_key[..], &time, &signature.to_bytes(), app_data].concat()
    }

    fn app_data(flags: u8, lat: i32, lon: i32, tail: &[u8]) -> Vec<u8> {
        [&[flags][..], &lat.to_le_bytes(), &lon.to_le_bytes(), tail].concat()
    }

    fn decode(app_data: &[u8]) -> Result<Advert, DecodeError> {
        Advert::decode(&signed_payload(app_data))
    }

    #[test]
    fn full_advert() {
        let advert = decode(&app_data(0x92, 10_310_000, -123_940_001, b"Hill")).unwrap();
        assert_eq!(advert.role, Role::Repeater);
        assert_eq!(advert.timestamp, TIMESTAMP);
        assert_eq!(advert.name.as_deref(), Some("Hill"));
        assert_eq!(
            advert.position,
            Some(Position {
                lat: 10.31,
                lon: -123.940_001
            })
        );
    }

    #[test]
    fn features_sit_between_position_and_name() {
        let advert = decode(&app_data(0xF3, 1, 1, b"1122Room")).unwrap();
        assert_eq!(advert.role, Role::Room);
        assert_eq!(advert.name.as_deref(), Some("Room"));
    }

    #[test]
    fn everything_optional_may_be_missing() {
        for app_data in [&b""[..], b"\x00"] {
            let advert = decode(app_data).unwrap();
            assert_eq!(advert.role, Role::Unknown(0));
            assert_eq!((advert.position, advert.name), (None, None));
        }
    }

    #[test]
    fn unusable_positions_are_none() {
        for (lat, lon) in [(0, 0), (90_000_001, 1), (1, -180_000_001), (i32::MIN, 1)] {
            let advert = decode(&app_data(0x11, lat, lon, b"")).unwrap();
            assert_eq!(advert.position, None, "{lat},{lon}");
        }
        assert!(
            decode(&app_data(0x11, 0, 1, b""))
                .unwrap()
                .position
                .is_some()
        );
    }

    #[test]
    fn names_are_cleaned() {
        let name = |bytes: &[u8]| decode(&[b"\x81", bytes].concat()).unwrap().name;
        assert_eq!(name(b"A\nB\x1b[31m").as_deref(), Some("AB[31m"));
        assert_eq!(name("x\u{202E}y".as_bytes()).as_deref(), Some("xy"));
        assert_eq!(name(b"one\0two").as_deref(), Some("one"));
        assert_eq!(name(b"ok\xFF").as_deref(), Some("ok\u{FFFD}"));
        assert_eq!(name("Señor 📡".as_bytes()).as_deref(), Some("Señor 📡"));
        assert_eq!(name(b" \n ").as_deref(), None);
    }

    #[test]
    fn bytes_past_the_signed_part_are_ignored() {
        let long = [b"\x81", &[b'n'; MAX_APP_DATA + 10][..]].concat();
        assert_eq!(decode(&long).unwrap().name.unwrap().len(), MAX_APP_DATA - 1);
    }

    #[test]
    fn position_cut_short_is_an_error() {
        assert_eq!(decode(b"\x11\x01\x02"), Err(DecodeError::Truncated));
    }

    #[test]
    fn any_change_breaks_the_signature() {
        let payload = signed_payload(&app_data(0x92, 1, 2, b"Hill"));
        for i in 0..payload.len() {
            let mut forged = payload.clone();
            forged[i] ^= 1;
            assert_eq!(
                Advert::decode(&forged),
                Err(DecodeError::BadSignature),
                "byte {i}"
            );
        }
    }
}
