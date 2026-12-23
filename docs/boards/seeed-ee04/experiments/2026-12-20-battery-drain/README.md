# Battery drain test, 2026-12

The first measurement of the battery, and how it was made. One board, one battery, one run so far: treat the
numbers as a first measurement, not a specification. Tracked in
[issue 15](https://github.com/mofosyne/opentabula/issues/15), a battery life calculator for the
website.

**Why:** to replace the rough guessed points in `power::CURVE` (`rust/core/src/power.rs`) with ones
measured on this battery, and to check the low and empty voltages.

**How:** the device was kept awake the whole time, so the load was roughly constant and the share of
run time gone is about the share of charge used.

- Firmware: reported as `78c13d3-dirty`, built from 78c13d3 with changes not yet committed:
  almost certainly those committed next as 8e3115e (the "Fetched" status bar), not checked
  byte for byte. Both use the old guessed table; the voltages in the log do not depend on it.
- Battery: the kit's LiPo cell, rated 2000 mAh (the capacity itself was not measured).
- Settings: `sleep never` (awake, clock scene redrawn every minute, Wi-Fi on), `sensors every 5`
  (a reading about every 4.5 minutes), status bar always on.
- Unplugged full at 4.15 V, 2026-12-20 13:28 UTC. Room temperature, indoors; the chip read 36 to
  41 °C, the panel 25 to 28 °C.
- Ended when the firmware saw 3.40 V twice ([sleep.md](../../../../sleep.md), "Low and empty battery").

**Log:** [log.csv](log.csv), copied from the device's
`/sensors.csv`. Rows marked `awake` are the test; the `timer` rows after it are the hourly checks of
the empty device; the last, `button`, is the wake after it was plugged in. The first rows, before
13:28 UTC, are on USB. Columns: [sensors.md](../../../../sensors.md). Volts are read while awake, under load, so
a little below the resting voltage.

## Results

![Volts over the 33 hours; the panel and chip temperatures over the same hours; the volts minus a smooth fit; below, every reading as charge left against volts, with the lookup table power::CURVE made from them](curve.svg)

The picture is drawn from the log by `python3 plot.py log.csv curve.svg` (no other packages).

- **Run time:** 33.1 hours, from 4.15 V to 3.40 V.
- **Current while awake:** about 60 mA, if the cell holds its rated 2000 mAh (calculated, not
  measured: the board cannot measure current).
- **Low warning** (3.55 V): about 29 hours in, so about 4 hours (13 %) before empty at this load.
- **After empty:** the device slept and woke hourly. It rested at 3.41 to 3.42 V for 7 hours, without
  a visible drop; the readings are too coarse to give the current while asleep.

Share of run time left at each voltage (hourly medians, about 13 readings each):

| Volts | Left |
|---|---|
| 4.15 | 100 % |
| 4.09 | 95 % |
| 4.00 | 80 % |
| 3.90 | 68 % |
| 3.80 | 47 % |
| 3.70 | 38 % |
| 3.60 | 20 % |
| 3.55 | 13 % |
| 3.46 | 5 % |
| 3.40 | 0 |

The voltage stayed between 3.89 and 3.91 V for about four hours (9 to 14 hours in),
then fell faster than before. Over those hours the panel's temperature rose from 22 to 28 °C,
most likely the room warming during the day, so temperature was a first suspect. The plot does not
bear it out well: the volts minus a smooth fit (a cubic in time) rise while it warms, but they also
fall later while it stays warm and rise again at night at a steady temperature. They follow the
panel's temperature only loosely (correlation about 0.1 to 0.3, depending on the fit), and a fitted
coefficient comes out between 4 and 15 mV per °C, unstable and larger than seems likely for a cell
at this small load. More likely the cell's own curve has these flatter stretches, which a smooth
fit cannot follow; that is not checked against a datasheet. In one run, temperature follows the
time of day, so the two cannot be told apart; a second run starting at another time would. The
load stayed the same: the device never slept, so quiet hours did not hold back its fetches.
There is no room sensor on this board, so `room_celsius` is empty; the panel's
temperature is the nearest stand-in (the chip runs 12 to 15 °C warmer). `power::CURVE` is these
points, with straight lines between them; 0 % there is where the firmware stops (3.40 V), not where
the cell is flat.

## Not yet known

- **Current while asleep.** Needed for battery life in normal use. Ways to find it: a scene without
  a clock on battery for a week or two, or a current meter in the battery lead.
- **What a fetch costs** over a plain wake.
- **Other cells, temperatures and ageing.** The curve shifts with each.

## Cost of each action (estimates)

The awake current above times how long each wake lasts. The wake lengths are from the wake log of the
same board before this test (1127 wakes in 52 hours). All assume 60 mA; a wake without Wi-Fi
probably draws less.

| Action | Awake | Charge | Per 1000 mAh |
|---|---|---|---|
| Clock redraw (no Wi-Fi) | about 3.3 s | about 0.055 mAh | about 18,000 |
| Fetch (Wi-Fi, then a redraw) | about 10 s | about 0.17 mAh | about 6,000 |
| Sensor reading | about 1 s | about 0.017 mAh | about 60,000 |
| An hour awake, as in this test | 3600 s | about 60 mAh | about 17 hours |
| An hour asleep | | not measured | |

A 3-minute clock with a fetch every 30 minutes is awake about 2.3 % of the time, about 33 mAh a day,
so at most about 2 months per charge before the sleep current; the firmware slows the clock as the
battery runs down, which stretches that. The
[battery page](https://mofosyne.github.io/opentabula/battery.html) on the website works this out
for any setup.
