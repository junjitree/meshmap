# Plan

- [01 Broker](01-broker.md): Mosquitto with separate publish and read logins.
- [02 Observer](02-observer.md): a listen-only observer publishing to the
  broker.
- [03 Map](03-map.md): CoreScope against the broker, restyled, behind a proxy.
- [04 Decoder](04-decoder.md): raw packet bytes to typed packets, in Rust.
- [05 Server](05-server.md): broker to database to live feed.
- [06 Page](06-page.md): the map, packet list, legend and rewind bar.
- [07 Switch](07-switch.md): run beside CoreScope, compare, then replace it.

## Our own map (04 to 07)

CoreScope does far more than this project needs, and matching the design means
patching it. Phases 04 to 07 replace it with one small Rust program serving one
page. CoreScope keeps running until 07 is done.

It is written from MeshCore's own docs and source (MIT), not ported from
CoreScope (GPL-3.0), so it can stay MIT. CoreScope is used only as a second
opinion to compare results with.

**In version one:** live map with per-packet colors, hop rings and fading lines;
node dots by role shape and last-heard color; packet list; legend; rewind,
pause, speed and range; phone layout; optional color by packet type.

**Left out:** message text and channel decryption, node detail pages, statistics
pages, user accounts, in-page theme editor, sound, heat layer, light theme. Each
needs a reason to come back.

**The rule that matters most:** never draw a route we are not sure of. A hop
that matches no repeater, or more than one, is shown as a gap.
