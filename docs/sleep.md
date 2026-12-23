# Deep sleep

**Status, 2026-12-05:** built into the Rust firmware, and tried on the board mostly on USB power,
with a console test that makes it sleep anyway; on battery, only one button wake. One drain test
with the device kept awake has been run (2026-12-20, [drain test](experiments/2026-12-20-battery-drain/README.md)); battery life in
normal use, with sleep, is **not measured**.

Rules: `rust/core/src/sleep.rs`, `power.rs` and `redraw.rs` (host tests). Device side: `rust/firmware/src/sleep.rs` and
`main.rs`.

## When it sleeps

The device sleeps when nothing keeps it awake. These always keep it awake: new firmware on trial,
an update arriving or waiting, a question on the screen, the access point, the settings page,
server mode, a change from the web not yet applied, a button pressed in the last 30 seconds, and
the first 60 seconds after a reset or power-on.

Then the power decides:

| `sleep` on the USB console | Computer on USB | Charger that can be recognised | Neither seen |
|---|---|---|---|
| `auto` (default) | awake | awake | sleeps |
| `always` | awake | sleeps | sleeps |
| `never` | awake | awake | awake |

- **There is no USB power signal on this board**, and its charger is not wired to the processor
  ([schematics](CONTEXT.md#2-hardware-seeed-trmnl-75-og-diy-kit)). ESP-IDF sees a computer by its USB frames, and some
  chargers show on the USB data lines ([below](#probing-the-usb-data-lines-usbprobe)). They are looked
  at every 30 seconds while awake, when a computer goes, and on each wake; not in the first 10 seconds
  after a reset, when a computer may be connecting.
- **A board with a power pin is recognised by itself** (`rust/core/src/powerpin.rs`). None exists yet; one
  is [to be asked of Seeed](https://github.com/mofosyne/opentabula/issues/16): USB's 5 V through 100 kΩ to
  GPIO8, and 150 kΩ to ground ([how to add it by hand](boards/seeed-ee04/README.md#1-usb-power-pin)). With each power reading the pin is pulled low and let go, then high and let
  go. Resistors take it to their level at once and then it alone decides about chargers; a bare pin
  stays where it was left, and the data lines are used as above. The log says which, as `power pin:`.
  Tried on the board 2026-12-24 on pins that have resistors: GPIO0 (held up) read as power, GPIO6 (100 kΩ
  to ground) as no power, and GPIO8 as bare, five times each. The divider itself was not tried.
  Such a board also needs a wake on that pin, which is not written: nothing here can try it. Anything
  else wired to GPIO8 (D9) that holds it high would be taken for power.
- **A charger that leaves the data lines open counts as battery power.** It still charges the battery;
  the device sleeps, and is not always reachable. For a device that is always on such a charger, set
  `sleep never`: that also allows server mode. A low or empty battery is still minded.
- **The voltage is not used** (since 2026-12-23; before, 4.10 V or more counted as mains, which kept a
  full battery awake after unplugging, about 1.5 hours in the drain test). Its trend is no better, by
  this board's logs: plugged in and full it *fell*, 4.154 to 4.124 V in 14.6 hours; on battery and awake it
  stayed between 3.89 and 3.91 V for about four hours; asleep it should change by about 0.1 mV an hour
  (calculated). Only a sudden rise says something, that charging began, and not when it was unplugged.
- Unplugged, the device stays awake for another 90 seconds, so a computer that restarts does not
  send it to sleep or end server mode. Tried on the board 2026-12-23: unplugged from a
  computer at 4.16 V, it noticed within seconds and slept about 90 seconds later.
- The choice is kept in flash. It is set on the console only; the web page has no control yet.

## While asleep

- The radio and the panel's power are off. The picture stays on the panel.
- The web page, mDNS, server mode and page apps are not reachable. The USB port disappears.
- **To reach it:** press the middle button (settings page; on battery it closes after 10 minutes
  without a button, console line or change) or hold it (access point). With a computer on USB, any
  button wakes it and it then stays awake, so flashing needs no BOOT button.

## Waking

- A timer, set for the earliest of: the next source run (the forecast is one), the calendar, the moment data
  becomes out of date, and the next change that time alone brings (below). Never less than 30
  seconds, never more than a day.
- **Redraw without Wi-Fi:** at midnight, when one of today's events ends, and a day after the last
  panel refresh. The calendar is moved on from what was fetched: ended events leave, "tomorrow"
  becomes "today". The panel is refreshed at least daily, changed or not.
- Sources within their tolerance share one Wi-Fi session, and so does the calendar. The screen is
  drawn once, after them, and refreshed only if the picture differs from the one on the panel.
- The three buttons (GPIO 2, 3 and 5, low when pressed). Top or bottom switches saved scenes, or refreshes when there is only one. The next scheduled scene change is one of the wake times. A button that
  is held or stuck when the device goes to sleep does not wake it.
- On battery a failed source backs off (a quarter of its interval but at least 10 minutes, then
  its interval, doubling up to the longer of that and 2 hours), instead of retrying every 2
  minutes. For the forecast, every 30 minutes: 10, 30, 60, 120.

- **Plugging into USB**, for a computer or a charger that joins the data lines. Asleep, the chip holds
  D+ (GPIO20) high with its weak pull-up and D− (GPIO19) low; D+ going low wakes it, as a button
  does. It then gives a computer 10 seconds to connect before it reads the lines for a charger, and
  sleeps again if it finds neither. Finding either, on any wake, it fetches once, which puts it on
  Wi-Fi. If D+ is low already when it goes to sleep (still plugged in, to a
  computer that is itself asleep, for example), it is not watched until the next sleep. A charger
  that leaves the lines open does not wake it. What this draws asleep is not measured.
- **Sensor readings** have a schedule of their own, and may wake the board for a reading alone: see
  [sensors.md](sensors.md). What is fetched, and how often, depends on what the screen shows.

## Quiet hours

`quiet 23:00-06:00` on the USB console (`quiet off` ends it); none by default. In those hours a
device on battery that wakes by itself does not use Wi-Fi: the sources (the forecast
among them) wait for the end. The screen is still redrawn for the date and the calendar, and a button still fetches. Set on
the console only.

## Clock screens

A scene whose widgets read the hour or minute (`ctx.time("%H:%M")`, the clock widget's "Show
the time") is a clock. The device wakes for it with Wi-Fi off and redraws it:

| Power | Redrawn |
|---|---|
| USB | every minute |
| battery at 50 % or more | every 3 minutes |
| battery 25 to 49 % | every 15 minutes |
| battery under 25 %, or not known | hourly |

- The redraws land on whole multiples (14:00, 14:03; 14:00, 14:15), five seconds after.
- Each is a partial refresh (about a second) when it can be; a full one at least hourly and
  after 30 partial ones, so every half hour at one a minute. See docs/CONTEXT.md, "Partial
  refresh". Waveshare advises at least 180 s between refreshes: the battery terms keep to it,
  while every minute on USB is the owner's choice (2026-12-13), and its effect on the panel over
  time is not known.
- When the clock is slowed, the status line at the bottom of the screen says so.
- **The battery levels are first guesses.** The percentages now come from a measured curve
  ([drain test](experiments/2026-12-20-battery-drain/README.md)), but how long a battery lasts with a 3-minute clock has not been
  measured.

## The status line

One line of text across the bottom of the screen, drawn by the firmware over any scene, only
when there is something to say: a low or empty battery, or a clock slowed to save it. Nothing is drawn
otherwise, so a scene keeps its whole screen.

## The status bar

The status widget (`layouts/widgets/status.lua`), drawn by the firmware across the bottom row
over the scene: when the scene's first weather source last updated, the battery's
level (after a battery that fills with it, a USB plug when a computer is connected, or a mains plug on
other power) and about how long it has left ([Days left](#days-left)), and the credit that source's data asks for. Set with `statusbar press|always|off` on the
console, the settings page, or `/settings/status-bar`:

- `press` (the default): a short press of the top or bottom button on the main screen shows it.
  On USB power it goes after 60 s; on battery at the next redraw, so hiding it costs no refresh
  of its own.
- `always`: shown all the time.
- `off`: only the status line, for a low or empty battery or a slowed clock.

While the device is awake, plugging in or unplugging redraws it (within 30 s for a charger).

While the bar shows, each widget that reaches the bottom row ends a row higher and is drawn
again to that smaller box, so the scene needs no room left for it. A widget only one row high
there is covered instead.

The status line is drawn over the bar when it has something to say.

## Days left

The status bar says about how long the charge will last: "Battery 87% (2 months
left)". It is also `battery_days` in `status.json` and the `sensors` slot. `rust/core/src/lifetime.rs`
works it out:

- **From the settings** at first, with the same model and figures as the website's
  [battery page](https://mofosyne.github.io/opentabula/battery.html): the clock (if the screen
  shows the time, slowing as the charge goes down), the shortest fetch interval, the quiet hours
  and the sensor log. The current while asleep is a guess (200 µA), so this can be well off.
- **Measured**, once at least 2 days have passed and 5 % of the charge has gone since the battery
  last came off the charger (found in the sensor log): the model is scaled so that it would have
  taken as long as it really did. `battery_days_from` says which.

Shown on USB or mains power too, as how long it would last if unplugged; while it charges the
percent reads high, so the figure does too. The percent comes from one drain test's curve, which has flat stretches,
so the measured figure moves as it goes. Without the sensor log there are no readings to measure
from. Not yet tried over a full charge on the board.

## Low and empty battery

| Charge | Entered | What happens |
|---|---|---|
| low | 3.55 V or less | a small battery mark in the top right corner, and "Battery low: please charge" on the status line |
| empty | 3.40 V or less, twice, at least 60 s apart | the scene stays, with the battery mark and "Battery empty: please charge. Updates have stopped" on the status line; no scheduled Wi-Fi or refresh by button; it sleeps even when sleep is set to never, and looks again every hour |

- In the drain test, low came about 4 hours before empty while kept awake, at about 13 % left
  ([drain test](experiments/2026-12-20-battery-drain/README.md)). In normal use, which draws far less, that should be days (calculated).
- Each state is left only 0.08 V above where it was entered. A computer on USB, or a charger
  seen on the USB data lines, ends both.
- **The two voltages are first guesses**, not taken from a discharge of this battery.
- `battery test VOLTS` on the console pretends a reading (`battery test off` ends it). A
  computer does not count as power then; a charger seen on the data lines does.
  `status.json` has `charge`.

## Kept across sleep

- In flash, as before: settings and the sources' data sets, the forecast's among them (which
  also gives the time zone).
- In RTC memory (6 KB), which a reset or power cut empties: the schedule, a hash of the picture on
  the panel, the time zone, wake counts, and the calendar. If it does not fit, it is left out and
  fetched again on the next wake.
- **The calendar is written to flash only if the owner turns that on** (settings page, or
  `calendar keep on` on the console; off by default). Then it outlasts a reset or power cut and shows
  without the network, but anyone with the board and a USB cable could read it. Turning it off, or
  changing or removing the calendar, erases it.
- The clock runs through sleep and is set again from the network whenever the device is online.

## Looking at it

- `sleep` on the console: the choice, what keeps it awake, what started it, wake counts, and how
  long it was awake before the last sleep. `status.json` has the same.
- `sleep test CYCLES [SECONDS]`: the next sleeps ignore USB and mains power, each at most
  `SECONDS` long if given. Everything else that keeps it awake still does. A reset ends the test.

## Probing the USB data lines (`usbprobe`)

Reads whether the data lines show a charger, without changing the board. The firmware does this
by itself (see [When it sleeps](#when-it-sleeps)); the command is for looking at the readings.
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

Chargers that leave D+ and D− open
(some USB-C ones) and cables without data wires read as nothing: the battery voltage stays the
fallback.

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
mains power", as the table above says.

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

## Not tried

- Charging from a charger without data.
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
wire is which before cutting or splicing anything). Set `sleep always` first, or a full battery
keeps it awake.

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
