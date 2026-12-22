# Building OpenTabula

For people changing the firmware or layouts. To install it, the
[web installer](https://mofosyne.github.io/opentabula/install.html) is enough.

## Flash from source

Most people should use the [web installer](https://mofosyne.github.io/opentabula/install.html)
(Chrome or Edge). To build from source:

On battery the device may be asleep, and asleep it has no USB port: press its middle button
to wake it first. It stays awake while a computer is connected.

Needs the Rust toolchain for the ESP32-S3 (espup) and the ESP-IDF that PlatformIO installs;
setup is in [rust-trial/README.md](../rust-trial/README.md#setup-linux-as-done-on-2026-11-29).
With the board on USB:

```bash
rust/firmware/flash.sh
```

That builds and writes the application; settings and kept data stay. Use it, not plain
`cargo build`, which can link old C code with new Rust code. Once, when coming from the C++
firmware, write the bootloader and partition table too (settings stay, kept data starts
empty):

```bash
rust/firmware/flash.sh full
```

`PORT=/dev/ttyACM1` picks another port. Then give it your Wi-Fi network: either from a phone
(middle button, then top button; see [the access point](device.md#access-point)), or over USB, which can
also set a location (needs Python with pyserial):

```bash
python3 tools/set_wifi.py
```

Console commands, over any serial terminal at 115200 baud (for example
`python3 -m serial.tools.miniterm /dev/ttyACM0 115200`): `status`, `wifi SSID PASSWORD`,
`location LAT LON [NAME]`, `fetch`, `redraw`, `settings`, `ap`, `forget`. Anything else prints
the full list.

The frozen C++ firmware in `firmware/` still builds with PlatformIO
(`pio run -d firmware -t upload`), but is no longer offered.

## Work on layouts without the board

The emulator in `rust/emulator` draws layouts, widgets and scenes exactly as the
device does; [CLAUDE.md](../CLAUDE.md) lists the commands and `tools/check.sh` runs
every check that needs no board. Older way, with the C++ renderer:

The PC renderer runs the same C++ drawing code as the firmware.

```bash
make -C tests all
```

This runs the tests and writes `tests/build/weather.png` from sample data. It
needs a C++17 compiler and ImageMagick. [api.md](api.md) comes from
the Rust host: `opentabula-emu api > docs/api.md`.

## What is where

| Path | Contents |
|---|---|
| `rust/firmware/` | The firmware (Rust), built with `flash.sh` |
| `rust/core/`, `rust/script/` | Its logic and the Lua host, tested on a PC |
| `rust/emulator/` | Draws what the device draws, on a PC |
| `layouts/` | Widgets, scenes, sources and packages (Lua and JSON) |
| `site/` | The website and browser installer |
| `firmware/scripts/` | Lua screen layouts |
| `firmware/lib/core/` | Canvas, fonts, slots, Lua host, weather parser (portable) |
| `firmware/lib/lua/` | Lua 5.4.8 |
| `firmware/src/app/` | The frozen C++ firmware |
| `firmware/src/bringup/` | Hardware test: `pio run -e bringup -t upload` |
| `firmware/src/partialtest/` | Partial refresh experiment: `pio run -e partialtest -t upload` |
| `tests/` | PC tests and renderer |
| `rust-trial/` | Test that Rust works on the board (see its README) |
| `tools/` | Font generator, Wi-Fi setup |

Design notes: [CONTEXT.md](CONTEXT.md). Third-party material:
[licenses.md](licenses.md).
