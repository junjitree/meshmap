//! Packets from the broker into the store, and on to open pages.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rumqttc::{AsyncClient, Event, MqttOptions, Packet as Mqtt, QoS};
use serde::Deserialize;
use tokio::sync::broadcast;

use crate::config::Broker;
use crate::hex;
use crate::packet::Packet;
use crate::store::{Millis, PublicKey, Store};
use crate::view::{NodeView, ReceptionView, hops, resolve};

/// `meshcore/<region>/<observer key>/packets`, for every region and observer.
const TOPIC: &str = "meshcore/+/+/packets";
const RETRY: Duration = Duration::from_secs(5);
/// Updates a slow page may fall behind by before it misses some.
const BACKLOG: usize = 256;

/// The store, and the updates open pages are waiting for.
pub struct Mesh {
    store: Mutex<Store>,
    updates: broadcast::Sender<Update>,
    read_senders: Vec<String>,
}

/// One live update, already written as JSON for every page to share.
#[derive(Debug, Clone)]
pub struct Update {
    pub event: &'static str,
    pub json: Arc<str>,
}

/// The part of an observer's message that is used. Its clock is not: an
/// observer can be wrong about the time, and the map needs one clock.
#[derive(Deserialize)]
struct Report {
    raw: String,
}

pub fn now() -> Millis {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as Millis)
}

impl Mesh {
    /// `read_senders` is as in the config.
    pub fn new(store: Store, read_senders: Vec<String>) -> Self {
        Self {
            store: Mutex::new(store),
            updates: broadcast::channel(BACKLOG).0,
            read_senders,
        }
    }

    /// SQLite rolls back whatever a panic interrupted, so the store stays
    /// usable after one.
    pub fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn updates(&self) -> broadcast::Receiver<Update> {
        self.updates.subscribe()
    }

    /// Takes one message. The error says why it was ignored.
    pub fn receive(&self, topic: &str, payload: &[u8], time: Millis) -> Result<(), String> {
        let observer = observer_key(topic).ok_or("topic has no observer key")?;
        let report: Report = serde_json::from_slice(payload).map_err(|e| e.to_string())?;
        let raw = hex::decode(&report.raw).ok_or("raw packet is not hex")?;
        let packet = Packet::decode(&raw).map_err(|e| e.to_string())?;
        self.save(&observer, &raw, &packet, time)
            .map_err(|e| e.to_string())
    }

    fn save(
        &self,
        observer: &PublicKey,
        raw: &[u8],
        packet: &Packet,
        time: Millis,
    ) -> rusqlite::Result<()> {
        let sender = packet
            .public_message
            .as_ref()
            .and_then(|message| message.sender.as_deref())
            .filter(|name| self.read_senders.iter().any(|n| n == "*" || n == name));
        let mut store = self.store();
        let (reception, heard) = store.batch(|store| {
            let Some(reception) = store.record(time, observer, raw, packet, sender)? else {
                return Ok((None, Vec::new()));
            };
            let mut heard = Vec::new();
            if let Some(advert) = &packet.advert {
                store.apply_advert(advert, time)?;
                heard.push(advert.public_key);
            }
            let forwarders = store.forwarders()?;
            let (path, done) = hops(&packet.route);
            for key in path[..done]
                .iter()
                .filter_map(|h| resolve(h, &forwarders).ok())
            {
                store.mark_heard(&key, time)?;
                heard.push(key);
            }
            let view = ReceptionView::new(&reception, &forwarders);
            Ok((Some(view), heard))
        })?;
        // Nodes first, so that the page can place the packet's hops.
        for key in heard {
            if let Some(node) = store.node(&key)? {
                self.send("node", &NodeView::from(&node));
            }
        }
        if let Some(view) = reception {
            self.send("packet", &view);
        }
        Ok(())
    }

    fn send(&self, event: &'static str, body: &impl serde::Serialize) {
        match serde_json::to_string(body) {
            // An error here only means that no page is open.
            Ok(json) => drop(self.updates.send(Update {
                event,
                json: json.into(),
            })),
            Err(e) => eprintln!("meshmap: cannot encode {event}: {e}"),
        }
    }
}

fn observer_key(topic: &str) -> Option<PublicKey> {
    let key = topic.split('/').nth(2)?;
    hex::decode(key)?.try_into().ok()
}

