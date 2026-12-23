# Hardware notes: Seeed EE04

What was read from the schematics and tried on the board, with dates. Pins and modifications are in
[README.md](README.md).

- MCU board: XIAO ePaper Display Dev Board with **XIAO ESP32-S3 Plus**; panel 7.5" mono, 800x480; 2000 mAh Li-ion; no enclosure included.
- Buttons: 3 user buttons (KEY1-3), RESET, plus **BOOT on the XIAO module itself** (not on the driver board's labelled row).
- Read from the board with esptool 5.3.0 (2026-11-28): ESP32-S3 (QFN56) rev v0.2, 40 MHz crystal, **16 MB quad flash**, **8 MB embedded PSRAM**. Matches PlatformIO's `seeed_xiao_esp32_s3_plus` board file (OPI PSRAM); tablo's README figure of 8 MB flash does not apply to this unit.
- Seeed also notes the PMIC changed from ETA6003 to SY6974B on 2025/11/21 (product page); check which revision you have if charging misbehaves. The first schematic ([v1.0](https://files.seeedstudio.com/wiki/XIAO_Gadget/TRMNL_Kit_Pic/XIAO_ePaper_driver_board_sch.pdf), 2025-05-12) shows the ETA6003; the [EE04 schematic v1.2](schematic-v1.2.pdf) (2025-10-20) shows the SY6974B.
- **The charger cannot be read by the firmware, on either** (v1.2 read 2026-12-23, sheets 4 and 5). On v1.2 the SY6974B (U12) has I²C and an interrupt line, but SY_SCL, SY_SDA and SY_INT go only to pull-ups (R137, R113, R61); STAT only drives the green light; its USB D+/D- pins go only to test points. USB's 5 V reaches no GPIO. Reading it would take soldered wires, for example from R113 and R137 to the unfitted J4 (GPIO41, GPIO42); not tried. Which version the owner's board is has not been checked; the [`i2c` results](sensors.md#i2c-scan) fit both.

## Pin map (from the schematic)
Source: [driver board schematic](https://files.seeedstudio.com/wiki/XIAO_Gadget/TRMNL_Kit_Pic/XIAO_ePaper_driver_board_sch.pdf), "XIAO ePaper Monitor Kit v1.0", sheets 4-6. D-pin names match PlatformIO's `XIAO_ESP32S3_Plus` variant. See "Tested on hardware" below for what has been confirmed. v1.2 has the same pins, except that it draws the external flash's clock on GPIO11 and MOSI on GPIO13 (not tried; the firmware does not use that flash).

- Button 3 is **GPIO5**, as Seeed's cookbook says. The earlier report of GPIO4 was wrong: GPIO4 is EPD BUSY.
- All three buttons are RTC GPIOs (0-21) with pull-ups on an always-on rail, so each can wake from deep sleep.
- U0TXD/U0RXD are used as PWR_EN and EPD CS, so keep the console on USB Serial/JTAG, not UART0. The ROM boot log will wiggle PWR_EN.
- The driver board has its own 4 MB SPI flash (U5, ZB25VQ32) **(presence on this board unverified)**. A font chip (U6) is marked not fitted.
- Panel controller: UC8179 (Seeed_GFX `BOARD_SCREEN_COMBO 502`, `USE_XIAO_EPAPER_DISPLAY_BOARD_EE04`, per the Seeed Arduino cookbook).
- Battery formula in the cookbook: `volts = adc/4095 * 3.6 * 2.0 * 0.968`.

## Tested on hardware (2026-11-28, `firmware/` bring-up build)
- Panel refresh command sequence runs on pins SCK 7, MOSI 9, CS 44, DC 10, RST 38, BUSY 4 with PWR_EN 43 high. BUSY idles high, goes **low while refreshing**, and returns high after 3.87 s (full refresh). tablo's `board.h` comment says the opposite polarity. The test pattern is visible on the panel. **(Exact match with the expected image, including orientation, border and 1 px stripes, not yet confirmed.)**
- Battery ADC (GPIO1, enable GPIO6) reads 4.19-4.20 V on USB power, using `analogReadMilliVolts` x2.
- External flash (U5): **no response** to JEDEC ID at CS 40 (MISO follows the internal pull). Probably not fitted; check the board by eye. Do not plan on it.
- Buttons: all three confirmed. Presses registered on GPIO2 (button 1), GPIO3 (button 2) and GPIO5 (button 3), active low.
- Own minimal UC8179 driver in `firmware/src/hw/epd_uc8179.cpp`; no third-party libraries.

Build, flash and watch:

```bash
~/.platformio/penv/bin/pio run -d firmware -e bringup -t upload
```

```bash
~/.platformio/penv/bin/pio device monitor -d firmware
```

Serial commands in this build: `i` prints the report, `r` redraws.

## Entering the bootloader
- Hold BOOT, tap RESET, release BOOT. Or unplug, hold BOOT, plug in USB, release.
- The USB Serial/JTAG port disappears in deep sleep, so a sleeping frame shows no port. ROM download mode ignores the app firmware.
- The orange LED on the module is the user LED (GPIO21), not a bootloader indicator. Test with a serial port appearing.
- After flashing, press RESET or power-cycle.
- Recovery path used so far: the TRMNL web flasher https://usetrmnl.com/flash (DIY Kit firmware, FW 1.5.12 or newer per Seeed).
