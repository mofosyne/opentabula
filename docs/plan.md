# Plan

**Status: proposal, 2026-12-01.** Builds on the principles and architecture in
[CONTEXT.md](CONTEXT.md) (sections 1 and 5). Phases are in order; each ends with something working on
the board. Sizes and times are estimates.

## Direction

- **Firmware in Rust**, using `rust/core` (already ported and tested). The C++
  firmware stays the working device until the Rust one matches it, but is frozen
  (2026-12-01): new host features go into `rust/script` and the Rust firmware
  only; the C++ one gets fixes, not features.
- **Lua 5.4 only on the device**: fresh state per run, memory and instruction
  limits (tested), strict globals, scripts loaded in chunks.
- **Protocols in Lua by default**, as packages loaded by URL and hash and
  approved on the device.
- **Built-in modules in Rust** only for very common standards that would cost
  too much in Lua, and for what the host must own (secrets, private data, the
  device). Each is a build-time switch, so the core stays lean.
- **Widgets**: a scene is a layout of widgets on a grid; a widget is a package plus
  its settings.
- **Privacy split** kept: networked runs never see what draw runs read.
- **Data sovereignty without a server**: a page app lets a plugged-in device hold
  its own everyday data (a sticky note, a room's bookings) on the premises; one
  page app per device, export and import as the only backup, a read-only local
  feed for overview displays (app contract, draft 10, decisions 12 to 14).
- **Not now**: WebAssembly, server apps on their own ports, Bluetooth.

## Where a protocol goes

**Lua by default.** A protocol becomes a Rust module only if:

1. it is a **very common standard and too heavy for Lua**: measured too slow or
   too big on the board, or plainly so (JSON, XML tokenising, iCal repeat rules
   over large calendars, QR, image decoding); or
2. **the host must own it**: a secret (the calendar address), the device itself
   (time, fonts for text fitting), or private data that must not meet the network.

Everything else, including feed formats and every service's JSON, is a Lua
package on top of the modules. A Lua package that turns out too slow when
measured moves to Rust. A Rust module may use a crate if it is MIT or Apache
licensed, maintained and small; each download is approved first.

## Modules

| Module | Kind | Does | When |
|---|---|---|---|
| `http` | host capability | HTTPS GET to approved hosts, size limits | Phase 4 |
| `json` | Rust | decode, encode | Phase 2 |
| `time` | Rust | dates, weekdays, formatting, time zone of the device | Phase 2 |
| `text` | Rust | wrap, fit to a box, shorten with "…" | Phase 2 |
| `qr` | Rust | QR codes | Phase 2 |
| `ical` | Rust connector, and `ical/1` for Lua | fills the private `cal` slot; `ical.parse` for Lua sources such as `sources/ics.lua` | Phase 3 (parser done; Lua module 2026-12-03, PC only; `secret_site` settings 2026-12-03) |
| `weather` | Rust connector | Open-Meteo into the `weather` slot | Phase 1 (done in C++) |
| `xml` | Rust, crate (e.g. `quick-xml`, to check) | streaming, no DTDs or external entities | Phase 6 |
| `feed` | Lua package over `xml` | RSS 2.0, Atom, RSS 1.0 into one item shape | Phase 6 |
| `encoding` | Rust | base64, hex | when a package needs it |
| `image` | Rust | PNG/BMP decode, scale, dither to 1 bit | later |
| `cbor` | Rust, crate | binary JSON | only if a protocol needs it |

Later candidates, none designed: MQTT, OpenDisplay, CalDAV, vCard.

## Widgets and scenes

- **Grid** (fine grid, issue #14, 2026-12-10): 20 × 20 cells of 40 × 24 pixels; a scene says
  `"grid": [40, 24]`. A scene without it counts blocks of 200 × 120 pixels (5 cells), so older
  scenes still work. A widget asks for a smallest size in `min_size` (blocks) or `min_cells`;
  full screen is 20 × 20.
- **Drawing**: one frame, drawn widget by widget. A widget sees only its own
  width and height, cannot draw outside its box or read pixels.
- **No overlap**, so a widget cannot cover or fake another.
- **Data**: sources (built-in connectors, Lua fetches, pushes) fill data sets kept
  in flash; widgets draw the data sets you link them to, and write nothing. One
  source can feed several widgets and is fetched once. All of it can be inspected
  on the admin page (app contract, draft 10).
- **Failure**: a broken widget shows an error in its own box; the others draw.
- **Privacy**: a scene counts as private if any widget on it reads private data
  (hides the web screen).
- **Buttons**: top and bottom switch scenes, as now.
- The current weather layout becomes a full-screen widget first; smaller sizes
  later.

## Phases

### 0. Contract and docs

Revise [app-contract.md](app-contract.md): Lua only, widgets, built-in modules,
capabilities as Lua tables (no pointer ABI), server apps marked deferred.
**Done when** the contract matches this plan. Done 2026-11-30: draft 8 also lines the contract up with
the Lua host and emulator that exist today.

### 1. Rust firmware at parity

On the board since 2026-12-01 ([../rust/firmware](../rust/firmware/README.md)):
Wi-Fi, forecast, Lua layout through the new C host in `rust/script`, panel, web
page and API, settings with the access code, access point, USB console, its
own mDNS (names, service advertisement, a list of other devices), QR codes
(`rust/core/src/qr.rs`), battery reading, calendar fetch into the private slot,
a chosen device name, the forecast kept in flash. Left before it replaces the
C++ firmware on the board: a full check of the buttons, and the website
installing it. A phone on the access point works (reported by the owner,
2026-12-02).


Port from the C++ firmware: panel, buttons, Wi-Fi, access point, `.local` name,
NTP, saved settings, web pages and API, weather fetch, stale warning, QR screen,
battery. Lua host in Rust with today's script API and limits, plus strict globals
and chunked loading.
**Done when** the Rust firmware replaces the C++ one on the board with no lost
features, and the PC tests and differential comparison still pass.

### 2. Module system and first modules

`require` for built-in modules, versioned (`text/1`); `json`, `time`, `text`, `qr`.
Started 2026-12-01: `require` and `time/1`, `text/1`, `json/1` and `qr/1` in the Rust host
(dates, text fitting and QR codes in `rust/core`); widgets use them in the emulator. `weather.lua`
waits: the frozen C++ firmware and CI's C++ drawing of it have no `require`.
`weather.lua` uses `time` instead of its own weekday code, and its "Updated" footer
is fixed.
**Done when** the layout draws the same picture using the modules.

### 3. Calendar end to end

Web form over the access point, connector, a calendar widget, the privacy rules
(address never shown; screen hidden without the device code).
**Done when** your own calendar shows on the board (you enter the address).
Started 2026-12-01: the Rust firmware fetches the calendar into the private slot
(tried with a public holiday calendar), and `layouts/widgets/agenda.lua` draws it
in the emulator from a made-up sample (`layouts/scenes/home.json` shows it with
the weather). Left: widgets on the device (phase 5), then your own calendar.

### 4. Packages and fetch runs

Started 2026-12-02 on the PC, in the Rust host and the emulator: fetch runs
(`fetch(ctx)` with `data/1` and `http/1`, hosts from the manifest, the network
replaced by files for tests), `opentabula-emu fetch`, an example source
(`layouts/sources/inventory.lua`). Sources in scenes, 2026-12-02: a scene lists
sources and links widget inputs to them or to built-in data (kinds must match),
`slot(input)` reads the data set, the editor adds and removes sources and links
data (`layouts/preview/inventory.json`, the `stock` widget). The schedule,
2026-12-02: the scheduler and store logic are portable (`rust/core/src/schedule.rs`:
due times, batching, retries, write only on change) and `opentabula-emu simulate`
runs a scene's sources through it on a fake clock. On the board since 2026-12-02: the
firmware runs the scene's sources on that schedule with its real clock, an HTTPS
client that follows redirects only to approved hosts, and flash (`keep.rs`); a new
address from a `site` setting waits for the top button to be held (approved hosts
are remembered; console: `hosts`, `hosts forget`). Next: packages by URL and hash
with approval. Packages on the PC, 2026-12-02: SHA-256, a strict stored-ZIP reader and
writer, the package manifest check, the library with its approval rules, and
`opentabula-emu package build|check`. On the board since 2026-12-03: `package add URL` (or
the web route, with the code) downloads, shows what the package asks for and keeps it only
when the top button is held; packages are stored in raw slots of the `packages` partition,
checked against their approved hash at every start, named in scenes as
`package:ID/widget|source`, listed in the editor, updated (new hash, new approval) and
removed; a sample at `site/packages/hello.zip`. 2026-12-04: unload and load (tried on the
board), and `require` limited to what `uses` lists (PC tests). Left: signing (undecided),
and page apps on the device (phase 6b).

Package list with URL and SHA-256, approval by holding the top button, settings
forms drawn by the host, fetch runs with `http`, `publish`, `results`, waking and
batching.
**Done when** a Lua package added by URL fetches from a service and draws.

### 4b. Updates (planned 2026-12-05)

Design and what is agreed: [updates.md](updates.md). Order:

1. Firmware upload on the admin page, into the unused app slot, with rollback; unsigned, the
   top button held; room left for signing. One USB flash for the bootloader. **Built and tried
   on the board 2026-12-05**, including a broken build going back.
2. Firmware from an address (the website), with "check now". **Built and tried on the board
   2026-12-05.**
3. Signing, for firmware and packages.

Packages are a stored ZIP or a plain ROMFS image ([romfs.md](romfs.md)). A damaged package is
detected and reloaded; no old copy is kept.
**Done when** (step 1, met) the board takes new firmware from its admin page and returns to the
old one by itself after a broken build.

### 5. Widgets and scenes

Grid layout, per-widget boxes, data and failures. **Scene editor on the web page
by drag and drop**: drag widgets from the installed list onto the grid, resize by
cell, click one for its settings; the preview shows the scene as drawn. Saving
goes through the same check as other settings, so a layout change needs no button
press unless it adds a new site.
**Done when** one scene shows weather, calendar and one package side by side,
arranged by dragging. Started 2026-12-01 on the PC: `opentabula-emu edit` serves
a drag-and-drop scene editor with the emulator's preview (`rust/emulator/src/
editor.html`). On the board since 2026-12-02: scene drawing shared by emulator
and firmware (`rust/script/src/scene.rs`); the firmware builds in the widgets,
libraries and scenes of `layouts/`, keeps the chosen scene, and serves the same
editor at `/editor` with a preview drawn on the device (a five-widget scene in
about 320 ms) and saving behind the code. Per-widget settings, 2026-12-02: a mini
manifest per widget (`layouts/widgets/NAME.json`: smallest size and settings),
a form in the editor, values in the scene file, `ctx.settings` in Lua (on the
device after the next flash). Left: packages as widgets (phase 4) and your
calendar in a scene.

### 6. XML and feeds

Started 2026-12-02 on the PC: `xml/1` (a Rust tokenizer in `rust/core`, a streaming
Lua iterator, no DTDs), the `site` setting, the `feed` library and source for RSS
2.0, Atom and RSS 1.0, the `headlines` and `latest` widgets, made-up feeds
including a hostile one, all run without a network. Left: on the device (the
fetch schedule, HTTPS, approving a feed's host), measuring a large feed on the
board. Conditional requests are done: `http.get` returns the response headers a
script may see, and the feed source keeps the ETag.

`xml` module and a `feed` package; headlines widget. Measure the Lua feed parser on
a large feed; move it to Rust if it is too slow.
**Done when** a headlines widget updates hourly within the limits.

### 6b. Page apps

One page app per device: request runs (`handle(req)`), pages under
`/apps/<source>/` with the content policy, the device's chosen `.local` name
(with the name-clash probe), export and import on the admin page, read-only
local feeds (`feed.json`, `feed.ics`) for overview displays, which reach the
rooms as local `site` settings picked from the devices found over mDNS (done:
discovery and `/devices.json`, 2026-12-01). First app: a sticky note left from
a phone.
Device part (2026-12-03): `/apps`, `/data`, server mode, push keys, tried on the board (see the
contract). PC part done (2026-12-02): request runs in the Lua host (`handle(req, ctx)`, no network,
a failed run changes nothing), `rust/script/src/pages.rs` (request and answer checks, page
wrapper, content policy), `serve` answers `/apps/ID/...` in the emulator, and a first app:
`layouts/sources/bookings.lua` with the `room` widget, and the sticky note (2026-12-03):
`layouts/sources/sticky.lua` with the `sticky` widget (PC only). Pushes too: `POST /data/ID` with a key (`pages::push`, emulator route). On the device (tried 2026-12-03): `/apps`, `/data`,
server mode with the top-button question, hashed push keys. Not done: the `.local` name, access codes,
a sticky-note package (the source and widget exist, not packaged). 2026-12-04: local feeds
(`feed.json`, bookings `feed.ics`), JSON export and import, and a room feed source for overviews.
2026-12-05: the server mode page widget (QR code) and mark; scanning it with a phone not tried.
**Done when** a note left from a phone shows on the device, a room booking app
exports its bookings as iCal and imports them on a second device, and an
overview display on battery shows two rooms.

### 7. Editor and preview

Browser preview running `rust/core` and Lua compiled to WebAssembly, same picture
as the board; editor served from the device; LLM-friendly API document.
**Done when** a layout edited in the browser previews correctly and installs.

**Ready-made screens, 2026-12-05:** the device's web page offers Weather (the default), Home,
Agenda and News (`layouts/screens.json`, `GET /screens.json`), says what each still needs, previews
it, and has a calendar form. The page was tried on a PC against a stand-in for the device; on the board, over the network:
all four previewed and applied (News fetched the sample feed), and a made-up calendar address made
the screen private and was removed. The page itself has not been used against the board.
A screen for thin-client use waits for the image receiver.

**Widget gallery, 2026-12-06:** the website's Widgets page shows every built-in widget at a few sizes,
drawn by the emulator when the site is built (`layouts/gallery.json`). Not built: a gallery of other
people's packages, or pictures inside the device's own scene editor.

**Battery estimates (proposed 2026-12-05), in this order:** deep sleep (built,
[sleep.md](sleep.md); not yet tried on the battery alone); a log of readings to estimate from
(built, [sensors.md](sensors.md), tried on USB power only); measure the sleep
current and the charge of one wake on the board; then a calculator on the website from those
figures, and "about N days left" on the device from its own battery history, shown only once there
is enough of it. No estimate before the measurements. OpenDisplay's
[calculator](https://opendisplay.org/firmware/battery/index.html) takes the same inputs
(capacity, standby current, charge per update, updates a day); its ESP32 advice is for its
receive mode, and says nothing measured about this firmware.

### Alongside

**Grey, planned 2026-12-22:** 4 grey levels, keeping today's 1-bit frame as one of two planes:
[grey.md](grey.md).

**Installer, 2026-12-03:** the website's browser installer offers the Rust firmware
(bootloader, the 16 MB partition table, a blank boot selector, the app), built by the
Website workflow with the same toolchain action as CI (`.github/actions/esp-rust`);
the C++ firmware is no longer offered. Check what it wrote by flashing the published
parts with esptool; the installer's own page is for you to try in Chrome.

**Emulator** (`rust/emulator`, 2026-12-01): layouts, widgets on the 4 × 4 grid
and scenes on a PC, pixel-identical to the device, so widgets can be developed
in sessions without the board (see `CLAUDE.md`).

**Website** (GitHub Pages, built by Actions from `main`): browser installer for
the firmware, a USB maintenance helper (Wi-Fi, location from the browser,
calendar, console), docs. Started 2026-12-01 in `site/`. Later: the layout editor
and preview (phase 7) can live there too.


Serving HTTPS from the device (admin page, editor, forms): a self-signed certificate and a browser
warning, and its memory and speed on the board are unmeasured; it would also let an HTTPS site call the
device. Later, after the optional admin password (2026-12-03, PC).

Battery life ([power.md](boards/seeed-ee04/power.md#measuring)), over-the-air updates (needed for security fixes),
request size limits. The 16 MB partition table is set (2026-12-01,
`rust/firmware/partitions.csv`): two 4 MB app slots for over-the-air updates,
1 MB of NVS for kept data, about 6.9 MB of FAT for packages, the C++
firmware's settings area unchanged (laid out again on 2026-12-29: [updates.md](updates.md)).

## Risks

- The Rust port is the largest step; ESP-IDF Rust bindings for web server and
  access point are untried here.
- Widgets at several sizes make layouts harder to write.
- A slow Lua `feed` parser would add a Rust module.
- Lua's C code is not walled off; a flaw there reaches the firmware.

## Open questions

- Grid size: decided, 20 × 20 (issue #14).
- Which modules are in the default build?
- Updates: see the open decisions in [updates.md](updates.md).
