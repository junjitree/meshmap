# 03 Map

Status: in progress. CoreScope v3.22.0 runs under Docker from
`corescope/compose.yml`, healthy, palette applied, tiles drawing. Left: the real
broker password (`corescope/mqtt-password`, then `scripts/render-config.sh` and
`docker compose restart`), then the public proxy.

- CoreScope from its published image, reading the broker with the read-only
  login; optional extra `mqttSources` for a regional community feed.
- `theme.json`: dark slate-blue palette, Barlow and Barlow Semi Condensed,
  yellow-to-red "last heard" colors; role colors and packet-type colors in the
  same palette.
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
- Fonts: CoreScope's `font` key sets the stack; loading the webfont may need a
  small CSS injection at the proxy.
