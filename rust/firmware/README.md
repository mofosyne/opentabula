# OpenTabula firmware (Rust, proof of concept)

Phase 1 of [../../docs/plan.md](../../docs/plan.md), started. The C++ firmware in
[../../firmware](../../firmware) is still the complete one.

**Works on the board (2026-12-01):** joins the Wi-Fi saved by the C++ firmware,
gets network time, fetches the Open-Meteo forecast for the saved location, draws
`firmware/scripts/weather.lua` through the Lua host in
[../script](../script) (64 ms, 52 KB), refreshes the panel only when the
picture changes, retries after 2 minutes and updates every 30, and marks the
screen out of date after 2 hours without an update. Middle button: settings page
(IP address, network, last update); top or bottom: refresh, at most once a
minute. Web: `/`, `/screen.png`, `/status.json`, `/slots.json`, `/api.md`.

**Not yet:** access point, changing settings, calendar, the `.local` name and
the QR code (ESP-IDF 5.5 no longer ships the `mdns` and `qrcode` components;
adding them needs a download), battery reading, deep sleep, the
`firmware/web/index.html` page.

The settings are read, never written, so switching back to the C++ firmware
keeps them.

## Build and flash

Needs the setup in [../../rust-trial](../../rust-trial/README.md) (Rust for
Xtensa, PlatformIO's ESP-IDF). Only the application is written, so the
bootloader, partition table and saved settings stay.

```bash
. ../../rust-trial/env.sh && cargo build --release
esptool.py --chip esp32s3 elf2image --flash_mode dio --flash_freq 80m --flash_size 16MB -o target/opentabula.bin target/xtensa-esp32s3-espidf/release/opentabula
esptool.py --chip esp32s3 --port /dev/ttyACM0 write_flash 0x10000 target/opentabula.bin
```

Back to the C++ firmware: `pio run -d ../../firmware -e opentabula -t upload`.

The layout host is tested on the PC:

```bash
cd ../script && cargo +stable test
```
