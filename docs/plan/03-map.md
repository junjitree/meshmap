# 03 Map

Status: in progress. CoreScope v3.22.0 runs under Docker from
`corescope/compose.yml`, healthy, palette applied, tiles drawing. Connected to
the broker and subscribed. Left: the public proxy.

- CoreScope from its published image, reading the broker with the read-only
  login; optional extra `mqttSources` for a regional community feed.
- `theme.json`: neutral charcoal surfaces, green accent, amber and red, set in
  Instrument Sans; role and packet-type colors are equally bright hues, so no
  type stands out over another.
- Map defaults centered on the city; regions for the local IATA code.
- `locationPrivacy` on if the map is public.
- Tiles come from OpenFreeMap, which needs no key. CARTO would need one, and
  serves watermarked tiles with a 200 status without it.
- Runs on a home server (the small public VPS lacks the memory), in its own
  container with a hard memory cap (about 2 GB, packet store about 512 MB) so it
  can never starve the other services on that host. The VPS's reverse proxy
  terminates TLS for the public hostname and forwards to it over a private
  network. If home is offline the map is too, but so is the observer, so nothing
  is lost.
- `/#/live?embed=1` for a nav-free full-screen view.
- Styling beyond `theme.json` is a layer on the pinned image:
  `corescope/custom/` (fonts, CSS, palette, map style) and `corescope/patches/`.
  After a version bump, rebuild and look at the live page.
