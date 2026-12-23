# OpenTabula — project context (handoff)

Paste this into the first session in the new repo (or commit it as `docs/CONTEXT.md`).
Status: working C++ firmware (canvas, Lua host, slots, weather connector), `rust/core` ported, Rust firmware not started. See [README](../README.md) for what works and [plan.md](plan.md) for the way forward. Items marked **(unverified)** need checking before relying on them.

## 1. Goal

A self-contained, open-standards e-paper firmware for the Seeed TRMNL 7.5" (OG) DIY Kit:

- **Standalone by default**: scripts run on the device. No server, no cloud, no account.
- **Editor served from the device** over Wi-Fi, with a browser preview that matches the panel pixel for pixel.
- **Easy for LLMs to edit** without costing ESP32 space or resources (the LLM stays off-device).
- **Thin-client mode as a capability**, not a separate firmware: an OpenDisplay receiver fills an image slot.
- **One button shows the device IP** (and URL / QR) on the e-paper.
- The repo is also a **flasher** and a **library/configurator** for content too large for the on-device editor (fonts, icon sets, big layouts).
- First real use case: show events from an **iCal (.ics) URL**.

### Principles (updated 2026-12-01)

- **Standalone and private.** Works with no server, cloud or account. Nothing is sent to an outside service without the user agreeing; private data (calendar) never reaches code that can use the network.
- **Data sovereignty without a server.** Data people enter (bookings, lists, notes) can live on the device itself, on their premises, instead of with a calendar or office provider. Shared spaces (a coworking space, a club room, a community hall) rarely have room or anyone to run a server, so the plugged-in device on the door holds its own data: one page app per device (a meeting room has one calendar, a shed one inventory). Export and import in open formats are the only backup, which is enough because this is for everyday, non-critical things (a sticky note, a room booking), not records anyone depends on.
- **A lean core.** Firmware in Rust with one script language (Lua). Built-in modules are build-time switches; anything thin lives in packages outside the firmware.
- **Lua first.** Protocols, service glue and layouts are Lua packages, which change without a firmware update. A protocol moves into Rust (`rust/core`, shared by firmware, preview and tests) only if it is a very common standard that costs too much in Lua, or if the host must own it (secrets, private data, the device).
- **The host owns the device.** Waking, buttons, approvals, privacy and the settings pages belong to the firmware; scripts only fetch, publish and draw what they are granted.
- **Open standards over platforms.** iCal, RSS/Atom, JSON, OpenDisplay; not TRMNL.
- **Build only what a real layout needs.**
- **The firmware must be recoverable (2026-12-05).** Its integrity comes before that of anything it can fetch again: a package that is damaged is detected and reloaded, while new firmware is written beside the old, kept only after it proves itself, and USB flashing always remains ([updates.md](updates.md)).
- **The owner's device (2026-12-05).** Signing is to show where an update came from, not to stop the owner installing their own build, with a button held.
- **Use what the platform and standards already provide (2026-12-05)** (ESP-IDF's update slots and image format, plain ROMFS) before inventing our own.

### Who it's for (proposed 2026-12-01)

People who want a useful display with **little IT to manage**, shared among
**people who trust each other**: a household, a small office, a club.

- **No infrastructure to run:** no server, Home Assistant, cloud account or
  certificates. Someone already running a home server can render on it and
  use a thin client instead; that is not the main case here.
- **Trusted users on a local network:** everyone who can reach the device's
  pages is assumed to be acting in good faith. The protections are against
  mistakes and nosy neighbours on the same Wi-Fi, not a determined attacker:
  the code shown on the screen for changes, private data kept off the network
  page, and nothing exposed to the internet.
- **One technical person sets it up, the others just use it:** flashing a DIY
  kit takes some skill, so the realistic case is someone handy installing it
  for a household or office. Everyday use and small changes (place, Wi-Fi,
  scene) must never need the USB console or Lua.
- **Tinkering is welcome but optional:** a browser installer and ready widgets
  for most; small Lua files for those who want their own.

What follows from this:

- **Plain HTTP on the local network** stays the default. Without a domain,
  HTTPS means a browser warning on every visit, and that cost falls on exactly
  these users. A self-signed certificate, off by default with its fingerprint
  shown on the settings page, stays an option for those who want the Wi-Fi
  password and the code encrypted on the way. Reaching a device from outside
  goes through a VPN to the home network, never an open port or a relay. The
  VPN also keeps the device simple: encryption and who may connect are handled
  once, by the router, so the firmware needs no accounts, HTTPS or rate limits
  for remote users.
- **Shared spaces with untrusted users** (a public room, a network open to
  anyone) are outside this audience. Small offices are borderline: guest Wi-Fi
  is often the same network as staff. Page apps for a meeting room should say
  they assume a separate guest network, or protect bookings with their own
  code; serving strangers would need HTTPS and separate roles first.
- **Setup and recovery must not need an expert:** USB and the device's own
  access point always work, and the device's own name always answers.
- **Using a provider is a choice, not a requirement:** a meeting room can show a
  Google or Outlook calendar through the iCal connector, but a group that does
  not want its bookings there can keep them on the room's own display instead
  (page apps, see the app contract). A home server (Nextcloud, Radicale) is the middle way
  for those who have one.

Project name: **OpenTabula** (repo `opentabula`).

## 2. Hardware (Seeed TRMNL 7.5" OG DIY Kit)

- MCU board: XIAO ePaper Display Dev Board with **XIAO ESP32-S3 Plus**; panel 7.5" mono, 800x480; 2000 mAh Li-ion; no enclosure included.
- Buttons: 3 user buttons (KEY1-3), RESET, plus **BOOT on the XIAO module itself** (not on the driver board's labelled row).
- Read from the board with esptool 5.3.0 (2026-11-28): ESP32-S3 (QFN56) rev v0.2, 40 MHz crystal, **16 MB quad flash**, **8 MB embedded PSRAM**. Matches PlatformIO's `seeed_xiao_esp32_s3_plus` board file (OPI PSRAM); tablo's README figure of 8 MB flash does not apply to this unit.
- Seeed also notes the PMIC changed from ETA6003 to SY6974B on 2025/11/21 (product page); check which revision you have if charging misbehaves. The first schematic below (v1.0, 2025-05-12) shows the ETA6003; the [EE04 schematic v1.2](https://files.seeedstudio.com/wiki/Epaper/EE04/XIAO_ePaper_Display_Board_EE04_SCH_V1.2.pdf) (2025-10-20) shows the SY6974B.
- **The charger cannot be read by the firmware, on either** (v1.2 read 2026-12-23, sheets 4 and 5). On v1.2 the SY6974B (U12) has I²C and an interrupt line, but SY_SCL, SY_SDA and SY_INT go only to pull-ups (R137, R113, R61); STAT only drives the green light; its USB D+/D- pins go only to test points. USB's 5 V reaches no GPIO. Reading it would take soldered wires, for example from R113 and R137 to the unfitted J4 (GPIO41, GPIO42); not tried. Which version the owner's board is has not been checked; the [`i2c` results](sensors.md#ic-scan-i2c) fit both.

### Pin map (from the schematic)
Source: [driver board schematic](https://files.seeedstudio.com/wiki/XIAO_Gadget/TRMNL_Kit_Pic/XIAO_ePaper_driver_board_sch.pdf), "XIAO ePaper Monitor Kit v1.0", sheets 4-6. D-pin names match PlatformIO's `XIAO_ESP32S3_Plus` variant. See "Tested on hardware" below for what has been confirmed. v1.2 has the same pins, except that it draws the external flash's clock on GPIO11 and MOSI on GPIO13 (not tried; the firmware does not use that flash).

| Signal | XIAO pin | GPIO | Notes |
|---|---|---|---|
| EPD SCK | D8 | 7 | |
| EPD MOSI | D10 | 9 | no MISO to the panel |
| EPD CS | D7 | 44 | U0RXD |
| EPD DC | - | 10 | |
| EPD RST | - | 38 | |
| EPD BUSY | D3 | 4 | |
| PWR_EN | D6 | 43 | U0TXD; high = VCC_3V3 on (panel and external flash); 100k pulldown |
| BUTTON1 | D1 | 2 | active low, external 10k pull-up, 100 nF |
| BUTTON2 | D2 | 3 | same; GPIO3 is an S3 strapping pin |
| BUTTON3 | D4 | 5 | same |
| BAT_ADC | D0 | 1 | VBAT through 10k/10k divider (x2) |
| ADC_EN | D5 | 6 | high = divider powered; 100k pulldown |
| Ext. flash CS | - | 40 | SPI1: SCK 13, MOSI 11, MISO 12 |

- Button 3 is **GPIO5**, as Seeed's cookbook says. The earlier report of GPIO4 was wrong: GPIO4 is EPD BUSY.
- All three buttons are RTC GPIOs (0-21) with pull-ups on an always-on rail, so each can wake from deep sleep.
- U0TXD/U0RXD are used as PWR_EN and EPD CS, so keep the console on USB Serial/JTAG, not UART0. The ROM boot log will wiggle PWR_EN.
- The driver board has its own 4 MB SPI flash (U5, ZB25VQ32) **(presence on this board unverified)**. A font chip (U6) is marked not fitted.
- Panel controller: UC8179 (Seeed_GFX `BOARD_SCREEN_COMBO 502`, `USE_XIAO_EPAPER_DISPLAY_BOARD_EE04`, per the Seeed Arduino cookbook).
- Battery formula in the cookbook: `volts = adc/4095 * 3.6 * 2.0 * 0.968`.

### Tested on hardware (2026-11-28, `firmware/` bring-up build)
- Panel refresh command sequence runs on pins SCK 7, MOSI 9, CS 44, DC 10, RST 38, BUSY 4 with PWR_EN 43 high. BUSY idles high, goes **low while refreshing**, and returns high after 3.87 s (full refresh). tablo's `board.h` comment says the opposite polarity. The test pattern is visible on the panel. **(Exact match with the expected image, including orientation, border and 1 px stripes, not yet confirmed.)**
- Battery ADC (GPIO1, enable GPIO6) reads 4.19-4.20 V on USB power, using `analogReadMilliVolts` x2.
- External flash (U5): **no response** to JEDEC ID at CS 40 (MISO follows the internal pull). Probably not fitted; check the board by eye. Do not plan on it.
- Buttons: all three confirmed. Presses registered on GPIO2 (button 1), GPIO3 (button 2) and GPIO5 (button 3), active low.
- Own minimal UC8179 driver in `firmware/src/hw/epd_uc8179.cpp`; no third-party libraries.

Build, flash and watch:

```bash
~/.platformio/penv/bin/pio run -d firmware -e bringup -t upload
```

```bash
~/.platformio/penv/bin/pio device monitor -d firmware
```

Serial commands in this build: `i` prints the report, `r` redraws.

### Temperature sensing (schematic check, 2026-12-01)

From the v1.0 driver board schematic (sheets 3 to 6); nothing here tried on the board.

- **No sensor chip** on the driver board.
- **The NTC is battery safety only:** pin 2 of the battery connector J3 goes to the
  charger U1 (ETA6003) NTC pin through R21 6.8k / R22 47k. It is not wired to the
  ESP32-S3, and the ETA6003 has no data link, so firmware cannot read it. Boards
  from 2025/11/21 use the SY6974B charger instead, whose data lines are not wired to
  the ESP32-S3 either (section 2 above).
- **"Touch Connector" (I²C)** is in the block diagram but on no sheet; probably not
  on this board. The XIAO's I²C-labelled pins are taken: D4 (GPIO5) is button 3,
  D5 (GPIO6) is ADC_EN.
- **Free pins for an external sensor:** GPIO41 and GPIO42 (RX1/TX1) go only to J4,
  a 2-pin 2.54 mm footprint marked not fitted, so a header there could carry I²C
  (3.3 V and GND from elsewhere). D9 (GPIO8) is not connected on the driver board.
  GPIO39/40 are SPI1 chip selects for the font chip (not fitted) and the flash
  (did not respond, see above).
- **The ESP32-S3's internal sensor** measures the chip, not the room. Espressif:
  it "can reflect the temperature changes very well but it can't give a precise
  measurement value. So it's not recommended to use it for ambient temperature
  measurement" ([ESP-IDF temperature sensor](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/api-reference/peripherals/temp_sensor.html);
  driver `driver/temperature_sensor.h`). Still worth having (user, 2026-12-01):
  as device health, and as a rough reading on a wake that only redraws the
  screen without starting Wi-Fi, when the chip has had least time to heat itself.
  How close it gets to room temperature then is to be measured.
- **The panel controller's sensor (found 2026-12-13):** the UC8179 on the panel has its own
  temperature sensor: -25 to 50 °C, ± 2 °C, read in whole degrees ([UC8179 datasheet v0.6](https://www.crystalfontz.com/controllers/uploaded/UC8179.pdf),
  "Temperature Sensor Calibration (TSC)", 0x40). The board's SPI only sends, but the controller
  answers on the same data line (GPIO9) when DC is high, so the firmware reads it by turning that
  pin into an input and clocking by hand (`rust/firmware/src/panel.rs`, `read_back`). Tried on the
  board: the revision command (0x70) answers chip revision `0x0C`, as the datasheet gives, which
  shows the reads are aligned; the temperature read 25 °C while the ESP32-S3 read 36 °C, with no
  thermometer beside it. The temperature command takes its own reading without the panel being
  powered on (170 ms against 360 ms with it). It is the default temperature for widgets
  (`slot("sensors").temp`) unless a room sensor is fitted. Also readable: status flags (0x71,
  answered `0x13`: powered off, not busy), the low-supply flag (0x51, `0x01`: normal), and the
  panel glass check (0x44), which answered `0x00` ("panel broken") with and without power-on
  although the screen works. The check sends a signal round a conductive loop along the edge of the
  glass, from pin CHKGO back to CHKGI, and the datasheet says to leave CHKGO open if unused
  ("Panel Break Check"), so this panel most likely has no loop. Not confirmed: the panel's own
  specification was not found. Not used by the firmware. An LM75-type sensor wired to the
  controller's own I²C pins could be read through it (0x41 to 0x43); the board has none.
  Other panels and boards: [epaper-temperature.md](epaper-temperature.md).
- **Idea (user, 2026-12-01): an external I²C sensor read from Lua** as a showcase
  app, for example indoor against outdoor temperature with the chart library.
  Proposed instead (2026-12-01): a built-in `room` connector, since power and pins
  belong to the host and sensing is a side feature; Lua drivers deferred. See
  [app-contract.md](app-contract.md), "Sensors" and "Waking and power". Deep sleep
  is to be implemented (user); built 2026-12-05 ([sleep.md](sleep.md)).

### Entering the bootloader
- Hold BOOT, tap RESET, release BOOT. Or unplug, hold BOOT, plug in USB, release.
- The USB Serial/JTAG port disappears in deep sleep, so a sleeping frame shows no port. ROM download mode ignores the app firmware.
- The orange LED on the module is the user LED (GPIO21), not a bootloader indicator. Test with a serial port appearing.
- After flashing, press RESET or power-cycle.
- Recovery path used so far: the TRMNL web flasher https://usetrmnl.com/flash (DIY Kit firmware, FW 1.5.12 or newer per Seeed).

## 3. What was learned about FrameOS (why we are not using it)

- Flashed from https://flash.frameos.net/; the board stopped connecting as TRMNL. Likely cause: the FrameOS ESP32 runtime is built around Waveshare panels with configurable pins **(unverified)**.
- The frame's setup page (Wi-Fi, panel, SD card) was **locked**. Unlock via the frame's hotspot, "Frame setup access" in a backend, or USB console: `set admin_user NAME`, `set admin_pass PASSWORD`, `set admin_auth 1`. The console is just the USB serial port (`screen /dev/ttyACM0 115200`; exit with Ctrl+A, K).
- Scenes and files, including calendar/iCal apps, are managed in FrameOS Cloud or a self-hosted backend. A standalone frame cannot edit scenes. That was the dealbreaker.

## 4. Reference projects

- **tablo** (https://github.com/pavellunev/tablo, MIT): standalone firmware for this exact kit. Pipeline: sources -> connectors -> slots -> widgets -> 800x480 1-bit frame. Has host-side tests and a frame renderer (`tools/render_frame`). Docs are in Russian (`docs/decisions.md`, `architecture.md`, `widgets.md`). **Reference only; do not copy code** (trust in it and its architecture is unestablished). Verify any hardware claim before relying on it. Its display driver is the GxEPD2 library, believed GPL-3.0 **(unverified)**. Worth reading: the pin/panel config, the partial vs full refresh policy, button handling, the connector/slot split. No calendar widget.
- **crosspoint-reader** (https://github.com/mofosyne/crosspoint-reader): the user's modified e-reader firmware on a different ESP32-S3 device with 8 MB PSRAM; a source of working e-paper code.
- **OpenDisplay** and **OpenEPaperLink**: see section 7. Not the same thing as TRMNL.

## 5. Architecture decisions

Updated 2026-12-01; the full plan is [plan.md](plan.md), the script rules [app-contract.md](app-contract.md).

```
connectors (Rust: weather, iCal, battery, time)      -> slots (named, read-only; some private)
Lua fetch runs (http, json, xml...; no private data) -> results
                         slots + results + settings  -> Lua draw run per widget (no network)
                                                     -> widget boxes on the scene grid
                                                     -> 1-bit 800x480 frame -> e-paper
```

- **Firmware in Rust**; the C++ firmware stays until Rust matches it.
- **Lua 5.4 only on the device**, a fresh state per run, with memory and instruction limits (tested), strict globals and chunked loading. No WebAssembly runtime for now (trial: 5.0 s against 46 ms); capabilities stay language-neutral so it could be added. Berry and others were compared and not chosen ([script-languages.md](script-languages.md)).
- **Built-in modules** (`json`, `time`, `text`, `qr`, later `xml`, `image`...) are Rust, versioned (`text/1`), loaded with `require`, each a build-time switch.
- **Where a protocol goes:** Lua package by default; a Rust module only for a very common standard too heavy for Lua, or what the host must own (secrets, private data, the device). A Lua package measured too slow moves to Rust.
- **Packages** (Lua) are added by URL, identified by SHA-256 and approved by holding the top button.
- **Widgets and scenes:** a scene is a grid of widgets (4 × 4 cells, proposed); a widget is a package plus settings, drawn only in its own box, failing only there. Arranged on the web page by drag and drop.
- **Privacy split:** networked runs never see what draw runs read; a scene with any private widget hides its web screen without the device code.
- **Limits and safety:** a bad script must never leave a blank screen or boot loop: run new code once under limits off screen, and keep the last good version.
- **Preview parity:** `rust/core` and Lua compiled to WebAssembly in the browser, so the preview matches the panel. No second renderer in JavaScript.
- **Deferred:** server apps, Bluetooth, WebAssembly apps.

### Draft script API (untested sketch)
`clear(c)`, `rect(x,y,w,h,{fill})`, `line(x1,y1,x2,y2)`, `text(x,y,str,{font,align,max_w})`, `bitmap(x,y,name)`, `qr(x,y,str,scale)`, `slot(name)` (nil if no data), `ctx.time(fmt)`, `ctx.battery()`. Entry point `render(ctx)`.

### On-device web server (LLM-friendly)
- `GET /api.md`: draw API + slot list + examples, generated from the same source as the API registration so it cannot drift.
- `GET /slots.json`: live slot names with current sample values.
- `GET/PUT /script/main.lua`.
- `POST /check`: dry-run under limits; structured errors (line, message); no display refresh.
- Editor has a "copy prompt" button bundling api.md + slots + current script + last error for pasting into any LLM.
- **Token auth on all write endpoints** (an unauthenticated script-running editor is the FrameOS setup-page problem again).

### Thin client = a slot, not a mode
An OpenDisplay (or URL-fetch) connector fills `img.*`; the script draws it or composes it with local widgets. The editor is served from the device as gzip'd static files on LittleFS (size unmeasured).

### Maintenance mode (requirement; replaces the earlier "IP button" idea)
The user can put the device into a mode where it **stays awake and connected**, and the panel shows a **QR code, the IP address and the URL** for reaching its web interface.

Proposed details (not yet agreed):
- **Agreed:** settings page and maintenance mode are one thing. A short press of Select (middle) opens it; pressing Select again leaves.
- Idle timeout on battery, so an accidental press does not drain it.
- The page shows QR, IP, URL and status (network, battery, firmware version). Settings are edited in the web interface; no on-device menu.
- **Requirement:** the web interface and the API show what is currently on the panel (`/screen.png`).
- If no saved Wi-Fi is reachable, start an access point and show how to join it. **Agreed:** holding Select forces the access point even when a saved network works.
- **Agreed:** the access point can also be started from the settings page, so it does not depend on knowing the hold gesture. On the panel's settings page, **Up** starts it, and the page says so ("Up: start access point").
- QR encodes the IP-based URL; show `http://<name>.local/` as text too.
- **Done:** a one-time 8-character code, new each time the settings page opens, in the QR URL after `#` and printed on the panel. Writes (`POST`, `X-Code` header) are accepted only while the page is open; 10 wrong codes lock it. `/screen.png` blanks the code and QR (host test checks this). No idle timeout yet.

### Buttons
No select/up/down convention found for this kit (searched 2026-11-28; Printables pages could not be read, Seeed's TRMNL firmware fork not read). Official TRMNL firmware (`main`, `BOARD_SEEED_XIAO_ESP32S3`) lists only BOOT (GPIO0) as its button, with gestures on that one pin: short press = normal wake, double click = special function, long hold = settings portal, 15 s = wipe credentials ([config.h](https://github.com/usetrmnl/trmnl-firmware/blob/main/include/config.h), [button.cpp](https://github.com/usetrmnl/trmnl-firmware/blob/main/src/button.cpp)). Not confirmed that this is the build shipped for the DIY kit.

Physical order, confirmed on hardware: top to bottom is button 1, 2, 3.

Button map (agreed 2026-11-28; hold was 3 s, chosen while implementing, and 1.5 s since 2026-12-15 at the owner's request, after a 1.7 s hold on an approval came to nothing; screens say "2 s", to leave room):

| Position | Button | GPIO | Short press | Hold |
|---|---|---|---|---|
| Top: Up | 1 | 2 | previous page | - |
| Middle: Select | 2 | 3 | open / leave settings (maintenance) page | force the device's own access point |
| Bottom: Down | 3 | 5 | next page | - |

On the settings page, Up starts the access point instead of changing page; Down is unused there.

All three wake from deep sleep. GPIO3 is a strapping pin; holding Select through a reset is not expected to matter with default eFuses **(unverified)**.

### Partial refresh (used by the Rust firmware for small changes, such as a clock)
The Rust firmware (`rust/firmware/src/panel.rs`, rules in `rust/core/src/clock.rs`) uses a partial refresh when at most half the screen changed, a full refresh was done less than an hour ago, and fewer than 30 partial ones since. After a sleep it draws the old picture again from the time and battery it was drawn with, and uses it only if its hash matches the picture on the panel; otherwise it does a full refresh. Not yet checked over days, or in the cold.
Measured on this board (2026-11-29), BUSY time: full 3.86 s, partial 0.88 s (4.3 s and 1.19 s including reset, transfer and power off). User judged the framed area clean after 10 partial updates (one visual check, indoors; temperature range and long-term effect untested). Test: `pio run -d firmware -e partialtest -t upload`.
- Command values (forced temperature `E0 02`, `E5 6E`; window `91`/`90`) follow Seeed's [UC8179_Defines.h](https://github.com/Seeed-Studio/Seeed_GFX/blob/master/TFT_Drivers/UC8179_Defines.h), which showed no licence statement; the driver code is our own. A UC8179 datasheet has not been read.
- [Waveshare's precautions](https://www.waveshare.com/wiki/7.5inch_e-Paper_HAT_Manual) for a 7.5" panel (not confirmed to be this one): full refresh after several partial ones or the image can be damaged; refresh interval of at least 180 s recommended; at least one refresh every 24 hours.

### Grey levels (trial, 2026-12-22)
The panel shows 4 grey levels with waveforms loaded into the controller's registers, as TRMNL's
firmware does since 1.6 ([its blog post](https://trmnl.com/blog/custom-luts)). `panel grey` on the
USB console draws four bands, white to black, with waveforms of our own (`Panel::show_grey`): the
pixel's bits in the 0x10 and 0x13 buffers pick one of four tables; each clears, drives to white,
then pushes toward black for 0, 4, 10 or 24 frames (arguments: `panel grey W L D B VCOM`).
- On this board: the owner saw 4 distinct shades. BUSY 1.87 s, 2.3 s in all, at room temperature.
  Not tried cold, nor checked for ghosting or over time.
- This first trial's waveform was not DC balanced, and its VCOM (0x82 = 0x26) a guess. The one
  in use now is balanced, with VCOM 0x00: [grey.md](grey.md).
- GxEPD2_4G has 4-grey tables for this panel (GDEY075T7), but no licence, so none were copied.
- Not used for drawing yet: frames, the draw API, PNGs and the emulator are 1 bit.


```
/firmware/      C++ firmware (current device; replaced by the Rust one)
/rust/core/     portable Rust: drawing, fonts, slots, formats (iCal, JSON, PNG...), settings rules
/rust/...       Rust firmware (to come, phase 1 of plan.md)
/tests/         C++ host tests and PC renderer
/tools/         font generator, setup scripts
/docs/          this file, plan, app contract, script languages, api.md
/rust/esp/      setup for building the firmware (env.sh)
/docs/experiments/   trials and measurements with results: languages, battery
later: /editor/ (browser editor and preview), /flasher/
```

## 7. OpenDisplay (thin-client standard to target)

Preference: stick to an open standard; not TRMNL BYOD (commercial platform; the kit needs a paid BYOD license for the plugin catalogue).

- OpenDisplay = open standard + open firmware: **senders** render images, **receivers** display them; BLE GATT service `0x2446`, optional Wi-Fi LAN. Open Home Foundation collaboration partner (May 2026). Home Assistant's integration is BLE-only as far as seen; the Seeed kits are BLE only.
- OpenEPaperLink (OEPL) is an older, shelf-label-origin ecosystem with overlapping community; related but not the same. Only add compatibility on request.
- Do **not** confuse with `peetzweg/opendisplay` (Mac-to-iPad desktop extension over TCP 9000).
- Spec pages (read these; summaries below came via a small model, so verify opcodes and byte layouts against the pages):
  - https://opendisplay.org/protocol/index.html
  - https://opendisplay.org/protocol/ble-flow.html (BLE + LAN transport)
  - https://opendisplay.org/protocol/basic-standard.html (marked work in progress, "may change")
  - https://opendisplay.org/protocol/reference-firmware-variants.html
  - https://opendisplay.org/protocol/display-data-format.html

### Two LAN models (docs do not explain the split)
1. **Reference firmware:** device = TCP server, port 2446; client connects; mDNS `_opendisplay._tcp`, host `OD<chipid>`; one client at a time; frame = 2-byte LE length + payload (1-4096 bytes, same as a BLE write).
2. **Basic standard:** display = TCP client; discovers server via mDNS; sends Image Request with battery %; server replies New Image with poll_interval; different framing (version byte, CRC16-CCITT, up to 8 KB). Fits deep-sleep battery use.

**Decision:** implement model 1 first (matches shipping firmware); keep the receiver code separable so model 2 can be added.

### Receiver essentials for 800x480 mono
- Pixel format (scheme 0): 1 bpp, 8 px/byte, **1 = white, 0 = black**, MSB leftmost, row-major; 100 bytes/row, 48,000 bytes.
- Upload: start `0x0070` -> data `0x0071` chunks (~1000 B on LAN, each acked) -> end `0x0072` (optional refresh mode: 0 full, 1 fast) -> `0x0073` success / `0x0074` timeout (~60 s).
- Optional, skip first: zlib compression (window_bits=9), partial region `0x0076` for 1 bpp.
- Config opcodes `0x0040-0x0045` and the Flex YAML/TLV config: skip; use own config page.
- Auth (rechecked 2026-11-29, via a page summary): in model 1 it is optional. A `security_config` packet holds a 16-byte AES-128 pre-shared key and an enable flag (all zero = off); handshake `0x0050` with AES-128-CMAC, encrypted commands use AES-CCM ([ble-flow](https://opendisplay.org/protocol/ble-flow.html)). The basic-standard page describes none.
- Same recheck: model 1 is a server app, model 2 a display app. Model 2 sends battery percent (0xFF = mains) and RSSI and receives a poll interval; its page is marked work in progress. None of the four pages read says which senders use which model.
- Wake/sleep behaviour is unspecified. Server mode keeps the radio on; fine on USB power, poor for battery.
- Open check: does any existing sender (e.g. `py-opendisplay`) support LAN, or is BLE the only practical path?

## 8. Open questions / next steps

Superseded for ordering by [plan.md](plan.md) (2026-12-01); the history below is kept.


Done: schematic pin map, flash/PSRAM check, panel and button bring-up, Lua host + `render()` + draw API with PC preview, weather connector (Open-Meteo, adapted from crosspoint-reader).

1. Done: settings page on a short press of Select (QR code of the IP URL; presses over 1.5 s are ignored); read-only web interface with `/`, `/screen.png`, `/status.json`, `/slots.json`, `/api.md`. Sample the buttons, do not use edge interrupts: GPIO3 fired 5 interrupts on one release (observed 2026-11-28), which broke the first, interrupt-based version. Done: location and Wi-Fi changes from the web page, protected by the access code; access point (Up on the settings page, or hold Select 3 s), WPA2 with a new name and 10-character password each time, closes after 10 minutes without changes. User reported that a phone joins it and opens the page (2026-11-29). Stop mDNS before any Wi-Fi mode change: leaving it running crashed the board (observed 2026-11-29). To do: automatic access point when no saved network is reachable (proposed, not agreed); getting the position from a phone (browser geolocation needs HTTPS; pasted coordinates are done; a hosted HTTPS helper page that returns the position is still an option; a place-name search using Open-Meteo geocoding was built and then removed on 2026-11-29 at the user's request, for privacy, so agree before adding anything that sends user data to another service); also hold gesture, Up/Down actions, firmware version on the page (section 5).
2. Deep sleep between updates; wake on buttons. Built in the Rust firmware ([sleep.md](sleep.md)).
3. Script staging and last-known-good copy (needed once scripts can be uploaded); a watchdog for long C calls.
4. iCal connector (`cal.events`).
5. OpenDisplay receiver (model 1) filling `img.*`.
6. Editor, WASM preview, `/api.md`, `/check`, token auth.
7. Flasher page.
8. Decide Lua vs MicroQuickJS with the three-layout test.
9. Choose a licence for this repo.

Smaller: confirm the bring-up picture matches exactly (border, 1 px stripes); external flash (U5) did not respond; Lua 5.4.9 is available (5.4.8 vendored).

## Firmware language (Rust, agreed 2026-11-29)

The user would rather use Rust or pure C than C++, and asked for a Rust trial first. [It](experiments/2026-11-29-language-trials/rust-trial/README.md) passed on the board: sandboxed C Lua called from Rust, panel refresh, Wi-Fi, network time, HTTPS (see its README for results and what was not tried). The user agreed to port to Rust; the C++ firmware stays until Rust matches it. Done: `rust/core` (drawing, fonts, slots, JSON, PNG, button, weather parser, settings and web rules, pages, calendar reader; no dependencies, `unsafe` forbidden), with ported tests and random-input comparison against the C++ (same results on three sets of about 99,000 cases each after the last fix). Not ported: script host, anything on hardware. The C++ calendar work is paused: parser (`ical.cpp`, host tests, repeat dates compared with python-dateutil), setting, fetch and viewing lock are written and pass host tests; events are not yet drawn by `weather.lua` and the web page has no calendar form. Agreed split either way: common, heavy or sensitive work is built in and fills slots; Lua is for choosing and drawing.

Calendar privacy design: address never shown or logged; accepted only over the access point or USB; with a calendar set, `/screen.png` (main screen) and `/slots.json` need the device code.

## WASM app engine (idea from the user, 2026-11-29; to be tested)

Apps (Lua with a layout, a thin client, anything else) as WebAssembly modules on a small Rust host exposing drawing, slots, network and buttons, so interpreters and apps can be swapped, possibly without reflashing, and the browser could run the same module for preview. Recommended, subject to a board test of Lua inside WAMR. Findings (from search results and READMEs, nothing run): Lua's setjmp/longjmp needs wasm exception handling ([spike](https://github.com/YamiDaisuke/fes/issues/2)); [wasmi](https://github.com/wasmi-labs/wasmi) lists it as not yet supported and has fuel metering; [WAMR](https://github.com/bytecodealliance/wasm-micro-runtime/blob/main/doc/build_wamr.md) supports only the legacy form, only in the classic interpreter, and has instruction metering; speed on the ESP32-S3 is unmeasured. Needs per-app permissions: an app that gets both private data and the network could send the data anywhere, so that needs explicit approval. If Lua in WASM is too slow, keep Lua native and use WASM for other apps. Draft contract (2026-11-29): [app-contract.md](app-contract.md). Agreed direction: the host provides building blocks and apps carry protocols, through named, versioned capabilities; an app is one module with `ot_fetch` (network, no slots) and `ot_draw` (slots, no network), each run in a fresh instance, with data flowing one way; waking, permissions, privacy and the middle button stay with the host. Later the same day: many apps; a scene is an app, a script if used, and settings, switched by the host (apps keep their own internal views); read-only shared values; a library of packages identified by SHA-256 hash, loaded and unloaded by URL; new code needs a button press. Apps receive no button presses and draw runs keep no storage (user agreed). Buttons: scene screen top/bottom = previous/next (refresh if only one scene), middle short = settings, hold = access point; settings page top = access point, middle = back; approving new code = hold top, other buttons cancel. Contract draft 6 (user agreed to add): server apps (`serve/1` pages on their own ports, or `listen/1`) need permanent power and keep their data; landing page public and `/admin` behind the device code (the user did not explicitly choose code over password); OpenDisplay's two LAN models are the reference apps. TRMNL support is not wanted; the user raised it only to ask whether the design can adapt as protocols change.

### WebAssembly trial result (2026-11-29, on the board)

Lua inside WAMR works and is contained (identical picture, errors and limits behave) but is too slow: the weather layout took 5.0 s against 46 ms native, over the 1 s target. See [the trial](experiments/2026-11-29-language-trials/wasm-trial/README.md). What the engine design does next is not yet decided; the proposal is a native Lua engine behind the same capabilities, with WebAssembly kept for compiled apps once their speed is measured.

### Script language direction (2026-12-01)

Leaning to **native Lua only on the device; no WebAssembly runtime for now.** A
passive display has no practical need for compiled apps, and the protocols it
talks to change slowly enough that firmware updates can carry new built-in
modules. Capabilities stay language-neutral, so WebAssembly could be added later.
Common and heavy work (JSON, time, text fitting, QR, images) goes in built-in
Rust modules loaded with `require`. Berry was tried and not chosen
([the Berry trial](experiments/2026-11-29-language-trials/berry-trial/README.md)); other languages compared in
[script-languages.md](script-languages.md). NodeMCU was checked: a reference for
module choices, not a base (whole firmware, trusted scripts, no sandbox found).

Where code goes (agreed 2026-12-01, refined the same day): **Lua by default** for
protocols, service glue and layouts. **Rust in `rust/core`** only for very common
standards that cost too much in Lua (JSON, XML tokenising, iCal, QR, images) and
for what the host must own (secrets, private data, time, fonts), each behind a
build-time switch so the core stays lean. A Lua package measured too slow moves
to Rust; one tested Rust implementation per heavy format is easier to sustain
than ports in two languages. Revisit WebAssembly only if new heavy parsers keep being needed or
outside developers ask to ship compiled modules.

## 9. Working style notes

Terse and iterative. Concrete recommendations over open lists. Claims should be sourced and not overstated; flag anything unverified. Prefer low-complexity, one-way logic in code.

## 10. Sources consulted

- Seeed TRMNL kit page: https://www.seeedstudio.com/TRMNL-7-5-Inch-OG-DIY-Kit-p-6481.html
- Seeed Arduino cookbook for the kit: https://wiki.seeedstudio.com/ogdiy_kit_works_with_arduino
- Seeed TRMNL guide: https://wiki.seeedstudio.com/ogdiy_kit_works_with_trmnl/
- TRMNL flashing mode help: https://help.trmnl.com/en/articles/11936721-put-your-trmnl-in-flashing-mode
- Espressif USB Serial/JTAG and boot-mode docs (docs.espressif.com)
- tablo: https://github.com/pavellunev/tablo
- FrameOS releases: https://github.com/FrameOS/frameos/releases
- MicroQuickJS: https://github.com/bellard/mquickjs
- OpenDisplay protocol pages (section 7)
