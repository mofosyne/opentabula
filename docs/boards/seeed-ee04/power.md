# Power and sleep on this board

What was tried and measured. The rules are in [sleep.md](../../sleep.md), the battery's discharge in the
[drain test](../../experiments/2026-12-20-battery-drain/README.md).

## Probing the USB data lines (`usbprobe`)

Reads whether the data lines show a charger, without changing the board. The firmware does this
by itself (see [When it sleeps](../../sleep.md#when-it-sleeps)); the command is for looking at the readings.
For a few milliseconds the USB peripheral lets go of D+ (GPIO20) and D− (GPIO19); they are read
with the chip's own pulls and D+ driven, then given back. The logic is in `rust/core/src/usbprobe.rs`:

| Code | Reads as |
|---|---|
| `h1 l0` (D− follows D+) | D+ and D− shorted: a BC 1.2 charger (at most 200 Ω between them) |
| `d1x` or `dx1` | a line held high against a pull-down: a charger driving the lines, Apple-style |
| `u00` | both pulled down: a computer or hub, or a charger holding them low (a hint only: 15 kΩ against about 45 kΩ is near the threshold) |
| `d00 u11 h0 l1` | nothing on the lines: battery alone, a cable without data wires, or a charger leaving them open |

- `usbprobe now`: once, at once. With a computer on the port the console goes for a moment;
  the answer is also on the Log tab.
- `usbprobe on`: with each battery reading while no computer is seen, logged when it changes;
  `usbprobe off`; `usbprobe` alone says the last answer. Lost on a reset or sleep.
- To try a charger: on the computer, `sleep never` and `usbprobe on`; move the cable to the
  charger; read the Log tab (`/log.txt`) over Wi-Fi. Then `sleep auto` again.

The registers were checked against ESP-IDF's definitions. Tried on the board, 2026-12-23:

| On the port | Reading | |
|---|---|---|
| A computer | `d00 u00 h0 l0` | twice; the console came back within 6 s, no restart |
| BAUHN wall outlet, USB-A socket | `d00 u11 h1 l0` (shorted) | the same for 2.5 minutes |
| BAUHN wall outlet, USB-C socket | shorted | the same for 90 s |
| Crest wall outlet, USB-A socket | `d00 u11 h0 l1` (nothing) | charging, 4.21 V; the same for 90 s |
| Nothing (battery) | `d00 u11 h0 l1` (nothing) | |

The two USB-A sockets were tried with the same cable, so the difference is the outlet's. "Shorted"
therefore means a charger, but "nothing" does not mean battery: the Crest outlet reads the same as
no cable. The voltage does not settle it either: with a nearly full battery it fell from 4.21 V to
4.17 V within about two minutes, still plugged in.

Used by the firmware, the same day, with a pretended 3.99 V: asleep, then plugged into the BAUHN
outlet and woken with a button, it saw the charger 0.3 s after the wake and stayed awake ("on
mains power"). Unplugged, it noticed within 30 s and slept 90 s later.

Waking by plugging in, no button, the same day:

| Plugged into | Result |
|---|---|
| A computer | woke ("usb") and connected |
| BAUHN wall outlet | woke, saw the charger after 10.3 s, was on Wi-Fi with a fresh forecast after 17 s, and stayed awake |

Not tried: a charger noticed on a timer wake, a computer that is itself asleep, other computers
and hubs (the pull-down of one is near the chip's threshold), and the current drawn asleep.

Chargers that leave D+ and D− open (some USB-C ones) and cables without data wires read as nothing, and
count as battery power.

## The power pin check

Tried 2026-12-24 on pins that have resistors: GPIO0 (held up) read as power, GPIO6 (100 kΩ to ground)
as no power, and GPIO8 as bare, five times each. The [divider itself](README.md#1-usb-power-pin) was not
tried.

## The battery voltage says little

From this board's logs: plugged in and full it *fell*, 4.154 to 4.124 V in 14.6 hours; on battery and
awake it stayed between 3.89 and 3.91 V for about four hours; asleep it should change by about 0.1 mV an
hour (calculated). Only a sudden rise says something, that charging began, and not when it was unplugged.

## Tried on the board

On USB power, 2026-12-05, with `sleep test` (sleeps of 15 to 40 s unless said):

- Sleeping and waking on the timer. A computer on USB otherwise kept it awake.
- A wake with nothing to fetch: about 3.1 s awake (`last_awake_ms`, without the bootloader), and the
  panel not refreshed because the picture was the same.
- New firmware on trial (forced by marking the boot selector) did not sleep; it was kept after about
  60 s, then slept, woke and was not rolled back.
- The settings page held it awake and closed itself after 10 minutes unused.
- With pretended voltages: the low mark, then the empty state after about 60 s, its screen, and two
  wakes without Wi-Fi.
- Quiet hours: a wake inside them skipped Wi-Fi.
- A source: the project's sample feed on the News screen was fetched, and was still drawn after two
  wakes, without being fetched again before it was due.
- One sleep of its own length (about 22 minutes): woke on the timer, fetched the forecast, still
  drew the news, and did not refresh the panel because the picture was the same.
- Wakes for a sensor reading alone, 28 in half an hour: no Wi-Fi, no panel refresh
  ([sensors.md](sensors.md)).

Unplugged from the computer, 2026-12-05: a physical button woke a sleeping board (which button was
not noted). It joined Wi-Fi and, with the battery reading 4.12 V, stayed awake in `auto` as "on
mains power", as the rule then was.

On the battery alone, 2026-12-11 to 12, about 29 hours (unplugged about 18:45 Melbourne time, a
board flashed an hour before with the forecast as a Lua source; from `sensors.csv` and
`status.json`):

- It woke on the timer every 30 minutes, for the forecast source, and was awake 11 to 14 s each
  time, Wi-Fi included. 45 timer wakes since the start, none from a button.
- Quiet hours (23:00 to 06:00) both nights: no Wi-Fi from the last wake before 23:00 until 06:00
  (`wifi_off_s` grew to 26,132 s), hourly wakes for a sensor reading alone of about 0.1 s, and a
  wake at midnight to redraw the date. They fell at the right local hours, so the time zone was
  kept across the sleeps.
- After it, the forecast source's status was `ok`.
- The battery read 4.106 V when unplugged and 4.084 to 4.094 V for the rest. That is too flat to
  estimate battery life from.

**A fault found and fixed:** the version first published (commit `4e47731`) could read the battery
before the voltage divider had settled, because a one-tick delay may end at once. A missing or low
reading could then keep a battery device awake. The reading now waits 30 ms.

Unplugged from a computer at 4.16 V, 2026-12-23, without the voltage rule: it noticed within seconds and
slept about 90 seconds later.

## Not tried

- A whole charge from a charger that leaves the data lines open.
- What each of the three buttons does after waking the board.
- Midnight, event-end and daily redraws on the board (host tests only).
- The calendar carried across sleep, and a failed fetch backing off.
- The buttons and settings page while the battery reads empty.
- The low and empty voltages against a battery running down.
- Any measurement of current or charge.

## Measuring

Battery life depends on two numbers that nobody has measured on this board: the current while
asleep, and the charge of one wake. No estimate is given before they are.

**Setup.** Unplug USB: the charger and the USB port would otherwise feed the board. Put the meter
in the battery's positive lead (connector J3; pin 2 is the battery's thermistor, so check which
wire is which before cutting or splicing anything). The device then sleeps by itself in `auto`.

- **Best: a power profiler** that logs current over time and integrates charge (for example a
  Nordic PPK2, a Joulescope or an Otii). It can supply the board in place of the battery. Read the
  mean current across a long sleep, and select each wake to read its charge in mC or µAh.
- **A multimeter** can only give the sleep current. Its µA range drops enough voltage to brown
  the board out when it wakes, so bridge the meter with a switch or wire, wait for the device to
  sleep, then open the bridge. It cannot measure a wake.

**Which wakes to measure**, each several times, noting `last_awake_ms` for each:

1. forecast fetched, panel refreshed (the usual one);
2. nothing to fetch and the picture unchanged (data going out of date can cause this);
3. a failed fetch (network out of reach): likely the longest;
4. a button press, with the 30 seconds it stays up afterwards;
5. a wake for a sensor reading alone.

`last_awake_ms` starts when the program does: the bootloader, which checks the whole image on
each wake, comes before it and only the meter sees it. On the board the log's clock already read
about 0.9 s when the program began, against 124 ms awake for a sensor reading. If a wake's charge turns out high, things
to try, each measured: skipping that check on wake (`CONFIG_BOOTLOADER_SKIP_VALIDATE_IN_DEEP_SLEEP`,
needs a USB flash of the bootloader, and gives up some protection), skipping the PSRAM test at
start, and sleeping sooner after a button press.

Then: charge a day = sleep current × 24 h + wakes a day × charge of one wake.
