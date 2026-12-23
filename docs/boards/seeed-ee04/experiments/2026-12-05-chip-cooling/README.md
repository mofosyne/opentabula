# How the chip cools after Wi-Fi, 2026-12-05

**Question:** the ESP32-S3's own temperature sensor measures the chip, which Wi-Fi heats. How long after
Wi-Fi does it settle, so that a reading says something about the room?

## Setup

- The firmware as first built with the sensor log, on USB power. `sensors every 1` and `sleep test 1`: the
  board slept, and woke about every 61 s for a reading alone, without Wi-Fi. 28 such wakes.
- The owner put the room at about 27 °C on a hot day; no thermometer was
  beside the board. USB stayed plugged in with the battery near full, which may add heat. Readings
  moved in steps of 1 °C.
- The raw log is not in the repo; these are the figures noted at the time.

## Result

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

## What came of it

Since 2026-12-13 widgets show the panel controller's temperature instead: it is away from the chip and the
radio ([sensors.md](../../sensors.md)). Neither has been compared with a thermometer.
