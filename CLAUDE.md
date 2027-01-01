# OpenTabula: notes for Claude Code sessions

Open firmware for the Seeed TRMNL 7.5" (OG) DIY Kit (ESP32-S3, 800 × 480 black and
white e-paper). Lua layouts draw what built-in connectors fetch. Read
[docs/CONTEXT.md](docs/CONTEXT.md) (principles, architecture) and
[docs/plan.md](docs/plan.md) (what works, what is next) before larger changes.

## Two kinds of session

- **With the board** (the owner's machine, `/dev/ttyACM0`): firmware work, the
  "BIOS": panel, Wi-Fi, web server, connectors, the Rust firmware in
  `rust/firmware`. Flashing and on-device checks happen here. Build and flash with
  `rust/firmware/flash.sh` (not plain `cargo build`); `flash.sh full` after a change to the
  bootloader, `flash.sh erase` after one to the partition table (loses everything saved). The USB console takes
  `button top|middle|bottom [hold]`, so approvals (hold the top button) can be tried
  without a hand on the device; there is deliberately no such web route.
- **Without the board** (for example Claude Code on the web): layouts, widgets,
  `rust/core` logic, docs and the website. Everything is checked with the
  emulator and the host tests; nothing is flashed. Say clearly when something
  was not tried on hardware.

## Commands (no board needed)

CI (`.github/workflows/ci.yml`) also builds the Rust firmware for the board, with
Clippy and a size check, so a change to `rust/core` or `rust/script` that breaks
the device build fails there; a session without the board cannot build it.

Needs a C/C++ compiler, `make` and stable Rust.

```bash
tools/check.sh                       # everything below, as CI runs it
make -C tests test                   # C++ core tests, with sanitizers
cd rust/core && cargo test           # Rust core
cd rust/script && cargo test         # the Lua host
```

The emulator draws exactly what the device draws (same Lua host, drawing code,
fonts and limits; CI compares it pixel for pixel with the C++ renderer):

```bash
cd rust/emulator && cargo build --release
E=rust/emulator/target/release/opentabula-emu      # from the repo root
$E render layouts/widgets/clock.lua -o /tmp/out.png  # then look at the PNG
$E check firmware/scripts/weather.lua              # with data, without, stale, no clock
$E render layouts/scenes/example.json -o /tmp/scene.png
$E render my.lua --slots my-slots.json --time 2026-12-24T18:00 --battery none
$E serve layouts/scenes/example.json --port 8080   # the device's web API, redrawn per request
$E edit layouts/scenes/example.json --port 8080    # scene editor in the browser: place, resize, save
$E fetch layouts/sources/inventory.lua --http https://inventory.example.com/stock.json=tests/fixtures/stock.json
                                                   # a source's fetch(ctx); the network is files
$E render layouts/preview/inventory.json -o /tmp/p.png   # a scene with sources; data sets in
                                                   # --data-dir (default tests/fixtures/data)
$E simulate layouts/preview/office.json --hours 12 --down 3-8 --http https://inventory.example.com/stock.json=tests/fixtures/stock.json --http https://news.example.com/feed.xml=tests/fixtures/feeds/rss.xml
                                                   # the sources on a fake clock, with an outage
$E package build layouts/packages/hello -o /tmp/hello.zip   # a package: stored ZIP, named by its SHA-256
$E package check /tmp/hello.zip                    # what approving it would allow; refused if unsafe
$E gallery layouts/gallery.json -o /tmp/gallery     # a picture of each widget at a few sizes: the website's
                                                   # widget page (layouts/gallery.json lists them)
$E api > docs/api.md                               # regenerate the API reference
```

Always render and look at the PNG after changing a layout or widget.

## Layouts and widgets

- Full-screen layouts: `firmware/scripts/` (`weather.lua` is now only the emulator default and a test; a device with no saved scene shows the Indoors and out scene, `layouts/scenes/indoors.json`).
- Widgets: `layouts/widgets/`, one Lua file each, drawing into `WIDTH` × `HEIGHT`,
  which is the widget's box. Scenes: `layouts/scenes/*.json`, widgets on a 20 × 20
  grid of 40 × 24 pixel cells (`"grid": [40, 24]`; a scene without it counts blocks of 200 × 120). Shared Lua (charts, icons): `layouts/lib/`, loaded
  with `require`. Ready-made screens for the web page: `layouts/screens.json` (pictures in
  `docs/screens/`). See [layouts/README.md](layouts/README.md).
- The draw API is in [docs/api.md](docs/api.md). Slots: `weather` (sample:
  `tests/fixtures/open-meteo.json`) and the private `cal` (sample:
  `tests/fixtures/calendar.ics`, all made up; `--calendar FILE` for another,
  `--no-calendar` for none), and the board's `sensors` (sample:
  `tests/fixtures/sensors.json`, `--no-sensors` for none), all filled by the emulator; `--slots`
  adds others. Never put a real calendar in the repo. The Rust firmware builds in every widget,
  library and scene, so what draws in the emulator draws on the device.

## Rules

- **Privacy:** never add anything that sends user data to an outside service
  without the owner agreeing. Calendar data is private: it must never reach code
  that can use the network.
- **Lua first:** protocols and service glue go in Lua; Rust (`rust/core`) only
  for very common standards too heavy for Lua, or what the host must own.
- `rust/core`: no dependencies, `#![forbid(unsafe_code)]`, `rustfmt.toml` width 120.
- What is particular to a board goes in `rust/firmware/src/board.rs` and `docs/boards/`, not in
  `rust/core` or the general docs.
- The C++ firmware (`firmware/`) is frozen: fixes only. New host features go into
  `rust/script` and `rust/firmware`.
- Lua errors jump with `longjmp`: Lua-facing code stays in C (`rust/script/csrc`);
  Rust callbacks there must never raise or call Lua.
- Licence: GPL-3.0-or-later. New dependencies and copied code must be compatible with it
  (note them in `docs/licenses.md`); no code with a licence that forbids this.
- Downloads (crates, libraries, tools) need the owner's approval first.
- Commit or push only when asked; work on a branch, not `main`.
- Writing: plain, short sentences; claims sourced; say what is unverified.
