//! What has been heard, in SQLite.
//!
//! Packets are kept as the raw bytes and decoded again when read, so a decoder
//! fix also corrects the history.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Result, Row, params};

use crate::advert::{Advert, Position, Role};
use crate::hex;
use crate::packet::{Packet, PacketId, Route};

/// Most receptions one query returns.
pub const PAGE_SIZE: usize = 500;

/// Milliseconds since the Unix epoch, by the server's clock.
pub type Millis = i64;

pub type PublicKey = [u8; 32];

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub public_key: PublicKey,
    pub name: Option<String>,
    pub role: Role,
    pub position: Option<Position>,
    pub heard_at: Millis,
}

/// One packet heard once. A flood is heard again from each repeater in range,
/// with a longer path every time.
#[derive(Debug, Clone, PartialEq)]
pub struct Reception {
    pub id: i64,
    pub time: Millis,
    pub observer: i64,
    pub packet: Packet,
    /// Who a message on the Public channel says it is from.
    pub sender: Option<String>,
}

/// Which receptions count: those through any of these nodes, or that say they
/// are from any of these names, if they are also of one of these types. An empty
/// filter lets everything through.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Hashes that name one of the nodes and no other, in hex.
    pub hashes: Vec<String>,
    pub senders: Vec<String>,
    /// Set if nodes or names were asked for, even if none can match.
    pub active: bool,
    /// By name. `None` is every type.
    pub types: Option<Vec<String>>,
}

/// Which receptions to read.
#[derive(Debug, Clone, Copy)]
pub enum Window {
    /// Oldest first, from `from` up to but not including `to`.
    Forward { from: Millis, to: Millis },
    /// The latest ones before this time, newest first.
    Before(Millis),
}

/// Whether a reception passes a [`Filter`], given its `params` as ?3 to ?6.
const MATCHES: &str = "(?6 IS NULL OR type IN (SELECT value FROM json_each(?6)))
    AND (NOT ?3
    OR sender IN (SELECT value FROM json_each(?5))
    OR EXISTS (SELECT 1 FROM hops WHERE reception = receptions.id
               AND hash IN (SELECT value FROM json_each(?4))))";

impl Filter {
    fn params(&self) -> (bool, String, String, Option<String>) {
        let list = |names: &[String]| serde_json::Value::from(names.to_vec()).to_string();
        (
            self.active,
            list(&self.hashes),
            list(&self.senders),
            self.types.as_deref().map(list),
        )
    }
}

pub struct Store {
    db: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::prepare(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(db: Connection) -> Result<Self> {
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS nodes (
                public_key BLOB PRIMARY KEY,
                name TEXT,
                role INTEGER NOT NULL,
                lat REAL,
                lon REAL,
                advert_time INTEGER NOT NULL,
                heard_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS observers (
                id INTEGER PRIMARY KEY,
                public_key BLOB NOT NULL UNIQUE
            );
            CREATE TABLE IF NOT EXISTS receptions (
                id INTEGER PRIMARY KEY,
                time INTEGER NOT NULL,
                observer INTEGER NOT NULL REFERENCES observers(id),
                event BLOB NOT NULL,
                type TEXT NOT NULL,
                raw BLOB NOT NULL,
                sender TEXT,
                UNIQUE (observer, event, raw)
            );
            CREATE TABLE IF NOT EXISTS hops (
                reception INTEGER NOT NULL REFERENCES receptions(id) ON DELETE CASCADE,
                hash TEXT NOT NULL,
                PRIMARY KEY (reception, hash)
            ) WITHOUT ROWID;
            CREATE INDEX IF NOT EXISTS receptions_by_time ON receptions(time);",
        )?;
        Ok(Self { db })
    }

    /// Runs `work` in one transaction, which makes many writes much faster.
    pub fn batch<T>(&mut self, work: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        self.db.execute_batch("BEGIN")?;
        let result = work(self);
        self.db.execute_batch(match result {
            Ok(_) => "COMMIT",
            Err(_) => "ROLLBACK",
        })?;
        result
    }

    /// Saves one reception, without the text of a message anyone could read.
    /// `sender` is the name to keep with it. `None` if this observer already reported these
    /// exact bytes, which is the broker delivering it twice.
    pub fn record(
        &self,
        time: Millis,
        observer: &PublicKey,
        raw: &[u8],
        packet: &Packet,
        sender: Option<&str>,
    ) -> Result<Option<Reception>> {
        self.db.execute(
            "INSERT OR IGNORE INTO observers (public_key) VALUES (?1)",
            [observer],
        )?;
        let observer = self.db.query_row(
            "SELECT id FROM observers WHERE public_key = ?1",
            [observer],
            |row| row.get(0),
        )?;
        let added = self.db.execute(
            "INSERT OR IGNORE INTO receptions (time, observer, event, type, raw, sender)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                time,
                observer,
                packet.event.0,
                packet.payload_type.name(),
                packet.keepable(raw),
                sender
            ],
        )?;
        if added == 0 {
            return Ok(None);
        }
        let id = self.db.last_insert_rowid();
        let mut add_hop = self
            .db
            .prepare_cached("INSERT OR IGNORE INTO hops (reception, hash) VALUES (?1, ?2)")?;
        let (Route::Flood { taken: path }
        | Route::Direct { ahead: path }
        | Route::Trace { route: path, .. }) = &packet.route;
        for hash in path {
            add_hop.execute(params![id, hex::encode(hash.as_bytes())])?;
        }
        if let Some(advert) = &packet.advert {
            add_hop.execute(params![id, hex::encode(&advert.public_key)])?;
        }
        Ok(Some(Reception {
            id,
            time,
            observer,
            packet: packet.clone(),
            sender: sender.map(str::to_owned),
        }))
    }

