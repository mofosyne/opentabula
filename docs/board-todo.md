# For a session with the board

A note from sessions without the board (cloud, no Xtensa toolchain) to a session on the owner's
machine with the board on `/dev/ttyACM0`. Everything below was written without the board: CI
compiles the firmware, nobody has run it. Build and flash with `rust/firmware/flash.sh`. Say in the
commit what was tried on the device and what was not. When something works, move it out of this
file and fix the "not compiled or tried" notes in `docs/app-contract.md` and `docs/plan.md`.

## Try on the device (written, not tried)

1. **Admin password and approvals.** `password SET` on the USB console, then `POST /settings/...`
   with `X-Code: PASSWORD` from a laptop on the same Wi-Fi. Check the lockout (5 free tries, then
   30 s, doubling to an hour) and that a restart keeps it (NVS key `adm`). Check `X-Approve: 1`
   answers only the question the request itself causes (a scene change on mains power), never one
   already waiting. Check the PBKDF2 time (1000 rounds) is not noticeable.
2. **Secret settings.** `secret work url https://...` and `secret home token abc` over USB. Check
   `~secrets` survives reboot, the value is in no response, log or `/scene.json`, only that source's
   fetch run sees it, and a `secret_site` approves its host while a `secret_text` does not.
3. **Private sources.** With the `ics` source and a `"private": true` source on screen, the screen
   and data routes need the device code; with none shown they do not (`private_data()`).
4. **`ical.parse` and the `ics` source.** Run `layouts/sources/ics.lua` on the device with a real
   calendar address (never commit it). Compare with the built-in calendar connector. Then decide
   whether to retire the Rust calendar connector in favour of the source.
5. **ROMFS packages.** `opentabula-emu package build --romfs` and install on the device. The format
   is our extension (`docs/romfs-extension.md`), checked only against our own reader. If real
   MicroPython `mpremote romfs` can read it, say so in the upstream draft; then decide whether ROMFS
   becomes the default (ZIP is now).
6. **Home Assistant source.** Needs a real instance behind `https://` with no port. Check the REST
   answer matches `tests/fixtures/homeassistant/` and the token never shows.
7. **JSON Feed and ntfy** sources against real servers; note any header or size problem.

## Build next (needs the board)

1. **Sockets.** A TCP client and server for the Lua host, one module for several users:
   - **OpenDisplay LAN receiver and sender** (`docs/` has no spec copy; read
     <https://opendisplay.org/protocol/standard.html>): TCP port 2446, mDNS `_opendisplay._tcp`,
     frames of a 2-byte little-endian length plus the BLE command blob; image push `0x0070`,
     `0x0071` chunks, `0x0072`, wait for `0x0073`; a 1-bit 800 x 480 frame is 48,000 bytes, MSB
     first, 1 = white. The header `opendisplay_protocol.h` wins over the web pages, which disagree
     on chunk size and timeouts; read it first. The frame decoder and command state machine can be
     host-tested in `rust/core`. Optional AES-128 session encryption comes later.
   - **MQTT** client for a source.
2. **HTTPS serving** from the device (see `docs/plan.md`): measure the RAM and time on the board
   before deciding. It would let the password and secrets travel encrypted.
3. **Settings page forms** for secrets and the admin password. Today only the USB console and the
   website's helper page set them.
4. **Allow plain `http://` and ports for the local network?** Home Assistant on the LAN needs it.
   This is a privacy decision for the owner, not a technical one: ask before changing
   `check_url` in `rust/script/src/fetch.rs`.
5. **CalDAV** needs `PROPFIND` and `REPORT` in `http`.

## Rules that still hold

Privacy first (calendar data never reaches code that can use the network), Lua first, no new
downloads without the owner's approval, the C++ firmware is frozen, work on a branch.
