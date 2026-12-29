# OpenTabula firmware (Rust)

Phase 1 of [../../docs/plan.md](../../docs/plan.md), in progress. The C++
firmware in [../../firmware](../../firmware) is frozen, and stays the complete
one until this one matches it.

**Works on the board (2026-12-01):**
- Joins the saved Wi-Fi, gets network time and fetches the Open-Meteo forecast.
- Draws the saved scene (the built-in Weather scene when none is saved) through the Lua host in
  [../script](../script) (about 66 ms, 56 KB).
- Refreshes the panel only when the picture changes. It retries after 2
  minutes, updates every 30, and marks the screen out of date after 2 hours
  without an update.
- Serves the same web page and API as the C++ firmware, from the route table
  in `rust/core/src/webapi.rs`. The page is `firmware/web/index.html`.
- Settings page with a one-time access code; changes from the web need it.
- The device's own access point. It closes after 10 minutes unused, and the
  device then rejoins its network.
- The USB console, with the C++ firmware's commands (`status`, `wifi`,
  `location`, `calendar`, `fetch`, `redraw`, `settings`, `ap`, `forget`) and
  `name`.
- QR codes on the settings and access point pages, from the encoder in
  `rust/core/src/qr.rs` (ESP-IDF 5.5 no longer ships its `qrcode` component).
- Battery voltage and a rough percentage on the settings page, in
  `status.json` and for layouts.
- The forecast is a Lua source like any other (`layouts/sources/open-meteo.lua`, at the
  device's location unless it is given its own). The device takes its time zone from the
  forecast's data (any saved scene's), and keeps the last one across sleep.
- The calendar: fetched once a forecast has given the time zone, into
  the private `cal` slot, read in pieces up to 8 MB. The address is never
  logged or shown; with one set, the screen and slots need the access code.
  No layout draws the calendar yet (phase 3).
- A chosen name (settings page form, `name` on the console): the device also
  answers to `NAME.local`, after checking that nothing else on the network
  does; `status.json` gives `name_state`.