    /// Applies an advert to its node. One no newer than the last is a repeat or
    /// a replay, so it proves the node exists but changes nothing about it.
    pub fn apply_advert(&self, advert: &Advert, time: Millis) -> Result<()> {
        self.db.execute(
            "INSERT INTO nodes (public_key, name, role, lat, lon, advert_time, heard_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (public_key) DO UPDATE SET
                name = excluded.name, role = excluded.role,
                lat = excluded.lat, lon = excluded.lon,
                advert_time = excluded.advert_time
             WHERE excluded.advert_time > nodes.advert_time",
            params![
                advert.public_key,
                advert.name,
                advert.role.number(),
                advert.position.map(|p| p.lat),
                advert.position.map(|p| p.lon),
                advert.timestamp,
                time,
            ],
        )?;
        self.mark_heard(&advert.public_key, time)
    }

    pub fn mark_heard(&self, node: &PublicKey, time: Millis) -> Result<()> {
        self.db.execute(
            "UPDATE nodes SET heard_at = ?2 WHERE public_key = ?1 AND heard_at < ?2",
            params![node, time],
        )?;
        Ok(())
    }

    pub fn nodes(&self) -> Result<Vec<Node>> {
        self.db
            .prepare_cached(
                "SELECT public_key, name, role, lat, lon, heard_at FROM nodes ORDER BY public_key",
            )?
            .query_map([], read_node)?
            .collect()
    }

    pub fn node(&self, key: &PublicKey) -> Result<Option<Node>> {
        self.db
            .prepare_cached(
                "SELECT public_key, name, role, lat, lon, heard_at FROM nodes
                 WHERE public_key = ?1",
            )?
            .query_row([key], read_node)
            .optional()
    }

    /// The nodes that forward packets, and so can appear in a path.
    pub fn forwarders(&self) -> Result<Vec<PublicKey>> {
        self.db
            .prepare_cached("SELECT public_key FROM nodes WHERE role IN (?1, ?2)")?
            .query_map([Role::Repeater.number(), Role::Room.number()], |row| {
                row.get(0)
            })?
            .collect()
    }

