# 06 Page

Status: first version built, waiting for the look to be approved.

One page of plain HTML, CSS and JavaScript with no build step, matching the
approved design and the charcoal look already in `corescope/`.

- MapLibre GL with the existing `map-style.json`, served from this project.
- A canvas over the map for lines, moving dots and rings.
- Lines are solid between known hops. Across an unknown or ambiguous hop the
  line is dashed, and the packet list names the gap.
- Lines stop at the last repeater, never at an observer.
- Dots: shape by role, color by last heard.
- Rewind bar with a traffic chart. Live and replayed packets use the same
  drawing code.
- Works at phone width, and with reduced motion shows routes without animation.

Done when it is checked in a real browser at desktop and phone width with
simulated traffic, and the look is approved.
