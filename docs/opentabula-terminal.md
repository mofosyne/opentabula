# OpenTabula as an OpenDisplay terminal (planned)

The goal: keep OpenTabula on the board, and let an OpenDisplay sender push pictures to it over
Wi-Fi, through an OpenDisplay app written in Lua. To run OpenDisplay's own firmware instead, see
[opendisplay-firmware.md](opendisplay-firmware.md).

**Status: not built.** There is no OpenDisplay app and no way to write one yet. This page says what
is planned and what works today. Nothing here was tried on the board.

## The plan

From [board-todo.md](board-todo.md), "Sockets" (needs the board):

- A TCP client and server for the Lua host, as one module for several users.
- On top of it, an **OpenDisplay LAN receiver** in Lua: TCP port 2446, mDNS `_opendisplay._tcp`,
  frames of a 2-byte little-endian length plus the BLE command blob. An image push is `0x0070`,
  then `0x0071` chunks, then `0x0072`, and it waits for `0x0073`. A 1-bit 800 x 480 frame is 48,000
  bytes, MSB first, 1 = white.
- The frame decoder and command state machine can be tested on a computer, in `rust/core`.
- Encryption (AES-128 session) comes later.
- The spec is at <https://opendisplay.org/protocol/standard.html>. The header
  `opendisplay_protocol.h` wins over the web pages, which disagree on chunk size and timeouts.

## What it would not do

Home Assistant's official OpenDisplay integration is Bluetooth only, as far as seen
([CONTEXT.md](CONTEXT.md)). So even with the LAN receiver, Home Assistant's
`opendisplay.upload_image` would not reach OpenTabula. The senders would be other programs that
speak OpenDisplay's LAN protocol. This needs checking before anyone builds it for Home Assistant's
sake.

## What works today instead

OpenTabula takes **data**, not pictures, and the device draws it with Lua widgets.

1. **The device asks Home Assistant.** `layouts/sources/homeassistant.lua` reads up to four
   entities by REST with a token, and the `readings` widget shows them. It works on battery. See
   [layouts/README.md](../layouts/README.md). Not yet tried against a real Home Assistant.
2. **Home Assistant pushes data.** `POST /data/<source>` with a key in `X-Key` replaces values in a
   push source's data set (sample: `layouts/sources/stock-push.lua`). Tried on the board
   (2026-12-03, [app-contract.md](app-contract.md)). It needs **server mode**: allowed by holding the
   top button, on mains power only, and the device then does not deep sleep. Make the key on the
   USB console with `key ID`.

```bash
curl -H "X-Key: KEY" -d '{"items":[{"name":"Toner","count":1}],"low":["Toner"]}' \
  http://opentabula.local/data/stock
```

Pages are unencrypted and open to your local network; do not expose the device to the internet.
Picture upload is not built (`image/1` is listed as "Later" in the app contract).