- Scenes: every widget, library and scene in `layouts/` is built in
  (build.rs). The editor at `/editor` (the emulator's page) places widgets on
  the grid, previews them drawn on the device, and saves with the code; or
  `scene home` on the USB console. With no scene, the full-screen
  `weather.lua`. Tried: the home scene drawn in about 320 ms, kept across a
  restart; saving refused without the code.
- Sources in scenes: the built-in `feed` and `inventory` sources fetch on their
  own schedule (the shared scheduler in `rust/core/src/schedule.rs`), with
  failures retried sooner and then backed off, and their data kept in flash. A
  source reaches only its manifest's hosts and the addresses of its `site`
  settings that you approved; a new one waits until you hold the top button
  (console: `scene approve|deny`, `hosts`, `hosts forget`). Page apps and
  pushes are not on the device yet.
- The forecast kept in flash ([Flash layout](#flash-layout)): after a restart
  without Wi-Fi the screen shows it, marked out of date unless the clock says
  it is under 2 hours old.
- Its own mDNS, written in `rust/core/src/mdns.rs` because ESP-IDF 5.5 no
  longer ships the `mdns` component:
  - Answers to `opentabula-XXXX.local` (the end of its hardware address) and
    `opentabula.local`. With several devices, use the first: any of them may
    answer the second.
  - Advertises its web page as `_http._tcp` and `_opentabula._tcp`, with the
    place and firmware version as notes.
  - Looks for other OpenTabula devices every minute; `/devices.json` and the
    web page list them, and one drops off 3 minutes after it was last heard.
  - Checks a chosen name is free first; the device's own names are not
    checked. Not done: goodbye packets, known-answer suppression.

**Buttons:**
- Middle: open or close the settings page. Hold it: access point.
- Top, on the settings page: access point.
- Top or bottom, otherwise: the saved scene before or after. With only one scene: refresh, at
  most once a minute.

## Scenes and schedule

Up to 4 scenes are kept, made in the editor (`/editor`). The Schedule tab of the web page sets
up to 8 rules of days, time and scene; the console takes `schedule 12345 07:00 2; 1234567 09:00 1`
(days 1 Monday to 7 Sunday) or `schedule off`. A scene stays until the next rule, and a button
press holds until then. A rule that falls in the quiet hours is carried out when they end.

**Tried on the board:**
- Sources: a scene with the feed source waited for the top button, applied,
  asked github.com for a feed and got HTTP 404 (a private repository): reported
  as such, nothing stored, retried later. Then the sample feed on the project's
  site (`site/feeds/sample.xml`): approved with the top button, fetched in about
  1 s over HTTPS, headlines and latest item drawn; after a restart the kept feed
  was drawn with no new request; a forced second fetch got HTTP 304 (the feed
  source sends the ETag) in 0.8 s, with nothing downloaded or redrawn.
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
- Changing Wi-Fi from the web.
- The buttons.

**Also tried on the board (2026-12-01):**
- The access point from a phone: the owner reports joining it and opening the
  page (2026-12-02, with captive DNS; the first try without it failed). The
  device's log of that visit was not seen.
- The new partition table: settings carried over from the C++ firmware.
- The forecast kept and drawn again offline (a build made with
  `OT_TEST_OFFLINE=1`, which never goes online).
- Battery: 4.15 V on USB power.
- A chosen name resolved from Linux; a name another machine had claimed
  (`avahi-publish -a`) refused as in use.
- The calendar: a public holiday calendar fetched and parsed in about 7 s; an
  unreachable address recorded as an error, with the screen still drawn; the
  slots needed the code while a calendar was set.
- QR codes: drawn in the emulator (`opentabula-emu render ... --settings`) and
  decoded there with OpenCV. Not yet scanned from the panel with a phone.

- Packages (phase 4): added by address from the console (`package add URL`,
  `package update ID`, `package remove ID`, `package`) or the web route with the
  code. The panel shows what a package asks for and nothing is kept until the
  top button is held. Kept in the `packages` partition (16 raw slots, 250 KB
  each, header written last), checked against its approved hash at every start,
  usable in scenes as `package:ID/widget` and `package:ID/source`.
  Tried: the sample (`site/packages/hello.zip`): downloaded, approval screen,
  held top button, kept, came back after a restart with the hash checked,
  `pkg:hello` in the editor's list, drawn in a scene (a lapsed first question
  stored nothing); `update` with nothing newer refused; `remove` left the
  scene's box with an error and the other widgets drawing. A download that gave
  HTTP 404 stored nothing.

- Page apps and pushes (reviewed and merged 2026-12-03): server mode is off until the top
  button is held; `/apps/...` and `POST /data/ID` (with a key from the console's `key ID`)
  answer only while it is on and the battery reading says mains (4.10 V or more).
  Tried on the board with the sample bookings page app and stock push source: see the
  contract's "As built on the device".
- `button top|middle|bottom [hold]` on the USB console presses a button as if by hand
  (not over the network, by design).

- Deep sleep on battery, with quiet hours and low and empty battery screens: see
  [docs/sleep.md](../../docs/sleep.md). Console: `sleep [auto|always|never]`,
  `sleep test CYCLES [SECONDS]`, `quiet [HH:MM-HH:MM|off]`, `battery [test VOLTS|off]`.
  **Not yet tried on the battery alone.**

- Sensor log (battery, chip temperature, optional room sensor at J4) and fetching only what the
  screen shows: [docs/sensors.md](../../docs/sensors.md). Console: `sensors [log|every MINUTES|off]`,
  `room [on|off]`, `calendar every [MINUTES]`. Tried on the board on USB power; **not on the battery,
  and with no room sensor.**

- Package editor at `/code`: write, preview, download and install a package: a widget, a
  fetching source or both (sources not tried on the board)
  ([docs/app-contract.md](../../docs/app-contract.md), "Writing a package on the device").
  Tried on the board on USB power by script, not yet in a browser against it. About 42 KB more
  image.

**Not yet:**
- Turning server mode and page apps on (phase 6b).

Settings use the C++ firmware's keys and formats, so switching between the two
firmwares keeps them.

## Build and flash

Needs the setup in [rust/esp](../esp/README.md) (Rust for
Xtensa, PlatformIO's ESP-IDF).

```bash
./flash.sh erase  # once, coming from the C++ firmware or a build before 2026-12-29: erases everything, then writes it all
./flash.sh full   # after a change to the bootloader: bootloader, partition table, app; settings stay
./flash.sh        # after that: the app only; settings and kept data stay
```

`./build.sh` builds without flashing. Do not use plain `cargo build`: it does not
notice changes in our C files (the Lua host) and links old C code, which crashed
the board on 2026-12-02.

Back to the C++ firmware: `pio run -d ../../firmware -e opentabula -t upload`.
That writes its own partition table; settings and kept data are lost.

## Size

What the image is made of, by part, library and piece (CI prints the same after each build):

```bash
find target -name '*.map' -size +1M      # after ./build.sh
../../tools/firmware-size.py MAP
```

The web pages are gzipped by `build.rs` and sent so: the browser unpacks them (`curl` needs `--compressed`).

## Flash layout

`partitions.csv`, 16 MB (the C++ firmware's table used only 8 MB):

| Partition | Size | Holds |
|---|---|---|
| `otadata`, `app0`, `app1` | 5 MB each app | Two app slots, for over-the-air updates |
| `nvs` | 64 KB | Settings and the saved scenes |
| `oem` | 896 KB | An OEM setup, which a reset leaves in place and can start from (`oem.rs`) |
| `keep` | 1 MB | Kept data sets (NVS): survives power cuts mid-write, spreads wear, one key per data set, written only when it changes |
| `packages` | 4 MB | Packages, in 16 fixed places (`pkgstore.rs`; no file system): checked against their hash when loaded |

Until 2026-12-29 the app slots were 4 MB, settings 20 KB at `0x9000` and packages 6.9 MB. A device updated
only over Wi-Fi still has that table; the firmware runs on both, so keep the image under 4 MB.

The table is built by `flash.sh` with ESP-IDF's `gen_esp32part.py`, not by the
Rust build: the firmware reads it from flash.

The layout host is tested on the PC:

```bash
cd ../script && cargo +stable test
```