    /// At most [`PAGE_SIZE`] receptions, and whether that left any out.
    pub fn receptions(&self, window: Window, filter: &Filter) -> Result<(Vec<Reception>, bool)> {
        let (from, to, order) = match window {
            Window::Forward { from, to } => (from, to, "ASC"),
            Window::Before(to) => (Millis::MIN, to, "DESC"),
        };
        let mut query = self.db.prepare_cached(&format!(
            "SELECT id, time, observer, raw, event, sender FROM receptions
             WHERE time >= ?1 AND time < ?2 AND {MATCHES}
             ORDER BY time {order}, id {order} LIMIT {PAGE_SIZE} + 1"
        ))?;
        let (active, hashes, senders, types) = filter.params();
        let mut rows = query.query(params![from, to, active, hashes, senders, types])?;
        let mut page = Vec::new();
        for _ in 0..PAGE_SIZE {
            let Some(row) = rows.next()? else {
                return Ok((page, false));
            };
            let raw: Vec<u8> = row.get(3)?;
            // These bytes decoded once, but a later decoder may be stricter.
            if let Ok(mut packet) = Packet::decode(&raw) {
                // Not from `raw`, which may have lost its text.
                packet.event = PacketId(row.get(4)?);
                page.push(Reception {
                    id: row.get(0)?,
                    time: row.get(1)?,
                    observer: row.get(2)?,
                    packet,
                    sender: row.get(5)?,
                });
            }
        }
        Ok((page, rows.next()?.is_some()))
    }

    /// Every name a stored message says it is from.
    pub fn senders(&self) -> Result<Vec<String>> {
        self.db
            .prepare_cached(
                "SELECT DISTINCT sender FROM receptions WHERE sender IS NOT NULL ORDER BY sender",
            )?
            .query_map([], |row| row.get(0))?
            .collect()
    }

    /// How many different packets were heard in each of `slots` equal parts of
    /// the time from `from` to `to`.
    pub fn activity(
        &self,
        from: Millis,
        to: Millis,
        slots: u16,
        filter: &Filter,
    ) -> Result<Vec<u32>> {
        let mut counts = vec![0; usize::from(slots)];
        let span = (to - from).max(1);
        let mut query = self.db.prepare_cached(&format!(
            "SELECT (time - ?1) * ?8 / ?7, COUNT(DISTINCT event) FROM receptions
             WHERE time >= ?1 AND time < ?2 AND {MATCHES} GROUP BY 1"
        ))?;
        let (active, hashes, senders, types) = filter.params();
        let mut rows = query.query(params![
            from, to, active, hashes, senders, types, span, slots
        ])?;
        while let Some(row) = rows.next()? {
            counts[usize::from(row.get::<_, u16>(0)?)] = row.get(1)?;
        }
        Ok(counts)
    }

    /// Deletes packets heard before `cutoff`, and nodes not heard since.
    pub fn prune(&self, cutoff: Millis) -> Result<()> {
        self.db
            .execute("DELETE FROM receptions WHERE time < ?1", [cutoff])?;
        self.db
            .execute("DELETE FROM nodes WHERE heard_at < ?1", [cutoff])?;
        Ok(())
    }
}

