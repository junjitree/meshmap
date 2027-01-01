//! Decodes packets given as hex, one per line on standard input.
//!
//! `echo 1500616263 | cargo run --example decode`

use std::io;

use meshmap::packet::Packet;

fn main() -> io::Result<()> {
    for line in io::stdin().lines() {
        match parse_hex(line?.trim()) {
            None => println!("error: not hex"),
            Some(raw) => match Packet::decode(&raw) {
                Ok(packet) => println!("{packet:?}"),
                Err(e) => println!("error: {e}"),
            },
        }
    }
    Ok(())
}

fn parse_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}
