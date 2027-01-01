//! Bytes to and from hex text.

pub fn encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Reads hex in either case. `None` if it is anything else.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_rejects() {
        assert_eq!(decode("00aBfF"), Some(vec![0x00, 0xAB, 0xFF]));
        assert_eq!(encode(&[0x00, 0xAB, 0xFF]), "00abff");
        for bad in ["0", "zz", "+1", "é", "0x"] {
            assert_eq!(decode(bad), None, "{bad}");
        }
    }
}
