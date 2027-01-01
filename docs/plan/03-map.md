# 03 Map

Status: not started.

- CoreScope from its published image, reading the broker with the read-only
  login; optional extra `mqttSources` for a regional community feed.
- `theme.json`: dark slate-blue palette, Barlow and Barlow Semi Condensed,
  yellow-to-red "last heard" colors; role colors and packet-type colors in the
  same palette.
- Map defaults centered on the city; regions for the local IATA code.
- `locationPrivacy` on if the map is public.
- CARTO basemap key from `.env`; verify tiles by looking at one, since a missing
  key serves watermarked tiles with a 200 status.
- Runs on a home server (the small public VPS lacks the memory), in its own
  container with a hard memory cap (about 2 GB, packet store about 512 MB) so it
  can never starve the other services on that host. The VPS's reverse proxy
  terminates TLS for the public hostname and forwards to it over a private
  network. If home is offline the map is too, but so is the observer, so nothing
  is lost.
- `/#/live?embed=1` for a nav-free full-screen view.
- Fonts: CoreScope's `font` key sets the stack; loading the webfont may need a
  small CSS injection at the proxy.
