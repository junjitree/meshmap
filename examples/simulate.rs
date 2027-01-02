//! Makes up a mesh and its traffic, to work on the map without a radio.
//!
//! - `simulate live <host:port> [nodes.json]` publishes to a broker until it is
//!   stopped.
//! - `simulate history <database> <hours> [nodes.json]` fills a database with
//!   the past, so that there is something to rewind to.
//!
//! The nodes file is a JSON list of `[name, role, lat, lon]`. Without one, the
//! nodes are invented too.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::error::Error;
use std::path::Path;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use ed25519_dalek::{Signer, SigningKey};
use meshmap::advert::Role;
use meshmap::channel::{encrypt, encrypt_public};
use meshmap::hex;
use meshmap::ingest::{Mesh, now};
use meshmap::store::{Millis, Store};
use rumqttc::{Client, MqttOptions, QoS};
use sha2::{Digest, Sha256};

const CENTER: (f64, f64) = (10.31, 123.94);
const KM_PER_DEGREE: f64 = 111.0;
/// How far the made-up observer hears, and how far repeaters reach.
const HEARS_KM: f64 = 7.0;
const LINK_KM: f64 = 16.0;
const LINKS: usize = 4;
/// How often someone sends something. Each packet takes a while to spread, so
/// several are on their way at once.
const BETWEEN_PACKETS: Duration = Duration::from_secs(7);
/// Radio settings: spreading factor, bandwidth, coding rate (4/5) and preamble.
const SPREADING: u32 = 11;
const BANDWIDTH_HZ: f64 = 62_500.0;
const CODING: f64 = 5.0;
const PREAMBLE_SYMBOLS: f64 = 16.0;
/// A repeater waits up to this many times the airtime before it passes a packet
/// on: five times `tx_delay_factor` or `direct_tx_delay_factor`, as MeshCore's
/// repeater sets them.
const FLOOD_WAIT: f64 = 2.5;
const DIRECT_WAIT: f64 = 1.5;
/// People who chat on a channel, added to every mesh and placed from its
/// center. Two share a name, as nothing stops that.
const PEOPLE: [(&str, f64, f64); 5] = [
    ("Sim Ana", 0.0, 0.02),
    ("Sim Ben", 0.03, -0.01),
    ("Sim Twin", 0.0, -0.045),
    ("Sim Twin", -0.03, -0.07),
    (NO_LOCATION, 0.02, -0.03),
];
/// Leaves its location out of its adverts.
const NO_LOCATION: &str = "Sim Nomad";

/// Name, role, latitude and longitude.
type Place = (String, String, f64, f64);

struct SimNode {
    key: SigningKey,
    name: String,
    role: Role,
    at: (f64, f64),
}

/// When a message was heard, and its bytes. The time counts from when the packet
/// was first sent, until it is put on the clock.
type Heard = (Millis, Vec<u8>);

struct Sim {
    nodes: Vec<SimNode>,
    /// For each node, the repeaters it reaches.
    links: Vec<Vec<usize>>,
    random: u64,
}

fn km(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1) * KM_PER_DEGREE
}

/// How long a packet takes to send, by the formula in Semtech's SX1276 data
/// sheet, for an explicit header, a checksum and low data rate optimization.
fn airtime(bytes: usize) -> f64 {
    let symbol = f64::from(1_u32 << SPREADING) / BANDWIDTH_HZ * 1000.0;
    let spreading = f64::from(SPREADING);
    let bits = 8.0 * bytes as f64 - 4.0 * spreading + 28.0 + 16.0;
    let payload = 8.0 + (bits / (4.0 * (spreading - 2.0))).ceil().max(0.0) * CODING;
    (PREAMBLE_SYMBOLS + 4.25 + payload) * symbol
}

impl Sim {
    fn new(mut nodes: Vec<Place>, seed: u64) -> Self {
        for (name, lat, lon) in PEOPLE {
            let at = (CENTER.0 + lat, CENTER.1 + lon);
            nodes.push((name.to_owned(), "companion".to_owned(), at.0, at.1));
        }
        let nodes: Vec<SimNode> = nodes
            .into_iter()
            .enumerate()
            .map(|(i, (name, role, lat, lon))| SimNode {
                key: SigningKey::from_bytes(&Sha256::digest(format!("{i} {name}")).into()),
                role: match role.as_str() {
                    "repeater" => Role::Repeater,
                    "room" => Role::Room,
                    "sensor" => Role::Sensor,
                    _ => Role::Companion,
                },
                name,
                at: (lat, lon),
            })
            .collect();
        let links = nodes
            .iter()
            .enumerate()
            .map(|(i, node)| {
                let mut near: Vec<(f64, usize)> = nodes
                    .iter()
                    .enumerate()
                    .filter(|(j, other)| *j != i && other.role == Role::Repeater)
                    .map(|(j, other)| (km(node.at, other.at), j))
                    .filter(|(distance, _)| *distance < LINK_KM)
                    .collect();
                near.sort_by(|a, b| a.0.total_cmp(&b.0));
                near.into_iter().take(LINKS).map(|(_, j)| j).collect()
            })
            .collect();
        Self {
            nodes,
            links,
            random: seed | 1,
        }
    }

