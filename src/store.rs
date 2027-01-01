//! What has been heard, in SQLite.
//!
//! Packets are kept as the raw bytes and decoded again when read, so a decoder
//! fix also corrects the history.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Result, Row, params};

use crate::advert::{Advert, Position, Role};
use crate::packet::Packet;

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
}

/// Which receptions to read.
#[derive(Debug, Clone, Copy)]
pub enum Window {
    /// Oldest first, from `from` up to but not including `to`.
    Forward { from: Millis, to: Millis },
    /// The latest ones before this time, newest first.
    Before(Millis),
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
                raw BLOB NOT NULL,
                UNIQUE (observer, raw)
            );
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

    /// Saves one reception. `None` if this observer already reported these
    /// exact bytes, which is the broker delivering it twice.
    pub fn record(
        &self,
        time: Millis,
        observer: &PublicKey,
        raw: &[u8],
        packet: &Packet,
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
            "INSERT OR IGNORE INTO receptions (time, observer, event, raw)
             VALUES (?1, ?2, ?3, ?4)",
            params![time, observer, packet.event.0, raw],
        )?;
        Ok((added > 0).then(|| Reception {
            id: self.db.last_insert_rowid(),
            time,
            observer,
            packet: packet.clone(),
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
    pub fn receptions(&self, window: Window) -> Result<(Vec<Reception>, bool)> {
        let (from, to, order) = match window {
            Window::Forward { from, to } => (from, to, "ASC"),
            Window::Before(to) => (Millis::MIN, to, "DESC"),
        };
        let mut query = self.db.prepare_cached(&format!(
            "SELECT id, time, observer, raw FROM receptions
             WHERE time >= ?1 AND time < ?2
             ORDER BY time {order}, id {order} LIMIT {PAGE_SIZE} + 1"
        ))?;
        let mut rows = query.query([from, to])?;
        let mut page = Vec::new();
        for _ in 0..PAGE_SIZE {
            let Some(row) = rows.next()? else {
                return Ok((page, false));
            };
            let raw: Vec<u8> = row.get(3)?;
            // These bytes decoded once, but a later decoder may be stricter.
            if let Ok(packet) = Packet::decode(&raw) {
                page.push(Reception {
                    id: row.get(0)?,
                    time: row.get(1)?,
                    observer: row.get(2)?,
                    packet,
                });
            }
        }
        Ok((page, rows.next()?.is_some()))
    }

    /// How many different packets were heard in each of `slots` equal parts of
    /// the time from `from` to `to`.
    pub fn activity(&self, from: Millis, to: Millis, slots: u16) -> Result<Vec<u32>> {
        let mut counts = vec![0; usize::from(slots)];
        let span = (to - from).max(1);
        let mut query = self.db.prepare_cached(
            "SELECT (time - ?1) * ?4 / ?3, COUNT(DISTINCT event) FROM receptions
             WHERE time >= ?1 AND time < ?2 GROUP BY 1",
        )?;
        let mut rows = query.query(params![from, to, span, slots])?;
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

    const OBSERVER: PublicKey = [0xAB; 32];

    fn flood(path: &[u8], payload: &[u8]) -> Vec<u8> {
        [&[0x15, path.len() as u8], path, payload].concat()
    }

    fn record(store: &Store, time: Millis, raw: &[u8]) -> Option<Reception> {
        let packet = Packet::decode(raw).unwrap();
        store.record(time, &OBSERVER, raw, &packet).unwrap()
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
        assert!(store.record(40, &[1; 32], &raw, &packet).unwrap().is_some());
        let window = Window::Before(100);
        assert_eq!(
            times(store.receptions(window).unwrap()),
            (vec![40, 30, 10], false)
        );
        // Three receptions of one packet.
        assert_eq!(store.activity(0, 100, 2).unwrap(), [1, 0]);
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
        let (page, more) = times(store.receptions(all).unwrap());
        assert_eq!((page.len(), page[0], more), (PAGE_SIZE, 0, true));
        let exact = Window::Forward {
            from: 1,
            to: last + 1,
        };
        assert!(!store.receptions(exact).unwrap().1);
        let some = Window::Forward { from: 3, to: 6 };
        assert_eq!(times(store.receptions(some).unwrap()).0, [3, 4, 5]);
    }

    #[test]
    fn activity_slots() {
        let store = Store::in_memory().unwrap();
        for (n, time) in [0, 9, 10, 29, 30].into_iter().enumerate() {
            record(&store, time, &flood(&[], &[n as u8]));
        }
        assert_eq!(store.activity(0, 30, 3).unwrap(), [2, 1, 1]);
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
        assert_eq!(times(store.receptions(window).unwrap()).0, [20]);
    }

    #[test]
    fn failed_batch_leaves_nothing() {
        let mut store = Store::in_memory().unwrap();
        let result: Result<()> = store.batch(|store| {
            record(store, 1, &flood(&[], b"x"));
            Err(rusqlite::Error::InvalidQuery)
        });
        assert!(result.is_err());
        assert!(store.receptions(Window::Before(9)).unwrap().0.is_empty());
    }
}
