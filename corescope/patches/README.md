# Patches to CoreScope

`meshmap.patch` changes CoreScope's own files, so unlike the rest of this repo
it is under CoreScope's license, GPL-3.0. It applies to the version pinned in
`../Dockerfile`, and the image build fails if it no longer fits.

- `index.html`: load `custom/custom.css` and `custom/custom.js`.
- `live.js`: draw the ring at each hop in the packet's own color, matching its
  line, when packets are colored by hash.
- `live.js`: draw the timeline's traffic bars in the theme's accent color
  instead of a fixed blue.
