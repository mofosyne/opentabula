# OpenTabula firmware (Rust)

Phase 1 of [../../docs/plan.md](../../docs/plan.md), in progress. The C++
firmware in [../../firmware](../../firmware) is frozen, and stays the complete
one until this one matches it.

**Works on the board (2026-12-01):**
- Joins the saved Wi-Fi, gets network time and fetches the Open-Meteo forecast.
- Draws `firmware/scripts/weather.lua` through the Lua host in
  [../script](../script) (about 66 ms, 56 KB).
- Refreshes the panel only when the picture changes. It retries after 2
  minutes, updates every 30, and marks the screen out of date after 2 hours
  without an update.
- Serves the same web page and API as the C++ firmware, from the route table
  in `rust/core/src/webapi.rs`. The page is `firmware/web/index.html`.
- Settings page with a one-time access code; changes from the web need it.
- The device's own access point. It closes after 10 minutes unused, and the
  device then rejoins its network.
- The USB console, with the C++ firmware's commands: `status`, `wifi`,
  `location`, `calendar`, `fetch`, `redraw`, `settings`, `ap`, `forget`.
- Its own mDNS, written in `rust/core/src/mdns.rs` because ESP-IDF 5.5 no
  longer ships the `mdns` component:
  - Answers to `opentabula-XXXX.local` (the end of its hardware address) and
    `opentabula.local`. With several devices, use the first: any of them may
    answer the second.
  - Advertises its web page as `_http._tcp` and `_opentabula._tcp`, with the
    place and firmware version as notes.
  - Looks for other OpenTabula devices every minute; `/devices.json` and the
    web page list them, and one drops off 3 minutes after it was last heard.
  - Not done: checking a name is free first, goodbye packets, known-answer
    suppression.

**Buttons:**
- Middle: open or close the settings page. Hold it: access point.
- Top, on the settings page: access point.
- Top or bottom, otherwise: refresh, at most once a minute.

**Tried on the board:**
- Console `status`, `settings`, `ap`.
- Closing the access point, and rejoining afterwards.
- The web page, status and API.
- Refusals: changes with the settings page closed (403) or a wrong code (401).
- The web copy of the settings page, with the code hidden.
- mDNS: both names resolve and answer `ping` from Linux (Avahi);
  `avahi-browse` lists both services; a second device faked with
  `avahi-publish` appears in `/devices.json` and on the web page. Opening and
  closing the access point moves the responder there and back, without the
  crash the C++ firmware's mDNS had.

**Not yet tried:**
- A change with the right code.
- Joining the access point from a phone.
- Changing Wi-Fi from the web.
- The buttons.

**Not yet:**
- Fetching the calendar. The address can be set and is kept private, but
  nothing fetches it yet.
- QR codes. ESP-IDF 5.5 no longer ships the `qrcode` component, so the pages
  leave them out.
- Battery reading.
- Deep sleep.

Settings use the C++ firmware's keys and formats, so switching between the two
firmwares keeps them.

## Build and flash

Needs the setup in [../../rust-trial](../../rust-trial/README.md) (Rust for
Xtensa, PlatformIO's ESP-IDF). Only the application is written, so the
bootloader, partition table and saved settings stay.

```bash
. ../../rust-trial/env.sh && cargo build --release
esptool.py --chip esp32s3 elf2image --flash_mode dio --flash_freq 80m --flash_size 16MB -o target/opentabula.bin target/xtensa-esp32s3-espidf/release/opentabula
esptool.py --chip esp32s3 --port /dev/ttyACM0 write_flash 0x10000 target/opentabula.bin
```

Back to the C++ firmware: `pio run -d ../../firmware -e opentabula -t upload`.

The layout host is tested on the PC:

```bash
cd ../script && cargo +stable test
```
