# Temperature sensors in e-paper panels: a survey

**Status, 2026-12-13.** Desk research, except the UC8179 on our own board, which was tried
(see [sensors.md](sensors.md)). The question: can OpenTabula rely on the panel's own temperature on
other boards, as it does on the TRMNL 7.5" OG kit?

**Short answer:** only on panels whose controller sits on the glass and has its own sensor, and the
way to read it differs between controller makers. A board without one needs a sensor of its own.
OpenTabula supports one board today (the TRMNL 7.5" OG kit, UC8179), so everything below about
other boards is for planning, not tried.

## Why panels measure temperature

E-paper ink moves more slowly in the cold. The controller picks its drive pattern (waveform, or
"LUT") by temperature range: the UC8179 has up to 12 ranges, each with its own waveform, frame rate
and voltages ([UC8179 datasheet v0.6](https://www.crystalfontz.com/controllers/uploaded/UC8179.pdf),
"Temperature Range"); the SSD1680 searches up to 36 ranges stored in the chip
([SSD1680 datasheet rev 1.4](https://support.newhavendisplay.com/hc/en-us/article_attachments/41741529119127),
section 6.9). Both do this by themselves; the host only has to start the refresh.

## Two kinds of panel: "small" and "large"

The split is not really size but how the panel is driven:

- **Controller on the glass** (chip-on-glass, SPI): a controller such as the UC8179 or SSD1680 is
  bonded to the panel. It holds the picture, makes the voltages and stores the waveforms. This is
  nearly every panel up to 7.5" and most colour panels sold for hobby boards. These controllers
  usually have a sensor, or a pin pair for an external I²C one.
- **Panel driven from outside** (parallel source and gate lines): the glass has no controller. A
  separate timing controller (for example ITE's IT8951) or the processor itself (epdiy, FastEPD)
  drives it, and a power chip such as TI's TPS65185 makes the voltages. The 16-grey panels of about
  10" and up (e-readers, the 10.3" boards below) are of this kind. Here the temperature comes from
  wherever the board designer put it, and the host software picks the waveform. The TPS65185 has a
  thermistor input, read only when the host asks
  ([TPS65185 datasheet](https://www.ti.com/document-viewer/TPS65185/datasheet/detailed-description),
  "temperature monitor"; not read in full).

## Controllers

| Controller | Found on | Own sensor | Reading it | Source |
|---|---|---|---|---|
| UltraChip UC8179 | TRMNL 7.5" OG kit (ours), Seeed reTerminal E1001, many 7.5" mono and 3-colour panels | Yes: -25 to 50 °C, ± 2 °C, whole degrees | Command 0x40 answers one signed byte. Takes its own reading; no power-on needed. Tried on our board | UC8179 datasheet v0.6, "Temperature Sensor Calibration" |
| Solomon SSD1680 (also SSD1681, SSD1683 family, not checked) | Many 1.5" to 4.2" mono and 3-colour panels | Yes: -25 to 50 °C, ± 2 °C | Not selected at power-up: the default is an external I²C sensor (command 0x18 = 0x48); 0x18 = 0x80 picks the internal one. The value is loaded only by an update sequence that includes "load temperature" (0x22), then read with 0x1B: 12 bits, 1/16 °C | SSD1680 datasheet rev 1.4, sections 6.8, command table |
| E Ink ED2208-GCA | Seeed reTerminal E1002 (7.3" Spectra 6 colour) | Unknown: no datasheet found | - | Controller named by [Zephyr's board page](https://docs.zephyrproject.org/latest/boards/seeed/reterminal_e1002/doc/index.html) |
| Spectra 6 and 7-colour (ACeP) panels from Waveshare, controller not named | 4" Spectra 6, 7.3" 7-colour (F) | Not listed: both manuals list only pins for an external I²C sensor (TSCL, TSDA) | - | [Waveshare 4" (E) manual](https://files.waveshare.com/wiki/4inch-e-Paper-HAT%2B-(E)/4-inch-e-paper-user-manual.pdf), [7.3" (F) specification](https://files.waveshare.com/upload/d/db/7.3inch_e-Paper_%28F%29_Specification.pdf) |
| ITE IT8951 (timing controller, not on the glass) | Seeed reTerminal E1003 (10.3"), Waveshare 10.3" | Not established | FastEPD sets a fixed temperature (14 °C) on it at start rather than reading one | [Zephyr's E1003 page](https://docs.zephyrproject.org/latest/boards/seeed/reterminal_e1003/doc/index.html); [FastEPD](https://github.com/bitbank2/FastEPD) `src/FastEPD.inl` |

The colour panels also have the narrowest working range: 15 to 35 °C for the 7.3" 7-colour panel,
0 to 50 °C for the 4" Spectra 6 (from the same documents). Temperature matters most there.

## Boards

| Board | Panel controller | Panel's sensor usable? | Board sensor |
|---|---|---|---|
| TRMNL 7.5" OG DIY kit (OpenTabula's board) | UC8179 | **Yes, tried** | None ([CONTEXT.md](CONTEXT.md), "Temperature sensing") |
| Seeed reTerminal E1001 (7.5" mono) | UC8179 (Zephyr: `ultrachip,uc8179`) | Likely, the same way, if its data line is wired as on our board; not checked | SHT40 (cnx-software and a pinout page; [Seeed wiki](https://wiki.seeedstudio.com/getting_started_with_reterminal_e1001/)) |
| Seeed reTerminal E1002 (7.3" Spectra 6) | ED2208-GCA | Unknown | "Temperature, humidity sensors" ([Seeed wiki](https://wiki.seeedstudio.com/getting_started_with_reterminal_e1002/)); part not confirmed |
| Seeed reTerminal E1003 (10.3" grey) | IT8951 | Not established | "Temperature and humidity sensor" (Zephyr page); part not confirmed |
| TRMNL X (10.3" grey) | Not named in its spec sheet; its firmware has an IT8951 path and an epdiy board variant | Not established | "Temperature Sensor: Yes" ([spec sheet](https://trmnl.com/products/x/spec-sheet)); part not named |

TRMNL's own firmware does not read a panel sensor for the 7.5" panels: it has three fixed
"temperature profiles" per panel type, chosen by setting
([trmnl-firmware](https://github.com/usetrmnl/trmnl-firmware) `include/config.h`).

## What this means for OpenTabula

- `slot("sensors").temp` should stay a per-board choice: the room sensor if there is one, else
  the panel's where the controller has a readable sensor, else nothing. Never the processor's.
- On a UC8179 board, the panel's reading is cheap (one command, about 170 ms) and needs no extra
  part. The same code should work on any UC81xx with command 0x40, after checking the data line can
  be read back.
- An SSD168x port needs its own reading code (select the internal sensor, load, read 12 bits).
- For the colour and 10" boards, plan on the board's own sensor (SHT4x and the like, which the
  firmware already reads at J4 on our board).
- Accuracy: ± 2 °C for both UC8179 and SSD1680, in whole degrees on the UC8179. Good for "how warm
  is the room", not for a thermostat.

## Not done

- No datasheet found for the ED2208 or the IT8951's temperature handling.
- The reTerminal schematics were not read, so whether their panel data lines can be read back,
  and which sensor parts they carry, is not confirmed.
- SSD1681 and SSD1683 were assumed to match the SSD1680; not checked.
