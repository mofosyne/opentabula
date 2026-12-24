# Seeed EE04 (TRMNL 7.5" OG DIY Kit): the board, and how to modify it

For the Seeed TRMNL 7.5" (OG) DIY Kit: Seeed's XIAO ePaper Display Board EE04 with a XIAO ESP32-S3 Plus.

| More | |
|---|---|
| [hardware.md](hardware.md) | what was read from the schematics and tried; the bootloader |
| [panel.md](panel.md) | refresh times, partial refresh, grey |
| [power.md](power.md) | USB and charger detection, sleep, measuring current |
| [sensors.md](sensors.md) | temperature sensors, the I²C scan |
| [mounting.md](mounting.md) | hanging it on a wall: a printed mount, adhesive strips |
| [chip cooling](experiments/2026-12-05-chip-cooling/README.md) | the chip's temperature after Wi-Fi, over half an hour |
| [battery drain test](experiments/2026-12-20-battery-drain/README.md) | the discharge curve, full to empty |
| [memory map](https://mofosyne.github.io/opentabula/memory.html) | what is in flash, internal memory and PSRAM |
| [opendisplay.md](opendisplay.md) | installing OpenDisplay's firmware instead |

Schematics, by Seeed:

- [v1.2](schematic-v1.2.pdf) (2025-10-20; a copy, CC BY-SA 4.0,
  [from Seeed](https://files.seeedstudio.com/wiki/Epaper/EE04/XIAO_ePaper_Display_Board_EE04_SCH_V1.2.pdf)): SY6974B charger.
- [v1.0](https://files.seeedstudio.com/wiki/XIAO_Gadget/TRMNL_Kit_Pic/XIAO_ePaper_driver_board_sch.pdf)
  (2025-05-12, "ePaper Monitor Kit"): ETA6003 charger.

**Which one is yours?** Read the charger chip's marking: SY6974B (U12, 24 pins, by the coil L1) is v1.2,
ETA6003 (U1) is older. The firmware cannot tell, and does not need to.

## Pins

D numbers are the XIAO's. Checked on hardware: the panel, buttons and battery pins. The firmware
has them in `rust/firmware/src/board.rs`.

| GPIO | XIAO | Used for |
|---|---|---|
| 0 | - | the XIAO's BOOT button |
| 1 | D0 | battery voltage, halved (10k/10k) |
| 2, 3, 5 | D1, D2, D4 | buttons 1, 2 and 3: low when pressed, 10k pull-ups |
| 4 | D3 | panel BUSY: low while refreshing |
| 6 | D5 | switches the battery reading on (`ADC_EN`); 100k to ground |
| 7, 9 | D8, D10 | panel clock and data |
| 8 | D9 | **free**: the place for a [USB power pin](#1-usb-power-pin) |
| 10, 38 | - | panel DC and reset |
| 11, 12, 13, 40 | - | extra flash (U5); did not answer on our board |
| 19, 20 | - | USB data |
| 21 | - | the XIAO's user light |
| 39 | - | font chip (U6), not fitted |
| 41, 42 | - | **free**: pads J4, for [I²C](#2-room-sensor) |
| 43 | D6 | power for the panel (`PWR_EN`); 100k to ground |
| 44 | D7 | panel chip select |

Not wired to the processor: the charger, USB's 5 V, and the battery's temperature sensor.

## Modifications

**Nobody has made any of these for this project yet.** They are worked out from the v1.2 schematic. You
do them at your own risk, and they may end the warranty. The firmware needs none of them.

Before soldering: unplug USB, switch the battery off and disconnect it. Afterwards, before connecting
anything, check with a multimeter that 5V, 3V3 and GND are not joined.

### 1. USB power pin

Lets the device tell any charger from battery power. Without it, a charger that leaves the USB data
lines open looks like battery, and the device sleeps on it ([sleep.md](../../sleep.md)).

Two resistors, all on one edge of the XIAO (its pins 14, 13 and 10):

```
5V  ---[ 100k ]---+---[ 150k ]--- GND
                  |
                  D9 (GPIO8)
```

- **Never join 5V to D9 directly:** the chip takes 3.3 V. The divider gives 3.0 V.
- D9 sits between D8 and D10, the panel's clock and data. Do not bridge them.
- No capacitor on D9: the firmware would then not notice the pin.
- Check before use: on USB, D9 to GND should read about 3.0 V; stop if it is above 3.3 V.
- It draws nothing on battery (it hangs off USB's 5 V), and about 20 µA from the charger.

Nothing to set: the firmware finds it. The log (`/log.txt`) says `power pin: USB power` on a charger and
`power pin: no USB power` on battery; with a computer connected the pin is not asked. Plugging such a
charger in does not wake a sleeping device yet; it is noticed at the next wake.

### 2. Room sensor

An SHT4x (address 0x44) or AHT20 (0x38) on a breakout board with its own pull-ups.

| Sensor | Board |
|---|---|
| SDA | J4 pin 1 (GPIO41) |
| SCL | J4 pin 2 (GPIO42) |
| 3.3 V | the XIAO's 3V3 |
| GND | the XIAO's GND |

- v1.2 has 300 pF capacitors on both lines (C64, C65, for NFC). They slow the bus: with 10k pull-ups the
  edges take about 2.5 µs (calculated), over the 1 µs I²C allows at the 100 kHz used. Remove
  them, or use about 3.3k pull-ups.
- `i2c scan` on the USB console should name the sensor; then `room on`. More in [sensors.md](../../sensors.md).

### 3. Charger data (v1.2 only)

Would let firmware read charging, full and faults. **The firmware does not use it yet**, so for now this
is only for trying things out; the power pin above is simpler.

| Charger line | Where | Board |
|---|---|---|
| SY_SDA | R113, the end that is not 3.3 V | J4 pin 1 (GPIO41) |
| SY_SCL | R137, the end that is not 3.3 V | J4 pin 2 (GPIO42) |

- The 4.7k pull-ups are fitted already. Take C64 and C65 off, as above. A room sensor can share the bus.
- `i2c scan` should show `0x6b`. Register 0x0B, bits 6 to 3, should read 0x8, and register 0x08 has
  "power good" in bit 2, by [Zephyr's driver](https://github.com/zephyrproject-rtos/zephyr/blob/main/drivers/charger/charger_sy6974b.c).
- Only read it: a wrong charge voltage or current is dangerous for the battery.

## Asked of Seeed

The power pin and the charger's data lines, on a future board:
[issue 16](https://github.com/mofosyne/opentabula/issues/16).