    /// Xorshift64.
    fn next(&mut self) -> u64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        self.random
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 8) as usize % n
    }

    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() >> 24) as u8).collect()
    }

    fn hash(&self, node: usize, size: usize) -> Vec<u8> {
        self.nodes[node].key.verifying_key().to_bytes()[..size].to_vec()
    }

    fn hashes(&self, path: &[usize], size: usize) -> Vec<u8> {
        path.iter().flat_map(|n| self.hash(*n, size)).collect()
    }

    fn heard(&self, node: usize) -> bool {
        km(self.nodes[node].at, CENTER) < HEARS_KM
    }

    /// The shortest way from `from` to every node it can reach, without `from`.
    fn paths(&self, from: usize) -> HashMap<usize, Vec<usize>> {
        let mut paths = HashMap::from([(from, Vec::new())]);
        let mut queue = VecDeque::from([from]);
        while let Some(at) = queue.pop_front() {
            for &next in &self.links[at] {
                if !paths.contains_key(&next) {
                    let path = [&paths[&at][..], &[next]].concat();
                    paths.insert(next, path);
                    queue.push_back(next);
                }
            }
        }
        paths.remove(&from);
        paths
    }

    fn advert(&self, node: usize, time: Millis) -> Vec<u8> {
        let node = &self.nodes[node];
        let key = node.key.verifying_key().to_bytes();
        let time = ((time / 1000) as u32).to_le_bytes();
        let mut data = vec![0x80 | node.role.number()];
        if node.name != NO_LOCATION {
            data[0] |= 0x10;
            for degrees in [node.at.0, node.at.1] {
                data.extend(((degrees * 1e6) as i32).to_le_bytes());
            }
        }
        data.extend(node.name.bytes().take(32 - data.len()));
        let signature = node.key.sign(&[&key[..], &time, &data].concat());
        [&key[..], &time, &signature.to_bytes(), &data].concat()
    }

    /// How long a repeater takes to pass on a packet, with a random wait of up to
    /// `wait` times its airtime.
    fn relay_time(&mut self, bytes: usize, wait: f64) -> Millis {
        let airtime = airtime(bytes);
        (airtime * (1.0 + wait * self.below(1000) as f64 / 1000.0)) as Millis
    }

    /// Floods `payload`. Every repeater passes on the first copy that gets to it,
    /// and those in range are heard doing so.
    fn flood(&mut self, from: usize, kind: u8, payload: &[u8], size: usize) -> Vec<Heard> {
        let mut heard = Vec::new();
        let mut reached = HashSet::from([from]);
        // Copies being sent: when each ends, and its path. Soonest first.
        let mut sending = BinaryHeap::from([Reverse((0, Vec::<usize>::new()))]);
        while let Some(Reverse((time, path))) = sending.pop() {
            let at = *path.last().unwrap_or(&from);
            let header = [kind << 2 | 1, (size as u8 - 1) << 6 | path.len() as u8];
            let raw = [&header[..], &self.hashes(&path, size), payload].concat();
            if self.heard(at) {
                heard.push((time, raw.clone()));
            }
            if (path.len() + 1) * size > 64 {
                continue;
            }
            for next in self.links[at].clone() {
                if reached.insert(next) {
                    let end = time + self.relay_time(raw.len() + size, FLOOD_WAIT);
                    sending.push(Reverse((end, [&path[..], &[next]].concat())));
                }
            }
        }
        heard
    }

    /// Sends along a known route, heard from each repeater in range.
    fn along(&mut self, route: &[usize], kind: u8, payload: &[u8], size: usize) -> Vec<Heard> {
        let trace = kind == 9;
        let mut heard = Vec::new();
        let mut time = 0;
        for (i, &at) in route.iter().enumerate() {
            let mut raw = vec![kind << 2 | 2];
            if trace {
                raw.push(i as u8 + 1);
                raw.extend(vec![20; i + 1]);
                raw.extend(payload);
                raw.push(size as u8 - 1);
                raw.extend(self.hashes(route, size));
            } else {
                let ahead = &route[i + 1..];
                raw.push((size as u8 - 1) << 6 | ahead.len() as u8);
                raw.extend(self.hashes(ahead, size));
                raw.extend(payload);
            }
            time += self.relay_time(raw.len(), DIRECT_WAIT);
            if self.heard(at) {
                heard.push((time, raw));
            }
        }
        heard
    }

    /// Mostly on the Public channel, and some on one nobody else can read.
    fn channel_message(&mut self, from: usize) -> Vec<u8> {
        let text = hex::encode(&self.bytes(6));
        let name = match self.below(8) {
            // A name does not need a node.
            0 => "Sim: visitor".to_owned(),
            _ => self.nodes[from].name.clone(),
        };
        match self.below(4) {
            0 => encrypt([7; 16], &name, &text),
            _ => encrypt_public(&name, &text),
        }
    }

    fn packet(&mut self, time: Millis) -> Vec<Heard> {
        let from = self.below(self.nodes.len());
        // Mostly two-byte hashes, and some of the older one-byte kind.
        let size = if self.below(5) == 0 { 1 } else { 2 };
        match self.below(10) {
            0..3 => {
                let advert = self.advert(from, time);
                self.flood(from, 4, &advert, size)
            }
            3..7 => {
                let kind = [5, 5, 5, 2, 0, 7][self.below(6)];
                if kind == 5 {
                    let from = self.nodes.len() - 1 - self.below(PEOPLE.len());
                    let payload = self.channel_message(from);
                    return self.flood(from, kind, &payload, size);
                }
                let payload = self.bytes(36);
                self.flood(from, kind, &payload, size)
            }
            n => {
                let paths = self.paths(from);
                let mut ends: Vec<_> = paths.values().filter(|p| p.len() > 1).collect();
                ends.sort();
                if ends.is_empty() {
                    return Vec::new();
                }
                let route = ends[self.below(ends.len())].clone();
                if n == 9 {
                    let payload = self.bytes(8);
                    self.along(&route, 9, &payload, size)
                } else {
                    let (kind, length) = [(3, 4), (1, 36), (2, 36)][self.below(3)];
                    let payload = self.bytes(length);
                    self.along(&route, kind, &payload, size)
                }
            }
        }
    }
}

