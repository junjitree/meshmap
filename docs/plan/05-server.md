# 05 Server

Status: built and working with simulated packets. Left to do: a container and
deployment, the checks at the end of this page, and a limit on open live
streams.

One program, built like a small Axum service with a bundled SQLite.

- Subscribes to `meshcore/#` with its own read-only login, and reconnects by
  itself.
- Stores nodes (key, name, role, position, last heard) and packets (identity,
  time, type, path, observers), and deletes packets past the retention period.
- Resolves path hashes to nodes:
  - exactly one known repeater or room server matches: that node;
  - none matches: unknown hop;
  - several match: ambiguous hop, listing the candidates, never a guess.
- Resolution happens on read, not on write, so a later advert can fill in an
  older packet's gaps.
- Serves the page, a live stream of new packets (server-sent events), nodes, the
  packets in a time range, and packet counts per time slot for the rewind bar.
- Limits every query range and result size. Names and every other value from the
  air are untrusted: length-capped, stripped of control characters, and never
  written into the page as HTML.

Dependencies: `axum`, `tokio`, `serde`, `serde_json`, `toml`, `rusqlite`,
`rumqttc` (MQTT), `ed25519-dalek` (advert signatures), `tokio-stream` (the live
stream).

Done when a simulated mesh shows up correctly through the API, including two
repeaters sharing a hash, a broker restart and a duplicate packet.
