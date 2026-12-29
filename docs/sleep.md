# Deep sleep

**Status, 2026-12-05:** built into the Rust firmware, and tried on the board mostly on USB power,
with a console test that makes it sleep anyway; on battery, only one button wake. One drain test
with the device kept awake has been run (2026-12-20, [drain test](boards/seeed-ee04/experiments/2026-12-20-battery-drain/README.md)); battery life in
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

- **The board has no USB power signal**, and its charger is not wired to the processor
  ([hardware notes](boards/seeed-ee04/hardware.md)). ESP-IDF sees a computer by its USB frames, and some
  chargers show on the USB data lines ([how, and what was tried](boards/seeed-ee04/power.md)). They are looked
  at every 30 seconds while awake, when a computer goes, and on each wake; not in the first 10 seconds
  after a reset, when a computer may be connecting.
- **A board with a power pin is recognised by itself** (`rust/core/src/powerpin.rs`). None exists yet; one
  is [to be asked of Seeed](https://github.com/mofosyne/opentabula/issues/16): USB's 5 V through 100 kΩ to
  GPIO8, and 150 kΩ to ground ([how to add it by hand](boards/seeed-ee04/README.md#1-usb-power-pin)). With each power reading the pin is pulled low and let go, then high and let
  go. Resistors take it to their level at once and then it alone decides about chargers; a bare pin
  stays where it was left, and the data lines are used as above. The log says which, as `power pin:`.
  Such a board also needs a wake on that pin, which is not written: nothing here can try it. Anything
  else wired to GPIO8 (D9) that holds it high would be taken for power.
- **A charger that leaves the data lines open counts as battery power.** It still charges the battery;
  the device sleeps, and is not always reachable. For a device that is always on such a charger, set
  `sleep never`: that also allows server mode. A low or empty battery is still minded.
- **The voltage is not used** (since 2026-12-23; before, 4.10 V or more counted as mains, which kept a
  full battery awake after unplugging, about 1.5 hours in the drain test). Its trend is no
  better ([measurements](boards/seeed-ee04/power.md#the-battery-voltage-says-little)).
- Unplugged, the device stays awake for another 90 seconds, so a computer that restarts does not
  send it to sleep or end server mode.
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
- The three buttons (GPIO 2, 3 and 5, low when pressed). Top or bottom switches saved scenes, or refreshes when there is only one. The next scheduled scene change and the return to the home screen after a button press are wake times. A button that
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
  after 30 partial ones, so every half hour at one a minute. See boards/seeed-ee04/panel.md, "Partial
  refresh". Waveshare advises at least 180 s between refreshes: the battery terms keep to it,
  while every minute on USB is the owner's choice (2026-12-13), and its effect on the panel over
  time is not known.
- When the clock is slowed, the status line at the bottom of the screen says so.
- **The battery levels are first guesses.** The percentages now come from a measured curve
  ([drain test](boards/seeed-ee04/experiments/2026-12-20-battery-drain/README.md)), but how long a battery lasts with a 3-minute clock has not been
  measured.

## The status line

One line of text across the bottom of the screen, drawn by the firmware over any scene, only
when there is something to say: a low or empty battery, or a clock slowed to save it. Nothing is drawn
otherwise, so a scene keeps its whole screen.

## The status bar

The status widget (`layouts/widgets/status.lua`), drawn by the firmware across the bottom row
over the scene: when the scene's first weather source last updated, the battery's
level (after a battery that fills with it, a USB plug when a computer is connected, or a mains plug on
other power) and about how long it has left ([Days left](#days-left)), a box for each saved screen when there are several
(the one shown filled, home larger), and the credit that source's data asks for. Set with `statusbar press|always|off` on the
console, the settings page, or `/settings/status-bar`:

- `press`: a short press of the top or bottom button on the main screen shows it.
  On USB power it goes after 60 s; on battery at the next redraw, so hiding it costs no refresh
  of its own.
- `always` (the default since 2026-12-27): shown all the time.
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
  ([drain test](boards/seeed-ee04/experiments/2026-12-20-battery-drain/README.md)). In normal use, which draws far less, that should be days (calculated).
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

## Tried, not tried, and how to measure

By board: [Seeed EE04](boards/seeed-ee04/power.md).