/// A scatter of nodes around the center, from a golden-angle spiral.
fn invented() -> Vec<Place> {
    (0..24)
        .map(|n| {
            let (angle, radius) = (f64::from(n) * 2.4, 0.035 * f64::from(n + 1).sqrt());
            let role = match n % 8 {
                3 => "companion",
                5 => "room",
                7 => "sensor",
                _ => "repeater",
            };
            (
                format!("Sim {n:02}"),
                role.to_owned(),
                CENTER.0 + radius * angle.sin(),
                CENTER.1 + radius * angle.cos(),
            )
        })
        .collect()
}

fn load(path: Option<&String>) -> Result<Vec<Place>, Box<dyn Error>> {
    match path {
        Some(path) => Ok(serde_json::from_str(&fs::read_to_string(path)?)?),
        None => Ok(invented()),
    }
}

fn topic() -> String {
    format!("meshcore/CEB/{}/packets", "AB".repeat(32))
}

fn message(raw: &[u8]) -> String {
    format!(r#"{{"raw":"{}"}}"#, hex::encode(raw))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["live", address, ..] => {
            let (host, port) = address.split_once(':').ok_or("expected host:port")?;
            live(host, port.parse()?, load(args.get(2))?)
        }
        ["history", database, hours, ..] => {
            history(Path::new(database), hours.parse()?, load(args.get(3))?)
        }
        _ => Err("usage: simulate live <host:port> | history <database> <hours>".into()),
    }
}

fn history(database: &Path, hours: i64, nodes: Vec<Place>) -> Result<(), Box<dyn Error>> {
    let mesh = Mesh::new(Store::open(database)?, vec!["*".to_owned()]);
    let mut sim = Sim::new(nodes, now() as u64);
    let end = now();
    let mut time = end - hours * 60 * 60 * 1000;
    let mut heard: Vec<Heard> = Vec::new();
    while time < end {
        heard.extend(
            sim.packet(time)
                .into_iter()
                .map(|(after, raw)| (time + after, raw)),
        );
        // Busy and quiet spells, about an hour and a half apart.
        let wave = 1.2 + (time as f64 / 900_000.0).sin();
        time += (wave * 30_000.0) as Millis + sim.below(20_000) as Millis;
    }
    heard.retain(|(time, _)| *time < end);
    heard.sort();
    for (time, raw) in heard {
        mesh.receive(&topic(), message(&raw).as_bytes(), time)?;
    }
    Ok(())
}

fn live(host: &str, port: u16, nodes: Vec<Place>) -> Result<(), Box<dyn Error>> {
    let mut options = MqttOptions::new("meshmap-simulate", host, port);
    options.set_keep_alive(Duration::from_secs(30));
    let (client, mut events) = Client::new(options, 64);
    thread::spawn(move || {
        for event in events.iter() {
            if let Err(e) = event {
                eprintln!("broker: {e}");
                thread::sleep(Duration::from_secs(5));
            }
        }
    });
    let mut sim = Sim::new(nodes, now() as u64);
    let mut waiting: BinaryHeap<Reverse<Heard>> = BinaryHeap::new();
    let mut next = Instant::now();
    loop {
        if Instant::now() >= next {
            next += BETWEEN_PACKETS;
            let time = now();
            let heard = sim.packet(time).into_iter();
            waiting.extend(heard.map(|(after, raw)| Reverse((time + after, raw))));
        }
        while waiting
            .peek()
            .is_some_and(|Reverse((time, _))| *time <= now())
        {
            if let Some(Reverse((_, raw))) = waiting.pop() {
                client.publish(topic(), QoS::AtMostOnce, false, message(&raw))?;
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
}
