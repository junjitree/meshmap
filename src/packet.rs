//! Decodes one raw MeshCore packet, as an observer heard it on the air.
//!
//! Written from MeshCore's `docs/packet_format.md`, `Packet.cpp` and
//! `Mesh.cpp`. Everything here comes from strangers' radios, so malformed input
//! is an error and never a panic.

use std::fmt;

use sha2::{Digest, Sha256};

use crate::advert::Advert;
use crate::channel::PublicMessage;

/// `MAX_TRANS_UNIT` in MeshCore.
const MAX_PACKET: usize = 255;
/// `MAX_PATH_SIZE` in MeshCore.
const MAX_PATH: usize = 64;
/// `MAX_PACKET_PAYLOAD` in MeshCore.
const MAX_PAYLOAD: usize = 184;
/// Tag, auth code and flags, ahead of a trace's route.
const TRACE_HEADER: usize = 9;

/// Identifies a packet wherever it is heard: MeshCore's own packet hash.
///
/// A trace's hash also covers how far it has travelled, so the same trace heard
/// at two hops has two ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PacketId(pub [u8; 8]);

/// The leading bytes of a node's public key, which is how a path names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PathHash(Vec<u8>);

impl PathHash {
    /// How a path of `size`-byte hashes would name the node with `public_key`.
    pub fn of(public_key: &[u8; 32], size: usize) -> Self {
        Self(public_key[..size].to_vec())
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Whether this could be the node with `public_key`. Other nodes can share
    /// the same leading bytes.
    pub fn matches(&self, public_key: &[u8; 32]) -> bool {
        public_key.starts_with(&self.0)
    }
}

/// What the packet says about the nodes it passes through. The meaning differs
/// by how it was routed, so each kind is its own case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// The repeaters that carried it so far, ending at the one that was heard.
    Flood { taken: Vec<PathHash> },
    /// The repeaters still to come. Each removes itself before forwarding, so
    /// the hops already taken are unknown.
    Direct { ahead: Vec<PathHash> },
    /// The whole planned route, of which the first `done` hops have happened.
    Trace { route: Vec<PathHash>, done: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PayloadType {
    Request,
    Response,
    TextMessage,
    Ack,
    Advert,
    GroupText,
    GroupData,
    AnonRequest,
    Path,
    Trace,
    Multipart,
    Control,
    RawCustom,
    /// A number MeshCore has reserved but not given a meaning.
    Reserved(u8),
}

impl PayloadType {
    fn from_bits(bits: u8) -> Self {
        match bits {
            0x00 => Self::Request,
            0x01 => Self::Response,
            0x02 => Self::TextMessage,
            0x03 => Self::Ack,
            0x04 => Self::Advert,
            0x05 => Self::GroupText,
            0x06 => Self::GroupData,
            0x07 => Self::AnonRequest,
            0x08 => Self::Path,
            0x09 => Self::Trace,
            0x0A => Self::Multipart,
            0x0B => Self::Control,
            0x0F => Self::RawCustom,
            other => Self::Reserved(other),
        }
    }

    /// What the page and the store call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::Response => "response",
            Self::TextMessage => "text",
            Self::Ack => "ack",
            Self::Advert => "advert",
            Self::GroupText => "group-text",
            Self::GroupData => "group-data",
            Self::AnonRequest => "anon-request",
            Self::Path => "path",
            Self::Trace => "trace",
            Self::Multipart => "multipart",
            Self::Control => "control",
            Self::RawCustom => "raw-custom",
            Self::Reserved(_) => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Packet {
    pub id: PacketId,
    /// The same for every copy and every step of one packet. This is `id`,
    /// except for a trace, whose `id` changes at each hop.
    pub event: PacketId,
    pub payload_type: PayloadType,
    pub route: Route,
    /// Set for adverts only, and only once the signature has been checked.
    pub advert: Option<Advert>,
    /// Set for messages on the Public channel only.
    pub public_message: Option<PublicMessage>,
    /// Where the payload starts.
    payload_at: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    TooLong,
    Truncated,
    PayloadTooLong,
    /// The path uses the reserved hash size, or is longer than MeshCore allows.
    BadPathLength,
    UnsupportedVersion(u8),
    /// A trace that is flooded, or whose route does not divide into hops.
    BadTrace,
    /// The advert was not signed by the key it claims to be from.
    BadSignature,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "packet is longer than a radio frame"),
            Self::Truncated => write!(f, "packet ends early"),
            Self::PayloadTooLong => write!(f, "payload is longer than MeshCore allows"),
            Self::BadPathLength => write!(f, "invalid path length"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported payload version {v}"),
            Self::BadTrace => write!(f, "malformed trace"),
            Self::BadSignature => write!(f, "advert signature does not match its key"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Splits `n` bytes off the front of `rest`.
pub(crate) fn take<'a>(rest: &mut &'a [u8], n: usize) -> Result<&'a [u8], DecodeError> {
    let (head, tail) = rest.split_at_checked(n).ok_or(DecodeError::Truncated)?;
    *rest = tail;
    Ok(head)
}

pub(crate) fn take_array<const N: usize>(rest: &mut &[u8]) -> Result<[u8; N], DecodeError> {
    let (head, tail) = rest.split_first_chunk().ok_or(DecodeError::Truncated)?;
    *rest = tail;
    Ok(*head)
}

fn split_hashes(bytes: &[u8], size: usize) -> Vec<PathHash> {
    bytes
        .chunks_exact(size)
        .map(|c| PathHash(c.to_vec()))
        .collect()
}

impl Packet {
    pub fn decode(raw: &[u8]) -> Result<Self, DecodeError> {
        if raw.len() > MAX_PACKET {
            return Err(DecodeError::TooLong);
        }
        let mut rest = raw;
        let [header] = take_array(&mut rest)?;
        let version = header >> 6;
        if version != 0 {
            return Err(DecodeError::UnsupportedVersion(version + 1));
        }
        let type_bits = (header >> 2) & 0x0F;
        let payload_type = PayloadType::from_bits(type_bits);
        // Route types 0 and 3 are flood and direct with transport codes, which
        // scope a packet to a region.
        let (flood, has_transport_codes) = match header & 0x03 {
            0 => (true, true),
            1 => (true, false),
            2 => (false, false),
            _ => (false, true),
        };
        if has_transport_codes {
            take(&mut rest, 4)?;
        }

        let [path_len] = take_array(&mut rest)?;
        let hash_size = usize::from(path_len >> 6) + 1;
        let path_bytes = usize::from(path_len & 0x3F) * hash_size;
        if hash_size == 4 || path_bytes > MAX_PATH {
            return Err(DecodeError::BadPathLength);
        }
        let path = take(&mut rest, path_bytes)?;

        let payload = rest;
        if payload.is_empty() {
            return Err(DecodeError::Truncated);
        }
        if payload.len() > MAX_PAYLOAD {
            return Err(DecodeError::PayloadTooLong);
        }

        let route = match (payload_type, flood) {
            (PayloadType::Trace, true) => return Err(DecodeError::BadTrace),
            (PayloadType::Trace, false) => trace_route(payload, path_len)?,
            (_, true) => Route::Flood {
                taken: split_hashes(path, hash_size),
            },
            (_, false) => Route::Direct {
                ahead: split_hashes(path, hash_size),
            },
        };
        let advert = match payload_type {
            PayloadType::Advert => Some(Advert::decode(payload)?),
            _ => None,
        };
        let public_message = match payload_type {
            PayloadType::GroupText => PublicMessage::decode(payload),
            _ => None,
        };
        Ok(Self {
            id: packet_id(type_bits, path_len, payload),
            event: short_hash(&[&[type_bits], payload]),
            payload_type,
            route,
            advert,
            public_message,
            payload_at: raw.len() - payload.len(),
        })
    }

    /// The part of `raw`, the bytes this was decoded from, that may be kept:
    /// all of it, except for the text of a message that anyone could read.
    pub fn keepable<'a>(&self, raw: &'a [u8]) -> &'a [u8] {
        match self.public_message {
            // The channel's hash stays, as a packet needs a payload.
            Some(_) => &raw[..=self.payload_at],
            None => raw,
        }
    }
}

/// A trace keeps its route in the payload. Its header path holds one signal
/// reading per completed hop instead, so the path length is the progress.
fn trace_route(payload: &[u8], path_len: u8) -> Result<Route, DecodeError> {
    let mut rest = payload;
    let header = take(&mut rest, TRACE_HEADER)?;
    let hash_size = 1 << (header[TRACE_HEADER - 1] & 0x03);
    let done = usize::from(path_len);
    if done >= MAX_PATH || !rest.len().is_multiple_of(hash_size) {
        return Err(DecodeError::BadTrace);
    }
    let route = split_hashes(rest, hash_size);
    if done > route.len() {
        return Err(DecodeError::BadTrace);
    }
    Ok(Route::Trace { route, done })
}

/// `Packet::calculatePacketHash` in MeshCore.
fn packet_id(type_bits: u8, path_len: u8, payload: &[u8]) -> PacketId {
    // The firmware hashes its 16-bit field, on little-endian chips.
    let progress = u16::from(path_len).to_le_bytes();
    match PayloadType::from_bits(type_bits) {
        PayloadType::Trace => short_hash(&[&[type_bits], &progress, payload]),
        _ => short_hash(&[&[type_bits], payload]),
    }
}

fn short_hash(parts: &[&[u8]]) -> PacketId {
    let mut sha = Sha256::new();
    for part in parts {
        sha.update(part);
    }
    let digest = sha.finalize();
    let mut id = [0; 8];
    id.copy_from_slice(&digest[..8]);
    PacketId(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advert::tests::signed_payload;

    const FLOOD: u8 = 1;
    const DIRECT: u8 = 2;

    fn header(type_bits: u8, route: u8) -> u8 {
        type_bits << 2 | route
    }

    fn hashes(list: &[&[u8]]) -> Vec<PathHash> {
        list.iter().map(|h| PathHash(h.to_vec())).collect()
    }

    #[test]
    fn flood_path_is_the_hops_taken() {
        let raw = [
            header(5, FLOOD),
            0x42,
            0xAA,
            0x01,
            0xBB,
            0x02,
            0x11,
            0x22,
            0x33,
        ];
        let p = Packet::decode(&raw).unwrap();
        assert_eq!(p.payload_type, PayloadType::GroupText);
        assert_eq!(
            p.route,
            Route::Flood {
                taken: hashes(&[&[0xAA, 0x01], &[0xBB, 0x02]])
            }
        );
        assert_eq!(p.advert, None);
    }

    #[test]
    fn direct_path_is_the_hops_ahead() {
        let raw = [header(2, DIRECT), 0x03, 1, 2, 3, 0xFF];
        assert_eq!(
            Packet::decode(&raw).unwrap().route,
            Route::Direct {
                ahead: hashes(&[&[1], &[2], &[3]])
            }
        );
    }

    #[test]
    fn transport_codes_are_skipped() {
        for (with_codes, plain) in [(0, FLOOD), (3, DIRECT)] {
            let scoped = [header(3, with_codes), 9, 9, 9, 9, 0x81, 1, 2, 3, 0xEE];
            let bare = [header(3, plain), 0x81, 1, 2, 3, 0xEE];
            let (scoped, bare) = (Packet::decode(&scoped), Packet::decode(&bare));
            let (scoped, bare) = (scoped.unwrap(), bare.unwrap());
            assert_eq!((scoped.id, scoped.route), (bare.id, bare.route));
        }
    }

    #[test]
    fn trace_route_comes_from_the_payload() {
        // Two-byte hashes, and two signal readings for the two hops done.
        let mut raw = vec![header(9, DIRECT), 2, 0x18, 0xF0];
        raw.extend([1, 2, 3, 4, 5, 6, 7, 8, 0x01]);
        raw.extend([0xA1, 0xA2, 0xB1, 0xB2, 0xC1, 0xC2]);
        assert_eq!(
            Packet::decode(&raw).unwrap().route,
            Route::Trace {
                route: hashes(&[&[0xA1, 0xA2], &[0xB1, 0xB2], &[0xC1, 0xC2]]),
                done: 2
            }
        );
        raw.pop();
        assert_eq!(Packet::decode(&raw), Err(DecodeError::BadTrace));
    }

    #[test]
    fn trace_cannot_be_flooded_or_overrun_its_route() {
        let body = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0xA1];
        let flooded = [&[header(9, FLOOD), 0], &body[..]].concat();
        assert_eq!(Packet::decode(&flooded), Err(DecodeError::BadTrace));
        let overrun = [&[header(9, DIRECT), 2, 1, 1], &body[..]].concat();
        assert_eq!(Packet::decode(&overrun), Err(DecodeError::BadTrace));
    }

    #[test]
    fn id_ignores_the_path() {
        let near = Packet::decode(&[header(5, FLOOD), 0x00, 7, 8, 9]).unwrap();
        let far = Packet::decode(&[header(5, FLOOD), 0x02, 1, 2, 7, 8, 9]).unwrap();
        let other = Packet::decode(&[header(5, FLOOD), 0x00, 7, 8, 10]).unwrap();
        let other_type = Packet::decode(&[header(6, FLOOD), 0x00, 7, 8, 9]).unwrap();
        assert_eq!(near.id, far.id);
        assert_ne!(near.id, other.id);
        assert_ne!(near.id, other_type.id);
    }

    #[test]
    fn steps_of_a_trace_are_one_event() {
        let body = [1, 2, 3, 4, 5, 6, 7, 8, 0, 0xA1, 0xB2];
        let step = |readings: &[u8]| {
            let head = [header(9, DIRECT), readings.len() as u8];
            Packet::decode(&[&head, readings, &body].concat()).unwrap()
        };
        let (first, second) = (step(&[20]), step(&[20, 24]));
        assert_ne!(first.id, second.id);
        assert_eq!(first.event, second.event);
        // printf '\x09\x01\x00\x01\x02\x03\x04\x05\x06\x07\x08\x00\xa1\xb2' | sha256sum
        assert_eq!(
            first.id,
            PacketId([0x2B, 0x04, 0x0F, 0x9B, 0x01, 0xAA, 0x6D, 0xB7])
        );
    }

    #[test]
    fn id_is_the_sha256_prefix() {
        // printf '\x05abc' | sha256sum
        let p = Packet::decode(&[header(5, FLOOD), 0, b'a', b'b', b'c']).unwrap();
        assert_eq!(
            p.id,
            PacketId([0xB9, 0x96, 0x61, 0x40, 0xC2, 0x82, 0x46, 0x93])
        );
    }

    #[test]
    fn rejects_bad_framing() {
        let h = header(5, FLOOD);
        assert_eq!(Packet::decode(&[]), Err(DecodeError::Truncated));
        assert_eq!(Packet::decode(&[h]), Err(DecodeError::Truncated));
        assert_eq!(Packet::decode(&[h, 0x00]), Err(DecodeError::Truncated));
        assert_eq!(Packet::decode(&[h, 0x02, 1]), Err(DecodeError::Truncated));
        assert_eq!(
            Packet::decode(&[h, 0xC0, 1]),
            Err(DecodeError::BadPathLength)
        );
        // 33 hops of two bytes is past the path limit.
        let long_path = [&[h, 0x61][..], &[0; 70]].concat();
        assert_eq!(Packet::decode(&long_path), Err(DecodeError::BadPathLength));
        let long_payload = [&[h, 0x00][..], &[0; MAX_PAYLOAD + 1]].concat();
        assert_eq!(
            Packet::decode(&long_payload),
            Err(DecodeError::PayloadTooLong)
        );
        assert_eq!(
            Packet::decode(&[0; MAX_PACKET + 1]),
            Err(DecodeError::TooLong)
        );
        assert_eq!(
            Packet::decode(&[h | 0x40, 0x00, 1]),
            Err(DecodeError::UnsupportedVersion(2))
        );
    }

    #[test]
    fn advert_signature_is_enforced() {
        let mut raw = vec![header(4, FLOOD), 0x00];
        raw.extend(signed_payload(b"\x82Hill"));
        let advert = Packet::decode(&raw).unwrap().advert.unwrap();
        assert_eq!(advert.name.as_deref(), Some("Hill"));
        *raw.last_mut().unwrap() ^= 1;
        assert_eq!(Packet::decode(&raw), Err(DecodeError::BadSignature));
    }

    #[test]
    fn every_truncation_is_handled() {
        let mut advert = vec![header(4, FLOOD), 0x41, 1, 2];
        advert.extend(signed_payload(b"\x92\x01\x02\x03\x04\x05\x06\x07\x08Hill"));
        assert!(Packet::decode(&advert).is_ok());
        for n in 0..advert.len() {
            assert!(Packet::decode(&advert[..n]).is_err(), "{n} bytes");
        }
    }

    #[test]
    fn random_bytes_never_panic() {
        // Xorshift64, seeded so that a failure repeats.
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()[3]
        };
        let (mut ok, mut err) = (0, 0);
        for _ in 0..50_000 {
            let raw: Vec<u8> = (0..next()).map(|_| next()).collect();
            match Packet::decode(&raw) {
                Ok(_) => ok += 1,
                Err(_) => err += 1,
            }
        }
        assert!(ok > 1000 && err > 1000, "ok {ok}, err {err}");
    }
}
