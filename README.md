# meshmap

A live map of a MeshCore LoRa mesh: nodes on a map, and every packet an observer
hears animated hop by hop along the repeaters that carried it.

It is a deployment of [CoreScope](https://github.com/Kpa-clawbot/CoreScope),
restyled, fed over MQTT by one or more listen-only observers. This repo holds
only our own files: compose, config templates, theme, broker and proxy config.
CoreScope itself runs from its published image.

A smaller map of our own, in Rust, is being built to replace it. CoreScope keeps
running until the two agree on real traffic.

## Running our own map

It needs an MQTT broker that observers publish to. Copy `meshmap.example.toml`
to `meshmap.toml`, edit it, and run `cargo run --release`.

To try it without a radio, point `simulate` at a broker that accepts anyone, and
leave `login` out of the config:

```bash
cargo run --release --example simulate history meshmap.db 24
cargo run --release
cargo run --release --example simulate live 127.0.0.1:1883
```

## Privacy

Nothing in this repo identifies a person or a place below city level. Observer
positions, hostnames and credentials live only in untracked files on the host;
`scripts/render-config.sh` inserts the broker password into CoreScope's config.

## Status

Broker and map running, no observer yet. See
[docs/plan/00-index.md](docs/plan/00-index.md).

## License

MIT, for our own files. Some parts carry their own license:

- `corescope/patches/` changes CoreScope's code, so it is GPL-3.0 like
  CoreScope, which is otherwise not included here.
- `corescope/custom/fonts/` and `web/fonts/` hold Instrument Sans, under the SIL
  Open Font License.
- `web/vendor/` holds MapLibre GL JS, under the BSD 3-Clause License.