/// Listens to the broker for as long as the program runs.
pub async fn run(mesh: Arc<Mesh>, broker: Broker) -> std::io::Result<()> {
    // Unique per run, as a broker drops the older of two equal ids.
    let id = format!("meshmap-{}", now());
    let mut options = MqttOptions::new(id, broker.host, broker.port);
    options.set_keep_alive(Duration::from_secs(30));
    if let Some(login) = &broker.login {
        options.set_credentials(&login.username, login.password()?);
    }
    let (client, mut events) = AsyncClient::new(options, 10);
    let mut connected = false;
    loop {
        match events.poll().await {
            Ok(Event::Incoming(Mqtt::ConnAck(_))) => {
                connected = true;
                eprintln!("meshmap: connected to the broker");
                // The subscription does not survive a lost connection.
                if let Err(e) = client.try_subscribe(TOPIC, QoS::AtMostOnce) {
                    eprintln!("meshmap: cannot subscribe: {e}");
                }
            }
            // A retained message is an old one, kept for new subscribers.
            Ok(Event::Incoming(Mqtt::Publish(p))) if !p.retain => {
                if let Err(e) = mesh.receive(&p.topic, &p.payload, now()) {
                    eprintln!("meshmap: ignored a packet: {e}");
                }
            }
            Ok(_) => {}
            Err(e) => {
                if connected {
                    eprintln!("meshmap: lost the broker");
                }
                connected = false;
                eprintln!("meshmap: broker: {e}, retrying in {}s", RETRY.as_secs());
                tokio::time::sleep(RETRY).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advert::tests::signed_payload;
    use crate::channel::encrypt_public;
    use crate::store::{Filter, Window};
    use crate::view::Hop;

    fn topic() -> String {
        format!("meshcore/CEB/{}/packets", "AB".repeat(32))
    }

    fn message(raw: &[u8]) -> Vec<u8> {
        format!(r#"{{"SNR":6.5,"raw":"{}"}}"#, hex::encode(raw)).into_bytes()
    }

    fn mesh() -> Mesh {
        Mesh::new(Store::in_memory().unwrap(), vec!["Sim 03".to_owned()])
    }

    #[test]
    fn advert_places_a_node_then_paths_name_it() {
        let mesh = mesh();
        let mut updates = mesh.updates();
        let mut raw = vec![0x11, 0x00];
        raw.extend(signed_payload(b"\x82Hill"));
        let key: PublicKey = raw[2..34].try_into().unwrap();
        mesh.receive(&topic(), &message(&raw), 100).unwrap();
        assert_eq!(updates.try_recv().unwrap().event, "node");
        assert_eq!(updates.try_recv().unwrap().event, "packet");

        let flood = [0x15, 0x42, key[0], key[1], 0xEE, 0xEE, 1, 2, 3];
        mesh.receive(&topic(), &message(&flood), 200).unwrap();
        let store = mesh.store();
        assert_eq!(store.node(&key).unwrap().unwrap().heard_at, 200);
        let (page, _) = store
            .receptions(Window::Before(300), &Filter::default())
            .unwrap();
        let view = ReceptionView::new(&page[0], &store.forwarders().unwrap());
        assert_eq!(view.done, 2);
        let key = hex::encode(&key);
        let hash = "eeee".to_owned();
        assert_eq!(view.hops, [Hop::Node { key }, Hop::Unknown { hash }]);
    }

    #[test]
    fn only_listed_senders_are_named() {
        let mesh = mesh();
        let mut updates = mesh.updates();
        for (name, expected) in [
            ("Sim 03", r#""sender":"Sim 03""#),
            ("Else", r#""sender":null"#),
        ] {
            let raw = [&[0x15, 0x01, 9][..], &encrypt_public(name, "secret")].concat();
            mesh.receive(&topic(), &message(&raw), 1).unwrap();
            let json = updates.try_recv().unwrap().json;
            assert!(json.contains(expected), "{json}");
        }
    }

    #[test]
    fn repeat_delivery_is_silent() {
        let mesh = mesh();
        let raw = message(&[0x15, 0x00, 1, 2, 3]);
        mesh.receive(&topic(), &raw, 1).unwrap();
        let mut updates = mesh.updates();
        mesh.receive(&topic(), &raw, 2).unwrap();
        assert!(updates.try_recv().is_err());
    }

    #[test]
    fn hops_still_ahead_are_not_heard() {
        let mesh = mesh();
        let mut advert = vec![0x11, 0x00];
        advert.extend(signed_payload(b"\x82Hill"));
        mesh.receive(&topic(), &message(&advert), 100).unwrap();
        let direct = [0x0A, 0x01, advert[2], 9, 9];
        mesh.receive(&topic(), &message(&direct), 200).unwrap();
        assert_eq!(mesh.store().nodes().unwrap()[0].heard_at, 100);
    }

    #[test]
    fn bad_messages_are_errors() {
        let mesh = mesh();
        let good = message(&[0x15, 0x00, 1]);
        assert!(
            mesh.receive("meshcore/CEB/short/packets", &good, 1)
                .is_err()
        );
        for bad in [
            &b"{}"[..],
            b"not json",
            br#"{"raw":"zz"}"#,
            br#"{"raw":""}"#,
        ] {
            assert!(mesh.receive(&topic(), bad, 1).is_err());
        }
        assert!(mesh.receive(&topic(), &good, 1).is_ok());
    }
}
