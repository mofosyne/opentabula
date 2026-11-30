# Rust trial

A throwaway program that checks whether Rust can do what the firmware needs on
this board. It is not the firmware. The C++ firmware in `firmware/` is.

It runs the project's C copy of Lua under memory and instruction limits, draws
on the panel, joins the Wi-Fi network saved by the C++ firmware, and makes one
HTTPS request to Open-Meteo for default coordinates.

## Setup (Linux, as done on 2026-11-29)

Needs: [espup](https://github.com/esp-rs/espup)
(`espup install --targets esp32s3 --std --toolchain-version 1.100.0.0`),
`cargo +stable install ldproxy --version 0.3.5 --locked`, and PlatformIO with
this project's firmware built once, whose ESP-IDF 5.5.5, compiler, CMake and
Ninja are reused (`env.sh`).

```bash
cd rust-trial && python3 -m venv .venv
.venv/bin/pip install -r ~/.platformio/packages/framework-espidf/tools/requirements/requirements.core.txt -c <(grep -v '^#' requirements-pins.txt) pyyaml
```

## Build, flash, watch

```bash
. ./env.sh && cargo build --release
esptool.py --chip esp32s3 elf2image --flash_mode dio --flash_freq 80m --flash_size 16MB -o target/rust-trial.bin target/xtensa-esp32s3-espidf/release/rust-trial
esptool.py --chip esp32s3 --port /dev/ttyACM0 write_flash 0x10000 target/rust-trial.bin
```

Only the application is written: the C++ firmware's bootloader, partition table
and saved settings stay. Results are printed on the USB console as `trial: PASS`
or `trial: FAIL` lines. To restore the firmware:
`pio run -d ../firmware -e opentabula -t upload`.

## Results (2026-11-29, on the board)

| Check | Result |
|---|---|
| Lua draws through a Rust function | pass, 131 ms |
| Endless loop, also inside `pcall` | stopped by the instruction limit |
| Memory bomb | stopped by the memory limit |
| Errors from the script and from a Rust function | returned as errors |
| 300 failing scripts | free memory the same before and after |
| Panel full refresh | BUSY signalled completion after 3.87 s; picture not checked by eye |
| Join saved Wi-Fi, network time | pass, 3.6 s to join |
| HTTPS with the certificate bundle | status 200 |

Not tried: web server, access point, `.local` name, saving settings, buttons, QR
codes, a browser (WASM) preview, the `mlua` library.

A rebuild after changing one file took about 29 s. Disk use: about 1.1 GB for
the compiler, 640 MB for build output, 146 MB for Python packages.
