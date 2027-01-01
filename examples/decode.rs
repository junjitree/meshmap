//! Decodes packets given as hex, one per line on standard input.
//!
//! `echo 1500616263 | cargo run --example decode`

use std::io;

use meshmap::hex;
use meshmap::packet::Packet;

fn main() -> io::Result<()> {
    for line in io::stdin().lines() {
        match hex::decode(line?.trim()) {
            None => println!("error: not hex"),
            Some(raw) => match Packet::decode(&raw) {
                Ok(packet) => println!("{packet:?}"),
                Err(e) => println!("error: {e}"),
            },
        }
    }
    Ok(())
}
