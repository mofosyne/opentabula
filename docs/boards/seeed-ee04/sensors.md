# Sensors on this board

What is there, and what was tried. How the firmware reads and logs is in [sensors.md](../../sensors.md).

## Temperature sensing (schematic check, 2026-12-01)

From the v1.0 driver board schematic (sheets 3 to 6); nothing here tried on the board.

- **No sensor chip** on the driver board.
- **The NTC is battery safety only:** pin 2 of the battery connector J3 goes to the
  charger U1 (ETA6003) NTC pin through R21 6.8k / R22 47k. It is not wired to the
  ESP32-S3, and the ETA6003 has no data link, so firmware cannot read it. Boards
  from 2025/11/21 use the SY6974B charger instead, whose data lines are not wired to
  the ESP32-S3 either ([hardware notes](hardware.md)).
- **"Touch Connector" (I²C)** is in the block diagram but on no sheet; probably not
  on this board. The XIAO's I²C-labelled pins are taken: D4 (GPIO5) is button 3,
  D5 (GPIO6) is ADC_EN.
- **Free pins for an external sensor:** GPIO41 and GPIO42 (RX1/TX1) go only to J4,
  a 2-pin 2.54 mm footprint marked not fitted, so a header there could carry I²C
  (3.3 V and GND from elsewhere). D9 (GPIO8) is not connected on the driver board.
  GPIO39/40 are SPI1 chip selects for the font chip (not fitted) and the flash
  (did not respond, see [hardware.md](hardware.md)).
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
  Other panels and boards: [epaper-temperature.md](../../epaper-temperature.md).
- **Idea (user, 2026-12-01): an external I²C sensor read from Lua** as a showcase
  app, for example indoor against outdoor temperature with the chart library.
  Proposed instead (2026-12-01): a built-in `room` connector, since power and pins
  belong to the host and sensing is a side feature; Lua drivers deferred. See
  [app-contract.md](../../app-contract.md), "Sensors" and "Waking and power". Deep sleep
  is to be implemented (user); built 2026-12-05 ([sleep.md](../../sleep.md)).

## I2C scan

To see what answers on a bus, and to look for one that is not on the v1.0 schematic: boards from
2025/11/21 have the SY6974B charger, controlled over I²C (0x6B in Zephyr's binding), which could
say whether USB power is there if its bus reached the ESP32-S3. It does not: the
[v1.2 schematic](schematic-v1.2.pdf),
found later, takes its lines only to pull-ups ([hardware.md](hardware.md)). The scan stays useful for sensors on J4.

- `i2c scan`: the room sensor's bus on J4 (SDA GPIO41, SCL GPIO42), with the I²C peripheral.
- `i2c pins`: which free GPIOs read high against the chip's pull-down, so something holds them up:
  an I²C pull-up (a few kΩ), or a chip driving them. Expected: GPIO0, held up for the XIAO's BOOT
  button; perhaps GPIO21, the XIAO's user LED (not checked).
- `i2c scan SDA SCL`: two of those pins, by hand. Only lines held up by the board are scanned,
  since a floating line could read as an answer from every address; they are only ever pulled
  low or let go, never driven high, and are left as inputs without pulls afterwards.
- Free pins (`FREE_PINS` in `rust/firmware/src/board.rs`): 0, 8, 14 to 18, 21, 45 to 48. Not the
  panel, buttons, battery, J4, USB, SPI1, console, flash or PSRAM.
- Each address from 0x08 to 0x77 is sent with nothing after it (a write of no bytes, as
  ESP-IDF's `i2cdetect`), which chips do not take as a command. Common chips are named, as a
  guess: 0x38 AHT20, 0x44 SHT4x, 0x6B SY6974B charger, and a few more.

Results:

| Board (charger U1) | `i2c scan` | `i2c pins` | Other buses found |
|---|---|---|---|
| The owner's (U1 not read yet), 2026-12-23 | nothing answers (no room sensor fitted) | GPIO0 only, twice | none |

So on this board no charger bus was found on the free pins, as the v1.2 schematic says. `i2c scan SDA SCL` has not been tried on a pair.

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
[power.md](power.md#measuring).

## To try on the board

- On the battery alone.
- The chip and panel temperatures against a thermometer.
- A calendar-only screen: one forecast a day, the calendar at the chosen interval.
- The panel's `sensors` widget with two days of readings.
- A real SHT4x or AHT20 at J4.
