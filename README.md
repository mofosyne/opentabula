# OpenTabula

Standalone e-paper firmware for the Seeed TRMNL 7.5" (OG) DIY Kit: connectors
and sources fill named data, and Lua widgets draw them on a grid. No server,
cloud or account.

**Direction:** the firmware is Rust (`rust/firmware`), with Lua widgets, built-in
modules for standard formats, packages and a grid editor; the browser installer
offers it. The C++ firmware in `firmware/` is frozen; see [docs/plan.md](docs/plan.md).

![An OpenTabula display showing the time, the date, the indoor temperature and six days of weather](site/photo.jpg)

Website, browser installer and USB helper: https://mofosyne.github.io/opentabula/
(published from `main` by GitHub Actions).

**Status: early.** It shows a weather screen from
[Open-Meteo](https://open-meteo.com/), stays awake, and is set up over USB.

## Is this for you?

OpenTabula is for a display that looks after itself: Wi-Fi and a power supply, and no server, hub
or account. **Keep it on USB power for now:** deep sleep on battery is brand new and
not yet proven, and battery life is unmeasured. A sleeping device does not answer on the network;
its middle button opens the settings page.

**It fetches on a schedule; plugged in, you can also push.** The device fetches what it shows
itself, the forecast every 30 minutes for example, so a change appears at the next fetch, not at
once. On mains power, server mode adds pushes: a push source takes `POST /data/<source>` with its
key, and page apps such as the sticky note take input from a phone. Server mode turns on only after
the owner holds the device's top button. For pictures sent to a battery display the moment
something changes, see OpenDisplay below.

**With Home Assistant:** OpenTabula is a display that *polls*. Home Assistant has no built-in
feature that serves a screen to a Wi-Fi e-paper display (its OpenDisplay integration is Bluetooth
push, and its TRMNL integration is cloud monitoring only). So the device asks Home Assistant's normal
REST API for a few entity states and draws them itself, with no add-on and no hub to run. That is the
use case this project fills. How to set it up: [docs/home-assistant.md](docs/home-assistant.md). Not
yet tried against a real Home Assistant.

For battery displays that another system updates, we suggest [OpenDisplay](https://opendisplay.org/)
on the Bluetooth-only hardware [it recommends](https://opendisplay.org/what-hardware-to-buy.html),
which is not this firmware. It needs a sender within Bluetooth range, for example
[Home Assistant](https://www.home-assistant.io/integrations/opendisplay/) with an adapter or an
ESPHome Bluetooth proxy.

**Want OpenDisplay on this board instead?** Its
[setup page](https://opendisplay.org/firmware/toolbox/index.html?mode=setup) has no ready-made entry for
the TRMNL kit. Choose "Something else / building your own" and pick:

- Driver board: **Seeed XIAO ePaper Driver Board ESP32-S3**
- Display: **7.5'' Monochrome (800x480)**

Reported by the owner from that page; not tried here, and we have not checked that Home Assistant's
integration works with an ESP32-S3 board. Installing it replaces OpenTabula on the device, and the
OpenDisplay page offers to save settings first. To come back, use the
[OpenTabula installer](https://mofosyne.github.io/opentabula/). A step-by-step guide, with
Home Assistant: [docs/opendisplay-firmware.md](docs/opendisplay-firmware.md).

## Ready-made screens

The device's web page offers these; its editor (`/editor`) places widgets freely. Drawn by the emulator with made-up sample data.

| Indoors and out (default) | Weather |
|---|---|
| ![Indoors and out: the date, the weather now and for the week, and the temperature inside](docs/screens/indoors.png) | ![Weather screen](docs/screens/weather.png) |
| **Home** | **Agenda** |
| ![Home screen: calendar and weather](docs/screens/home.png) | ![Calendar screen: mostly calendar](docs/screens/agenda.png) |
| **News** | |
| ![News screen: headlines from a feed](docs/screens/news.png) | |

## Build and flash

Most people should use the [web installer](https://mofosyne.github.io/opentabula/install.html)
(Chrome or Edge). To build from source:

On battery the device may be asleep, and asleep it has no USB port: press its middle button
to wake it first. It stays awake while a computer is connected.

Needs the Rust toolchain for the ESP32-S3 (espup) and the ESP-IDF that PlatformIO installs;
setup is in [rust-trial/README.md](rust-trial/README.md#setup-linux-as-done-on-2026-11-29).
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
(middle button, then top button; see [Access point](#access-point)), or over USB, which can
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

A short press of the middle button opens the settings page, which shows the IP
address, network status and a QR code for the web page. Press it again to go
back. Press the top button on that page, or hold the middle button for 2
seconds, to start the access point. The bottom button on that page fetches
everything now (at most once a minute); held for 2 seconds, it asks the project's website
for newer firmware, downloads it, and installs it once you hold the top button. The page
shows the firmware version, and its last line says which button does what.

If no update succeeds for 2 hours, a bar across the top of the weather screen
says it is out of date and when it was last updated.

## Web interface

Once on Wi-Fi, the board serves `http://opentabula.local/`. A bar at the top leads to **Home**
(the image currently on the panel and the device status), **Scenes** (your scene, ready-made ones and the editors),
**Sensors**, **Code** (the package editor, Rust firmware only) and **Settings**. Changing anything
needs the settings page open on the device (middle button) or the admin password. The same is available to programs and LLMs,
described at `/api.md` (also [docs/api.md](docs/api.md)):

| Path | Returns |
|---|---|
| `/screen.png` | What is on the panel now |
| `/status.json` | Network, battery, last update, script result |
| `/slots.json` | The data the layout script can read |

Reading needs no password: **anyone on the same network can see the screen and
status**. The access code is blanked from the web copy of the screen.

### Changing settings

Open the settings page with the middle button, then scan its QR code, or type the
address and the code shown. The location and Wi-Fi network can be changed there.
For the location, type coordinates or paste them from a maps app.
A new network is saved only if the board can join it; otherwise it goes back to
the old one. Leaving the settings page ends the code, and ten wrong codes lock it
until the page is reopened. The web page is plain HTTP, so **a Wi-Fi password
sent from it is readable by others on the current network**; use
`tools/set_wifi.py` over USB if that matters.

## Firmware updates

With the Rust firmware, the settings page takes a new app image (`firmware.bin`), or
fetches the one the project website publishes when you ask it to. Neither is signed yet, so it is installed only when you hold the top button on the device, and if it does
not start properly the device goes back to the one before. A board flashed before 2026-12-05
needs one more USB flash first ([docs/updates.md](docs/updates.md)). USB flashing always works.

## Access point

For setup without USB, or away from a known network. The panel shows two QR
codes: the first joins the board's own Wi-Fi (a new name and password each
time), the second opens the settings page at `http://192.168.4.1/`. The weather
does not update while it is on. It closes with the middle button, after 10
minutes without a change, or when a new network has been joined.

## Work on layouts without the board

The emulator in `rust/emulator` draws layouts, widgets and scenes exactly as the
device does; [CLAUDE.md](CLAUDE.md) lists the commands and `tools/check.sh` runs
every check that needs no board. Older way, with the C++ renderer:

The PC renderer runs the same C++ drawing code as the firmware.

```bash
make -C tests all
```

This runs the tests and writes `tests/build/weather.png` from sample data. It
needs a C++17 compiler and ImageMagick. [docs/api.md](docs/api.md) comes from
the Rust host: `opentabula-emu api > docs/api.md`.

## Layout

| Path | Contents |
|---|---|
| `firmware/scripts/` | Lua screen layouts |
| `firmware/lib/core/` | Canvas, fonts, slots, Lua host, weather parser (portable) |
| `firmware/lib/lua/` | Lua 5.4.8 |
| `firmware/src/app/` | The firmware |
| `firmware/src/bringup/` | Hardware test: `pio run -e bringup -t upload` |
| `firmware/src/partialtest/` | Partial refresh experiment: `pio run -e partialtest -t upload` |
| `tests/` | PC tests and renderer |
| `rust/core/` | Rust port of the portable parts, in progress: `cargo +stable test` there |
| `rust-trial/` | Test that Rust works on the board (see its README) |
| `tools/` | Font generator, Wi-Fi setup |

Design notes: [docs/CONTEXT.md](docs/CONTEXT.md). Third-party material:
[docs/licenses.md](docs/licenses.md).

## Licence

OpenTabula is free software under the GNU General Public License, version 3 or
(at your option) any later version: see [LICENSE](LICENSE). Third-party material
keeps its own licences: [docs/licenses.md](docs/licenses.md). To help, see
[CONTRIBUTING.md](CONTRIBUTING.md).

## Known gaps

- Deep sleep is new and not yet proven; battery life is unmeasured.
- The access point does not start by itself when the saved network is missing:
  press the middle button, then the top one (or hold the middle one).
  Top and bottom buttons switch between saved scenes (with only one, they refresh).
- A phone's location cannot be read by the page: browsers allow that only over
  HTTPS.
- The settings page, and its code, stay valid until you leave it.
- The web server does not limit request sizes, so a device on the same network
  can disrupt it.
- The Wi-Fi password is stored unencrypted on the device.
- A script is limited in memory, instructions and time, but one long call inside
  Lua's own C code (such as a pathological string pattern) is not interrupted.
