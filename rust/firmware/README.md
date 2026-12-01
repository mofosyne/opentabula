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

**Not yet tried:**
- A change with the right code.
- Joining the access point from a phone.
- Changing Wi-Fi from the web.
- The buttons.

**Not yet:**
- Fetching the calendar. The address can be set and is kept private, but
  nothing fetches it yet.
- The `.local` name and QR codes. ESP-IDF 5.5 no longer ships the `mdns` and
  `qrcode` components, so the pages leave the QR codes out. The settings page
  still prints the `.local` address, which does not answer yet.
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
