# Battery drain test, 2026-12

The first measurement of the battery, and how it was made. One board, one battery, one run so far: treat the
numbers as a first measurement, not a specification. Tracked in
[issue 15](https://github.com/mofosyne/opentabula/issues/15), a battery life calculator for the
website.

**Why:** to replace the typical lithium curve in `rust/core/src/power.rs` with one measured on this
battery, and to check the low and empty voltages.

**How:** the device was kept awake the whole time, so the load was roughly constant and the share of
run time gone is about the share of charge used.

- Firmware: reported as `78c13d3-dirty`, built from 78c13d3 with changes not yet committed:
  almost certainly those committed next as 8e3115e (the "Fetched" status bar), not checked
  byte for byte. Both use the old typical curve; the voltages in the log do not depend on it.
- Battery: the kit's LiPo cell, rated 2000 mAh (the capacity itself was not measured).
- Settings: `sleep never` (awake, clock scene redrawn every minute, Wi-Fi on), `sensors every 5`
  (a reading about every 4.5 minutes), status bar always on.
- Unplugged full at 4.15 V, 2026-12-20 13:28 UTC. Room temperature, indoors; the chip read 36 to
  41 °C, the panel 25 to 28 °C.
- Ended when the firmware saw 3.40 V twice ([sleep.md](../../sleep.md), "Low and empty battery").

**Log:** [log.csv](log.csv), copied from the device's
`/sensors.csv`. Rows marked `awake` are the test; the `timer` rows after it are the hourly checks of
the empty device; the last, `button`, is the wake after it was plugged in. The first rows, before
13:28 UTC, are on USB. Columns: [sensors.md](../../sensors.md). Volts are read while awake, under load, so
a little below the resting voltage.

## Results

![Volts over the 33 hours; below, every reading as charge left against volts, with the new lookup table power::CURVE and the old typical one](curve.svg)

The picture is drawn from the log by `python3 plot.py log.csv curve.svg` (no other packages).

- **Run time:** 33.1 hours, from 4.15 V to 3.40 V.
- **Current while awake:** about 60 mA, if the cell holds its rated 2000 mAh (calculated, not
  measured: the board cannot measure current).
- **Low warning** (3.55 V): about 29 hours in, so about 4 hours (13 %) before empty at this load.
- **After empty:** the device slept and woke hourly. It rested at 3.41 to 3.42 V for 7 hours, without
  a visible drop; the readings are too coarse to give the current while asleep.

**The old table** is what `power::CURVE` held before this test (2907c4b to 8b24df2): rough
figures for a typical lithium polymer cell, written from general knowledge without a datasheet for
this cell or a measurement. It replaced a straight line from 3.30 V to 4.15 V, which read too high
in the flat middle. It is shown only to see what the test changed.

Share of run time left at each voltage (hourly medians, about 13 readings each):

| Volts | Left | Old table |
|---|---|---|
| 4.15 | 100 % | 100 % |
| 4.09 | 95 % | 91 % |
| 4.00 | 80 % | 80 % |
| 3.90 | 68 % | 65 % |
| 3.80 | 47 % | 50 % |
| 3.70 | 38 % | 30 % |
| 3.60 | 20 % | 10 % |
| 3.55 | 13 % | 8 % |
| 3.46 | 5 % | 6 % |
| 3.40 | 0 | 3 % |

The voltage stayed between 3.89 and 3.91 V for about four hours (9 to 14 hours in) before falling
again. Below 3.7 V the old table read low: "10 %" was really about 20 %. `power::CURVE` now
uses the measured points; 0 % there is where the firmware stops (3.40 V), not where the cell is flat.

## Not yet known

- **Current while asleep.** Needed for battery life in normal use. Ways to find it: a scene without
  a clock on battery for a week or two, or a current meter in the battery lead.
- **What a fetch costs** over a plain wake.
- **Other cells, temperatures and ageing.** The curve shifts with each.

Estimates from the wake log, before this test (assume 2000 mAh and the awake current above; leave
out the sleep current): a 3-minute clock with a fetch every 30 minutes is awake about 2.3 % of the
time, about 33 mAh a day at 60 mA, so at most about 2 months per charge.
