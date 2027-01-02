# 06 Page

Status: first version built, waiting for the look to be approved.

One page of plain HTML, CSS and JavaScript with no build step, matching the
approved design and the charcoal look already in `corescope/`.

- MapLibre GL with the existing `map-style.json`, served from this project.
- A canvas over the map for lines, moving dots and rings.
- Lines and node colors follow CoreScope's rules: solid for a path, gray dashes
  through a hop that cannot be identified, faint dashes for the part of a trace
  not reached yet. The packet list names each gap.
- A dot takes longer over a longer hop, so that branches of a flood arrive one by
  one.
- Lines stop at the last repeater, never at an observer.
- Dots: shape and color by role, faded when not heard for long.
- A filter by node or by name on messages, for the map, the list and the traffic
  chart alike. A hop that could be several repeaters matches none of them.
- Public channel messages name their sender, for the people in `read_senders`
  only. The name is shown in quotes, as nothing proves it. The text is never
  stored or shown.
- The packet list and key are a card over the map that slides away. The map is
  drawn behind it at full size, so hiding it moves nothing.
- Switches below the filter: groups of packet types, which count everywhere like
  the filter, and kinds of nodes, which only change what the map draws.
- Sound, off until turned on: a piano note per hop, each higher than the last, in
  a random octave for each packet, none below middle C. Branches at the same hop
  play a chord.
- Each packet in the list can be played again, alone on the map: every copy in
  the order it was heard, with long waits shortened. Other packets and
  nodes are hidden meanwhile, and a card on the map says so.
- Rewind bar with a traffic chart. Live and replayed packets use the same
  drawing code.
- Works at phone width, and with reduced motion shows routes without animation.

Done when it is checked in a real browser at desktop and phone width with
simulated traffic, and the look is approved.
