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
