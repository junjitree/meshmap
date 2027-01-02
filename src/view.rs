//! What the page is told: packets with their hops matched to known nodes.

use serde::{Deserialize, Serialize};

use crate::advert::Role;
use crate::hex;
use crate::packet::{PathHash, PayloadType, Route};
use crate::store::{Filter, Millis, Node, PublicKey, Reception};

/// Every length a path or a trace can have for a hash.
const HASH_SIZES: [usize; 5] = [1, 2, 3, 4, 8];

#[derive(Debug, PartialEq, Serialize)]
pub struct NodeView {
    pub key: String,
    pub name: Option<String>,
    pub role: &'static str,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub heard_at: Millis,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct ReceptionView {
    pub id: i64,
    pub time: Millis,
    pub observer: i64,
    /// Who it says it is from, which nothing proves.
    pub sender: Option<String>,
    /// The same for every copy and step of one packet.
    pub packet: String,
    #[serde(rename = "type")]
    pub payload_type: &'static str,
    /// `flood`, `direct` or `trace`.
    pub route: &'static str,
    pub hops: Vec<Hop>,
    /// How many of `hops` the packet has been through. The rest are where it
    /// was still meant to go.
    pub done: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Hop {
    Node {
        key: String,
    },
    /// No known repeater has this hash.
    Unknown {
        hash: String,
    },
    /// Several do, and nothing says which one it was.
    Ambiguous {
        hash: String,
        matches: usize,
    },
}

impl From<&Node> for NodeView {
    fn from(node: &Node) -> Self {
        Self {
            key: hex::encode(&node.public_key),
            name: node.name.clone(),
            role: match node.role {
                Role::Companion => "companion",
                Role::Repeater => "repeater",
                Role::Room => "room",
                Role::Sensor => "sensor",
                Role::Unknown(_) => "unknown",
            },
            lat: node.position.map(|p| p.lat),
            lon: node.position.map(|p| p.lon),
            heard_at: node.heard_at,
        }
    }
}

/// The one node in `forwarders` with this hash, or else how many there are.
pub fn resolve(hash: &PathHash, forwarders: &[PublicKey]) -> Result<PublicKey, usize> {
    let mut matches = forwarders.iter().filter(|key| hash.matches(key));
    match (matches.next(), matches.count()) {
        (Some(key), 0) => Ok(*key),
        (None, _) => Err(0),
        (Some(_), more) => Err(more + 1),
    }
}

/// What a page asks to see, by public key in hex or by sender's name.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FilterQuery {
    pub nodes: Vec<String>,
    pub senders: Vec<String>,
}

