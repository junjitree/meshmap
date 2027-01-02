# Backlog

## Parked

- Sound: a soft tone per hop, timbre by packet type, behind a "turn on sound"
  button (browsers block audio until a click). CoreScope's Live page already has
  an audio mode; check whether its sounds can be restyled before building
  anything.
- Timeline and rewind: CoreScope's replay bar covers it; only its look needs
  theming.

## Open questions

- Whether CoreScope draws nodes without a position at all, or only lists them.
  Expected: listed, not drawn, with their packets starting at the first repeater
  in the path. Not verified against its code.

## Styling

- Upstream candidates, so the patch can shrink: the hop ring ignoring the
  color-by-hash setting, the fixed blue of the timeline bars, and the live
  legend drawing its dots before `customize-v2.js` applies `typeColors`
  (`custom.css` works around that one).
- Node dots are colored by role. The design colored them by how recently they
  were heard; CoreScope has no setting for that.
- The styling was checked with simulated packets only, in headless Chromium at
  desktop and phone widths. Look again once an observer is feeding real traffic.

## Surprises that are not bugs

- On the first start with an empty data directory the server exits once with "no
  such table: transmissions": it opens the database before the ingestor has
  created it. Supervisor restarts it and it stays up.
- An overheard direct packet shows only the hops still ahead of it. Each
  repeater drops its own hash from the path before sending the packet on
  (`removeSelfFromPath` in MeshCore's `Mesh.cpp`). Floods are the opposite: they
  collect hashes, so they show every hop up to where they were heard. Traces
  carry their whole route in the payload.

## Our own map

- In a replay, which nodes are faded and the "nodes this hour" count still describe now,
  not the time on screen. Only the latest time each node was heard is stored;
  doing better means working it out from the stored packets.

- Before the map goes public: a way to leave out nodes whose owners ask, and a
  decision on rounding positions of nodes that are not on the public MeshCore
  map. Filtering by a companion also shows the repeaters near its owner.
- Reading sender names has only been tested on messages encrypted by our own
  code. Check it against a real one: send an advert and a Public message from
  our own companion, with only its name in `read_senders`.
- A message's line starts at the first repeater, even when its sender has a node
  on the map: the name on it proves nothing.

## Considered and declined

- Porting CoreScope to Rust. A port carries over the features nobody asked for
  and stays GPL-3.0. Phases 04 to 07 write a small map of our own instead.
