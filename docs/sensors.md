# Sensors and the sensor log

**Status, 2026-12-05:** built into the Rust firmware, with host tests, and tried on the board on USB
power only ("Tried on the board"). No room sensor has been connected.

Rules: `rust/core/src/sensorlog.rs`, `room.rs` and `fetchplan.rs`. Device side:
`rust/firmware/src/sensors.rs` and `main.rs`.

## What is read

| Reading | Note |
|---|---|
| Battery voltage | through the divider, switched on only for the reading |
| Panel temperature | the panel controller's (UC8179) own sensor: whole degrees, ± 2 °C, -25 to 50 °C. Away from the chip and the radio, so nearer the room's. Read in about 170 ms without powering the panel on ([CONTEXT.md](CONTEXT.md), "Temperature sensing"). Other panels: [epaper-temperature.md](epaper-temperature.md) |
| Chip temperature | the ESP32-S3's own. Not the room's: Espressif advises against that use ([CONTEXT.md](CONTEXT.md), "Temperature sensing"). See "How the chip cools" |
| Room temperature and humidity | only with a sensor you fit, and turned on |

## The log

- One reading at least every **60 minutes** on battery, **15 minutes** on mains (`sensors every
  MINUTES`, 1 to 1440, `off`, or `default`). On battery each reading may wake the board and redraw a
  screen that shows it; on mains it costs nothing that matters. More often than 15 minutes would
  fill the log in days: the panel reads whole degrees, so most readings would repeat.
- Every wake takes one, before Wi-Fi starts. If nothing else wakes the board in time, it wakes for
  the reading alone: no Wi-Fi, layout or refresh (the panel's controller is woken only to read its
  temperature), then sleep again. Such wakes cost charge; how much is
  not measured. Each takes about 1 s, mostly starting up (below).
- If the screen shows readings, that wake draws the screen too, and refreshes the panel only if the
  picture differs.
- Quiet hours do not stop readings (they use no Wi-Fi). With an empty battery it looks once an hour.
- Each line: time (UTC), battery volts, chip temperature, room temperature and humidity, why it was
  read (`start`, `timer`, `button`, `sensor`, `awake`), how long the board was awake before the
  sleep that ended, how long since Wi-Fi was on (`wifi_off_s`: 0 while it is, empty if not since
  the reset), and the panel's temperature (`panel_celsius`, last, so that older tools still read
  the rest). Wi-Fi warms the chip, so `wifi_off_s` says how far to trust its temperature.
- Each reading takes 20 bytes in flash (18 before the panel's temperature was added). Readings
  stored before that are still read, with no panel temperature. If the log has to shrink, the
  chip's temperature is the one to drop (owner, 2026-12-13).
- Readings wait in RTC memory and are written to flash six at a time (at once with a low battery).
  A reset or power cut loses those waiting. `sensors save` on the USB console writes them now;
  `flash.sh` sends it before flashing (an awake device only: a sleeping one has no console).
  Flash keeps the last 1500 or so: about 15 days at
  one every 15 minutes, two months at one an hour. The daily summary keeps the days for longer.
- Download: `http://opentabula.local/sensors.csv`, or `sensors log` on the USB console. Anyone on
  your network can read it, as they can `status.json`; button wakes in it show when someone was there.
  Nothing is sent anywhere.

## The daily summary

- One line per local day: the temperature's low, high and mean (the room sensor's, else the
  panel's; never the chip's), mean humidity with a room sensor, the battery at the end of the day,
  and how many wakes (`rust/core/src/dailylog.rs`).
- Made from the readings, not counted as they come: when the device sees a new day it summarises
  each finished day not yet stored, while its readings are still in the log (about two months). So
  a first run fills in the days already logged, and a reset loses only the readings that were
  waiting in memory. Days follow the time zone from the forecast; without one, UTC.
- 17 bytes a day, kept for about 15 months (5 chunks of 92 days, the oldest reused).
- Download: `http://opentabula.local/sensors-daily.csv`, or `sensors days` on the USB console.
- For widgets: `slot("sensors").days` (below). The web page shows it with "by day, all kept".
- Days before 2026-12-13 have no temperature: the panel's was not logged then.