impl FilterQuery {
    pub fn len(&self) -> usize {
        self.nodes.len() + self.senders.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Finds what identifies each node in a packet. A hash it shares with
    /// another repeater does not, just as on the map.
    pub fn resolve(&self, nodes: &[Node], forwarders: &[PublicKey]) -> Filter {
        let mut filter = Filter {
            hashes: Vec::new(),
            senders: self.senders.clone(),
            active: !self.is_empty(),
        };
        for node in nodes {
            let key = hex::encode(&node.public_key);
            if !self.nodes.contains(&key) {
                continue;
            }
            for size in HASH_SIZES {
                let hash = PathHash::of(&node.public_key, size);
                if resolve(&hash, forwarders) == Ok(node.public_key) {
                    filter.hashes.push(hex::encode(hash.as_bytes()));
                }
            }
            filter.hashes.push(key);
            filter.senders.extend(node.name.clone());
        }
        filter
    }
}

/// The hops of a route, and how many of them have happened.
pub fn hops(route: &Route) -> (&[PathHash], usize) {
    match route {
        Route::Flood { taken } => (taken, taken.len()),
        Route::Direct { ahead } => (ahead, 0),
        Route::Trace { route, done } => (route, *done),
    }
}

impl ReceptionView {
    pub fn new(reception: &Reception, forwarders: &[PublicKey]) -> Self {
        let packet = &reception.packet;
        let (path, mut done) = hops(&packet.route);
        let mut list: Vec<Hop> = path
            .iter()
            .map(|hash| match resolve(hash, forwarders) {
                Ok(key) => Hop::Node {
                    key: hex::encode(&key),
                },
                Err(matches) => {
                    let hash = hex::encode(hash.as_bytes());
                    match matches {
                        0 => Hop::Unknown { hash },
                        _ => Hop::Ambiguous { hash, matches },
                    }
                }
            })
            .collect();
        // An advert is the one packet that names its sender in full. On a
        // direct one with hops ahead, the hops between are already gone.
        if let Some(advert) = &packet.advert
            && done == list.len()
        {
            let key = hex::encode(&advert.public_key);
            list.insert(0, Hop::Node { key });
            done += 1;
        }
        Self {
            id: reception.id,
            time: reception.time,
            observer: reception.observer,
            sender: reception.sender.clone(),
            packet: hex::encode(&packet.event.0),
            payload_type: type_name(packet.payload_type),
            route: match packet.route {
                Route::Flood { .. } => "flood",
                Route::Direct { .. } => "direct",
                Route::Trace { .. } => "trace",
            },
            hops: list,
            done,
        }
    }
}

/// The names the page has a label and color for.
fn type_name(payload_type: PayloadType) -> &'static str {
    match payload_type {
        PayloadType::Request => "request",
        PayloadType::Response => "response",
        PayloadType::TextMessage => "text",
        PayloadType::Ack => "ack",
        PayloadType::Advert => "advert",
        PayloadType::GroupText => "group-text",
        PayloadType::GroupData => "group-data",
        PayloadType::AnonRequest => "anon-request",
        PayloadType::Path => "path",
        PayloadType::Trace => "trace",
        PayloadType::Multipart => "multipart",
        PayloadType::Control => "control",
        PayloadType::RawCustom => "raw-custom",
        PayloadType::Reserved(_) => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::Packet;

    fn key(start: &[u8]) -> PublicKey {
        let mut key = [0; 32];
        key[..start.len()].copy_from_slice(start);
        key
    }

    fn view(raw: &[u8], forwarders: &[PublicKey]) -> ReceptionView {
        let reception = Reception {
            id: 1,
            time: 2,
            observer: 3,
            packet: Packet::decode(raw).unwrap(),
            sender: None,
        };
        ReceptionView::new(&reception, forwarders)
    }

    #[test]
    fn shared_hash_is_never_guessed() {
        let known = [key(&[0xA1, 1]), key(&[0xA1, 2]), key(&[0xB2])];
        let hops = view(&[0x15, 0x03, 0xA1, 0xB2, 0xC3, 9], &known).hops;
        assert_eq!(
            serde_json::to_value(&hops).unwrap(),
            serde_json::json!([
                {"kind": "ambiguous", "hash": "a1", "matches": 2},
                {"kind": "node", "key": hex::encode(&known[2])},
                {"kind": "unknown", "hash": "c3"},
            ])
        );
        // A longer hash tells the two apart.
        let hops = view(&[0x15, 0x41, 0xA1, 2, 9], &known).hops;
        let key = hex::encode(&known[1]);
        assert_eq!(hops, [Hop::Node { key }]);
    }

    #[test]
    fn filter_uses_only_hashes_that_are_certain() {
        let node = |start: &[u8], name: &str, role| Node {
            public_key: key(start),
            name: Some(name.to_owned()),
            role,
            position: None,
            heard_at: 0,
        };
        let nodes = [
            node(&[0xA1, 1], "one", Role::Repeater),
            node(&[0xA1, 2], "two", Role::Repeater),
            node(&[0xC3], "phone", Role::Companion),
        ];
        let forwarders = [nodes[0].public_key, nodes[1].public_key];
        let filter = |n: usize| {
            let nodes_wanted = vec![hex::encode(&nodes[n].public_key)];
            let query = FilterQuery {
                nodes: nodes_wanted,
                senders: Vec::new(),
            };
            query.resolve(&nodes, &forwarders)
        };
        // One byte could be either repeater, so it is left out.
        let hashes = filter(0).hashes;
        assert_eq!(hashes[0], "a101");
        assert_eq!(hashes.last().unwrap().len(), 64);
        // A companion is never a hop, so only its full key counts.
        assert_eq!(filter(2).hashes, [hex::encode(&nodes[2].public_key)]);
        assert_eq!(filter(2).senders, ["phone"]);
        assert!(!FilterQuery::default().resolve(&nodes, &forwarders).active);
    }

    #[test]
    fn done_counts_only_hops_that_happened() {
        assert_eq!(view(&[0x15, 0x02, 1, 2, 9], &[]).done, 2);
        assert_eq!(view(&[0x0A, 0x02, 1, 2, 9], &[]).done, 0);
        let trace = [0x26, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3];
        let view = view(&trace, &[]);
        assert_eq!((view.done, view.hops.len()), (1, 3));
    }
}
