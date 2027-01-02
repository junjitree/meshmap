//! Who a message on the Public channel says it is from.
//!
//! Every MeshCore app comes with this channel's key, so its messages are
//! readable by anyone. Only the sender's name is used here. Nothing proves that
//! name: whoever writes a message can put any name on it.

use aes::Aes128;
use aes::cipher::{BlockCipherDecrypt, KeyInit};
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::advert::clean_name;

/// `PUBLIC_GROUP_PSK` in MeshCore, where it is written in base64.
const PUBLIC_KEY: [u8; 16] = [
    0x8B, 0x33, 0x87, 0xE9, 0xC5, 0xCD, 0xEA, 0x6A, 0xC9, 0xE5, 0xED, 0xBA, 0xA1, 0x15, 0xCD, 0x72,
];
/// The first byte of the key's SHA-256, which is how a message names its
/// channel. Other channels can share it.
const PUBLIC_HASH: u8 = 0x11;
const MAC_SIZE: usize = 2;
const BLOCK_SIZE: usize = 16;
/// A timestamp and flags come before the text.
const TEXT_START: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicMessage {
    /// As the sender's app wrote it. `None` if the text does not start with one.
    pub sender: Option<String>,
}

impl PublicMessage {
    /// Reads the payload of a group text. `None` if it is for another channel.
    pub(crate) fn decode(payload: &[u8]) -> Option<Self> {
        let (&hash, rest) = payload.split_first()?;
        let (code, encrypted) = rest.split_at_checked(MAC_SIZE)?;
        if hash != PUBLIC_HASH || !encrypted.len().is_multiple_of(BLOCK_SIZE) {
            return None;
        }
        let mut mac = Hmac::<Sha256>::new_from_slice(&PUBLIC_KEY).ok()?;
        mac.update(encrypted);
        mac.verify_truncated_left(code).ok()?;

        let cipher = Aes128::new(&PUBLIC_KEY.into());
        let mut text = Vec::with_capacity(encrypted.len());
        for block in encrypted.chunks_exact(BLOCK_SIZE) {
            let mut block = aes::Block::try_from(block).ok()?;
            cipher.decrypt_block(&mut block);
            text.extend_from_slice(&block);
        }
        let text = text.get(TEXT_START..).unwrap_or_default();
        let end = text.windows(2).position(|pair| pair == b": ");
        Some(Self {
            sender: end.and_then(|end| clean_name(&text[..end])),
        })
    }
}

/// Encrypts a message as an app would, for tests and the simulator.
pub fn encrypt(key: [u8; 16], sender: &str, text: &str) -> Vec<u8> {
    use aes::cipher::BlockCipherEncrypt;
    use sha2::Digest;

    let mut plain = vec![0; TEXT_START];
    plain.extend(format!("{sender}: {text}").bytes());
    plain.resize(plain.len().next_multiple_of(BLOCK_SIZE), 0);
    let cipher = Aes128::new(&key.into());
    let encrypted: Vec<u8> = plain
        .chunks_exact(BLOCK_SIZE)
        .flat_map(|chunk| {
            let mut block = aes::Block::default();
            block.copy_from_slice(chunk);
            cipher.encrypt_block(&mut block);
            block
        })
        .collect();
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).expect("HMAC takes a key of any length");
    mac.update(&encrypted);
    let code = mac.finalize().into_bytes();
    [&[Sha256::digest(key)[0]], &code[..MAC_SIZE], &encrypted].concat()
}

/// As [`encrypt`], on the Public channel.
pub fn encrypt_public(sender: &str, text: &str) -> Vec<u8> {
    encrypt(PUBLIC_KEY, sender, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sender(name: &str, text: &str) -> Option<String> {
        PublicMessage::decode(&encrypt_public(name, text))?.sender
    }

    #[test]
    fn reads_only_the_name() {
        assert_eq!(sender("Sim 03", "hi: there").as_deref(), Some("Sim 03"));
        assert_eq!(sender("a:b", "hi").as_deref(), Some("a:b"));
        assert_eq!(sender("Señor 📡", "hi").as_deref(), Some("Señor 📡"));
        assert_eq!(sender("x\u{202E}\n", "hi").as_deref(), Some("x"));
        assert_eq!(sender("", "hi"), None);
    }

    #[test]
    fn another_channel_is_left_alone() {
        let mut other = encrypt([7; 16], "Sim 03", "hi");
        assert_eq!(PublicMessage::decode(&other), None);
        // Even one with the same channel hash.
        other[0] = PUBLIC_HASH;
        assert_eq!(PublicMessage::decode(&other), None);
    }

    #[test]
    fn damage_is_noticed() {
        let good = encrypt_public("Sim 03", "hi");
        assert!(PublicMessage::decode(&good).is_some());
        for n in 0..good.len() {
            assert_eq!(PublicMessage::decode(&good[..n]), None, "{n} bytes");
            let mut bad = good.clone();
            bad[n] ^= 1;
            assert_eq!(PublicMessage::decode(&bad), None, "byte {n}");
        }
    }
}