## Graphs

- The web page draws the log: battery, panel temperature, chip temperature (readings with Wi-Fi on
  marked red), room temperature and humidity. Pointing at a chart, or touching it, shows the nearest
  reading and its time beside the title. Drawn in the browser from `/sensors.csv`. (A chart of the
  chip temperature against the time since Wi-Fi was on was removed on 2026-12-13, now that the
  panel gives a better temperature; "How the chip cools" below keeps what it showed.)
- The `clock`, `now` and `status` widgets add the temperature inside (`slot("sensors").temp`) where
  they have room, with a setting "Show the indoor temperature", on by default. The ready-made screen
  "Indoors and out" draws two days of it beside the weather. A screen that shows a reading is drawn
  again with each new one (by default hourly on battery, every 15 minutes on mains), and refreshed only if the picture changed.
- On the panel, the `sensors` widget draws the last two days of one reading, in 15-minute steps,
  its highs and lows labelled. Readings taken less often (hourly on
  battery) are joined by straight lines; a gap of more than 3 hours stays a gap. The panel
  controller reads whole degrees, so its line moves in steps of one degree:
  by default `temperature` (the room sensor's, otherwise the panel's), or `battery`, `panel`,
  `chip`, `room` or `humidity`.

## For widgets

- `slot("sensors")`: `temp` (°C), the room's temperature as best known: the room sensor's if one
  answers, otherwise the panel controller's, never the chip's; `temp_from` (`room` or `panel`, empty
  if neither); `panel_temp`, `chip_temp` (°C), `battery_volts`, `battery_percent`, `battery_days`,
  `battery_days_from` (see [sleep.md](sleep.md#days-left)), `powered` (on USB or mains power), `wifi_on`,
  `wifi_off_s`, `read_at` (`HH:MM`), `history` (48 hours in 15-minute steps, 192 of them, with
  `step_minutes` 15 and `step_hours` 0.25: `temp`, `volts`, `panel`, `chip`, `room`, `humidity`;
  each step the mean of its readings, a straight line between readings up to 3 hours apart,
  `false` where there is no reading), and `days` (the 30 days
  before today from the daily summary: `low`, `high`, `mean` in °C, `volts`, `count`; `false` for a
  day with nothing). The `sensors` widget's "30 days" period draws `days`.
- `slot("room")`: `temp` (°C), `humidity` (%), `read_at`; nil without a sensor that answers.

Sources, which can use the network, cannot read slots. The web page shows the same readings.

## Room sensor (optional, no sensor tried)

- Supported: Sensirion SHT4x (address 0x44) and Aosong AHT20 (0x38), on a breakout board with its own
  pull-ups.
- Wiring: SDA to GPIO41 and SCL to GPIO42 (header J4, not fitted on the board), power and ground from
  an always-on 3.3 V point. Which J4 pin is which, and where to take power, check against Seeed's
  schematic before soldering.
- Turn on with `room on` on the USB console; off by default, and then the pins are left alone.
- The SHT4x handling follows
  [Sensirion's datasheet](https://sensirion.com/resource/datasheet/sht4x) (version 7.3, sections 4.4
  to 4.6). The AHT20 handling follows the open-source
  [aht20-driver](https://docs.rs/aht20-driver/latest/src/aht20_driver/lib.rs.html) crate; its
  datasheet was not read.
- Cost in firmware: about 12 KB of the 2.33 MB image (a build with the driver stubbed out, compared).

## I²C scan (`i2c`)

To see what answers on a bus, and to look for one that is not on the v1.0 schematic: boards from
2025/11/21 have the SY6974B charger, controlled over I²C (0x6B in Zephyr's binding), which could
say whether USB power is there if its bus reached the ESP32-S3. It does not: the
[v1.2 schematic](https://files.seeedstudio.com/wiki/Epaper/EE04/XIAO_ePaper_Display_Board_EE04_SCH_V1.2.pdf),
found later, takes its lines only to pull-ups (docs/CONTEXT.md). The scan stays useful for sensors on J4.

- `i2c scan`: the room sensor's bus on J4 (SDA GPIO41, SCL GPIO42), with the I²C peripheral.
- `i2c pins`: which free GPIOs read high against the chip's pull-down, so something holds them up:
  an I²C pull-up (a few kΩ), or a chip driving them. Expected: GPIO0, held up for the XIAO's BOOT
  button; perhaps GPIO21, the XIAO's user LED (not checked).
- `i2c scan SDA SCL`: two of those pins, by hand. Only lines held up by the board are scanned,
  since a floating line could read as an answer from every address; they are only ever pulled
  low or let go, never driven high, and are left as inputs without pulls afterwards.
- Free pins (`opentabula_core::i2cscan::FREE_PINS`): 0, 8, 14 to 18, 21, 45 to 48. Not the
  panel, buttons, battery, J4, USB, SPI1, console, flash or PSRAM.
- Each address from 0x08 to 0x77 is sent with nothing after it (a write of no bytes, as
  ESP-IDF's `i2cdetect`), which chips do not take as a command. Common chips are named, as a
  guess: 0x38 AHT20, 0x44 SHT4x, 0x6B SY6974B charger, and a few more.

Results:

| Board (charger U1) | `i2c scan` | `i2c pins` | Other buses found |
|---|---|---|---|
| The owner's (U1 not read yet), 2026-12-23 | nothing answers (no room sensor fitted) | GPIO0 only, twice | none |

So on this board no charger bus was found on the free pins, as the v1.2 schematic says. `i2c scan SDA SCL` has not been tried on a pair.

## Fetching only what is shown

The firmware notes what the screen reads when it draws it.

- **Forecast:** a source like the others (`open-meteo.lua`), every 30 minutes while the scene on
  screen has it. The device takes its time zone from the forecast's data, so a device whose scenes have no
  forecast keeps the last time zone it had (none, on a new device).
- **Calendar:** fetched only while something shows it, every 30 minutes by default
  (`calendar every MINUTES`, 15 to 1440). With a long interval it is marked out of date after twice
  the interval.
- If a widget fails to draw, everything is fetched, since it may not have got as far as reading.
- A button refresh or the `fetch` command asks the calendar and the scene's sources.

## Tried on the board

2026-12-05, on USB power:

- 28 wakes for a reading alone (`sensors every 1`, `sleep test 1`), about 61 s apart. None used
  Wi-Fi or refreshed the panel. Then the forecast fell due, the board woke fully, fetched it, and
  left the panel alone because the picture was the same. `sensor_wakes` counted them and
  `/sensors.csv` had one line for each.
- Readings reached flash six at a time.
- `room on` with nothing connected: "none answers", no hang.
- A clock-only screen put the next forecast at about 03:30. The fetch itself was not waited for.
- The `sensors` widget on the panel, with one reading. The web graphs only in a browser on the PC,
  with made-up data.

## How the chip cools

From the 28 wakes above. The owner put the room at about 27 °C on a hot day; no thermometer was
beside the board. USB stayed plugged in with the battery near full, which may add heat. Readings
moved in steps of 1 °C.

| Time since Wi-Fi was on | Chip temperature |
|---|---|
| 0 (Wi-Fi on, a few minutes after flashing) | 40 °C |
| 52 s | 34 °C |
| 2 min | 32 °C |
| 3 min | 31 °C |
| 5 to 7 min | 30 °C |
| 8 to 27 min | 29 °C |
| 28 to 29 min | 28 °C |

- Within 1 °C of the last reading after about 8 minutes asleep; still creeping down at half an hour.
- Awake with Wi-Fi again, it read 32 °C after 25 s and 34 °C after 55 s.
- One run, at one room temperature. It does not say how far the chip sits from the air around it.

## Time awake for a reading

`last_awake_ms` was 124 ms, but it leaves out starting up. The log's clock already read about 0.9 s
when the program began, so a wake for a reading is about 1 s. Where the 0.9 s goes was not broken
down; the PSRAM memory test at start is a likely part. Things to try are in
[sleep.md](sleep.md), "Measuring".

## To try on the board

- On the battery alone.
- The chip and panel temperatures against a thermometer.
- A calendar-only screen: one forecast a day, the calendar at the chosen interval.
- The panel's `sensors` widget with two days of readings.
- A real SHT4x or AHT20 at J4.