fn read_node(row: &Row) -> Result<Node> {
    let (lat, lon): (Option<f64>, Option<f64>) = (row.get(3)?, row.get(4)?);
    Ok(Node {
        public_key: row.get(0)?,
        name: row.get(1)?,
        role: Role::from_number(row.get(2)?),
        position: lat.zip(lon).map(|(lat, lon)| Position { lat, lon }),
        heard_at: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advert::tests::signed_payload;
    use crate::channel::encrypt_public;

    const OBSERVER: PublicKey = [0xAB; 32];

    fn flood(path: &[u8], payload: &[u8]) -> Vec<u8> {
        [&[0x15, path.len() as u8], path, payload].concat()
    }

    fn record(store: &Store, time: Millis, raw: &[u8]) -> Option<Reception> {
        let packet = Packet::decode(raw).unwrap();
        store.record(time, &OBSERVER, raw, &packet, None).unwrap()
    }

    fn times((page, more): (Vec<Reception>, bool)) -> (Vec<Millis>, bool) {
        (page.iter().map(|r| r.time).collect(), more)
    }

    #[test]
    fn same_bytes_from_one_observer_count_once() {
        let store = Store::in_memory().unwrap();
        let raw = flood(&[1], b"hi");
        let packet = Packet::decode(&raw).unwrap();
        assert!(record(&store, 10, &raw).is_some());
        assert_eq!(record(&store, 20, &raw), None);
        assert!(record(&store, 30, &flood(&[1, 2], b"hi")).is_some());
        assert!(
            store
                .record(40, &[1; 32], &raw, &packet, None)
                .unwrap()
                .is_some()
        );
        let window = Window::Before(100);
        assert_eq!(
            times(store.receptions(window, &Filter::default()).unwrap()),
            (vec![40, 30, 10], false)
        );
        // Three receptions of one packet.
        assert_eq!(
            store.activity(0, 100, 2, &Filter::default()).unwrap(),
            [1, 0]
        );
    }

    #[test]
    fn windows_and_pages() {
        let store = Store::in_memory().unwrap();
        for n in 0..PAGE_SIZE as u32 + 1 {
            record(&store, n.into(), &flood(&[], &n.to_le_bytes()));
        }
        let last = PAGE_SIZE as Millis;
        let all = Window::Forward {
            from: 0,
            to: last + 1,
        };
        let (page, more) = times(store.receptions(all, &Filter::default()).unwrap());
        assert_eq!((page.len(), page[0], more), (PAGE_SIZE, 0, true));
        let exact = Window::Forward {
            from: 1,
            to: last + 1,
        };
        assert!(!store.receptions(exact, &Filter::default()).unwrap().1);
        let some = Window::Forward { from: 3, to: 6 };
        assert_eq!(
            times(store.receptions(some, &Filter::default()).unwrap()).0,
            [3, 4, 5]
        );
    }

    #[test]
    fn activity_slots() {
        let store = Store::in_memory().unwrap();
        for (n, time) in [0, 9, 10, 29, 30].into_iter().enumerate() {
            record(&store, time, &flood(&[], &[n as u8]));
        }
        assert_eq!(
            store.activity(0, 30, 3, &Filter::default()).unwrap(),
            [2, 1, 1]
        );
    }

    fn advert(timestamp: u32, name: &str, position: Option<Position>) -> Advert {
        let payload = signed_payload(b"\x82x");
        Advert {
            timestamp,
            name: Some(name.to_owned()),
            position,
            ..Advert::decode(&payload).unwrap()
        }
    }

    #[test]
    fn only_a_newer_advert_changes_a_node() {
        let store = Store::in_memory().unwrap();
        let here = Some(Position { lat: 1.0, lon: 2.0 });
        store
            .apply_advert(&advert(100, "first", here), 1000)
            .unwrap();
        store
            .apply_advert(&advert(100, "replay", None), 2000)
            .unwrap();
        let node = &store.nodes().unwrap()[0];
        assert_eq!(node.name.as_deref(), Some("first"));
        assert_eq!((node.position, node.heard_at), (here, 2000));
        // A node that stops sharing its position is taken off the map.
        store
            .apply_advert(&advert(101, "second", None), 1500)
            .unwrap();
        let node = &store.nodes().unwrap()[0];
        assert_eq!(node.name.as_deref(), Some("second"));
        assert_eq!((node.position, node.heard_at), (None, 2000));
    }

    #[test]
    fn prune_forgets_the_old() {
        let store = Store::in_memory().unwrap();
        store.apply_advert(&advert(1, "old", None), 10).unwrap();
        record(&store, 10, &flood(&[], b"old"));
        record(&store, 20, &flood(&[], b"new"));
        store.prune(20).unwrap();
        assert!(store.nodes().unwrap().is_empty());
        let window = Window::Before(100);
        assert_eq!(
            times(store.receptions(window, &Filter::default()).unwrap()).0,
            [20]
        );
    }

    #[test]
    fn failed_batch_leaves_nothing() {
        let mut store = Store::in_memory().unwrap();
        let result: Result<()> = store.batch(|store| {
            record(store, 1, &flood(&[], b"x"));
            Err(rusqlite::Error::InvalidQuery)
        });
        assert!(result.is_err());
        assert!(
            store
                .receptions(Window::Before(9), &Filter::default())
                .unwrap()
                .0
                .is_empty()
        );
    }

    #[test]
    fn readable_text_is_not_kept() {
        let store = Store::in_memory().unwrap();
        let raw = |text| flood(&[1, 2], &encrypt_public("Sim 03", text));
        let (first, second) = (raw("one"), raw("two"));
        for (time, raw) in [(1, &first), (2, &second)] {
            let packet = Packet::decode(raw).unwrap();
            store
                .record(time, &OBSERVER, raw, &packet, Some("Sim 03"))
                .unwrap();
        }
        let kept: Vec<Vec<u8>> = store
            .db
            .prepare("SELECT raw FROM receptions")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap();
        // The header, the path and the channel, but nothing after.
        assert_eq!(kept, [&first[..5], &second[..5]]);
        let (page, _) = store
            .receptions(Window::Before(9), &Filter::default())
            .unwrap();
        // Still two packets, each with the identity it had on the air.
        let second = Packet::decode(&second).unwrap();
        assert_eq!(page.len(), 2);
        assert_eq!(page[0].packet.event, second.event);
        assert_eq!(page[0].sender.as_deref(), Some("Sim 03"));
    }

    #[test]
    fn filters_by_hop_or_sender() {
        let store = Store::in_memory().unwrap();
        record(&store, 1, &flood(&[0xA1, 0xB2], b"x"));
        record(&store, 2, &flood(&[0xB2], b"y"));
        let message = flood(&[0xC3], &encrypt_public("Sim 03", "hi"));
        let packet = Packet::decode(&message).unwrap();
        store
            .record(3, &OBSERVER, &message, &packet, Some("Sim 03"))
            .unwrap();
        let found = |hashes: &[&str], senders: &[&str]| {
            let filter = Filter {
                hashes: hashes.iter().map(|h| h.to_string()).collect(),
                senders: senders.iter().map(|s| s.to_string()).collect(),
                active: true,
                types: None,
            };
            let counts = store.activity(0, 4, 4, &filter).unwrap();
            let window = Window::Forward { from: 0, to: 4 };
            let (times, _) = times(store.receptions(window, &filter).unwrap());
            let charted: Vec<Millis> = (0..4).filter(|t| counts[*t as usize] > 0).collect();
            assert_eq!(times, charted, "the chart and the list must agree");
            times
        };
        assert_eq!(found(&["a1"], &[]), [1]);
        assert_eq!(found(&["b2"], &[]), [1, 2]);
        assert_eq!(found(&["a1"], &["Sim 03"]), [1, 3]);
        assert_eq!(found(&[], &["sim 03", "\"]; --"]), [0; 0]);
        // Asking for a node that cannot match is not the same as not asking.
        assert_eq!(found(&[], &[]), [0; 0]);
        assert_eq!(store.senders().unwrap(), ["Sim 03"]);
        store.prune(3).unwrap();
        let left: u32 = store
            .db
            .query_row("SELECT COUNT(*) FROM hops", [], |row| row.get(0))
            .unwrap();
        assert_eq!(left, 1);
    }

    #[test]
    fn filters_by_type_and_hop_together() {
        let store = Store::in_memory().unwrap();
        // The header's type: a request, then a group text, then another request.
        record(&store, 1, &[0x01, 1, 0xA1, 7]);
        record(&store, 2, &[0x15, 1, 0xA1, 7]);
        record(&store, 3, &[0x01, 1, 0xB2, 7]);
        let found = |types: Option<&[&str]>, hash: Option<&str>| {
            let filter = Filter {
                hashes: hash.iter().map(|h| h.to_string()).collect(),
                active: hash.is_some(),
                types: types.map(|names| names.iter().map(|n| n.to_string()).collect()),
                ..Filter::default()
            };
            let counts = store.activity(0, 4, 4, &filter).unwrap();
            let window = Window::Forward { from: 0, to: 4 };
            let (times, _) = times(store.receptions(window, &filter).unwrap());
            let charted: Vec<Millis> = (0..4).filter(|t| counts[*t as usize] > 0).collect();
            assert_eq!(times, charted, "the chart and the list must agree");
            times
        };
        assert_eq!(found(None, None), [1, 2, 3]);
        assert_eq!(found(Some(&["request"]), None), [1, 3]);
        assert_eq!(found(Some(&["request"]), Some("a1")), [1]);
        assert_eq!(found(Some(&["request", "group-text"]), Some("a1")), [1, 2]);
        // Every type turned off is not the same as no choice.
        assert_eq!(found(Some(&[]), None), [0; 0]);
    }
}
