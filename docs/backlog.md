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
- How far `theme.json` goes toward the design (fonts especially) before any CSS
  injection is needed.

## Styling gaps in the running map

- Legend dots show CoreScope's default packet colors when `/#/live` is opened
  directly: `buildLegendHtml` in its `live.js` runs before `customize-v2.js`
  applies `typeColors`. The CSS variables are right. Seen on v3.22.0; fix
  upstream or work around at the proxy.
- Barlow is named in `theme.json` but not loaded, so text falls back to the
  system font. Needs the font files served plus an `@font-face` rule.
- OpenFreeMap Dark is neutral gray, not the slate blue of the design. Try
  `openfreemap-fiord`, or a custom style.
- Hop rings, per-event colors and line fade are CoreScope's own. Not yet
  compared with the design, because no packets have arrived.

## Surprises that are not bugs

- On the first start with an empty data directory the server exits once with "no
  such table: transmissions": it opens the database before the ingestor has
  created it. Supervisor restarts it and it stays up.
