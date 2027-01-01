# 04 Decoder

Status: not started. Needs no hardware.

Turn the raw bytes of one packet into a typed value. Pure functions, no I/O.

- Header: route type, payload type, version; optional transport codes.
- Path: 1, 2 or 3-byte hashes. Reject the reserved size and any length past the
  limits in MeshCore's `MeshCore.h`.
- Advert: public key, timestamp, role, name, position. Check the Ed25519
  signature, and drop the advert if it fails: an advert is the only thing that
  can place a node on the map.
- Trace: the route is in the payload, and the header path holds signal readings.
- Every other type: just the type and path. Nothing is decrypted.
- Packet identity: the hash MeshCore itself uses (`calculatePacketHash`), so the
  same packet heard by two observers counts once.

What a path means depends on the route type, and the type system should say so:

- Flood: hops already taken, up to where the packet was heard.
- Direct: hops still ahead. Each repeater removes itself before forwarding.
- Trace: the whole route.

Done when:

- Hand-built packets from the spec decode correctly, and truncated, oversized
  and random input returns an error and never panics.
- A local comparison with CoreScope's decoder over the recorded packets in its
  test data agrees on type, path and advert fields, or each difference is
  explained. That data is GPL, so it stays out of this repo.
