# Building for the board

What the firmware build needs on the PC: `env.sh`, sourced before `cargo` (the build and flash scripts in
`rust/firmware` do it themselves), and the pinned versions of ESP-IDF's Python packages. CI installs
the same versions (`.github/actions/esp-rust`).

## Setup (Linux, as done on 2026-11-29)

Needs: [espup](https://github.com/esp-rs/espup)
(`espup install --targets esp32s3 --std --toolchain-version 1.100.0.0`),
`cargo +stable install ldproxy --version 0.3.5 --locked`, and PlatformIO with
this project's firmware built once, whose ESP-IDF 5.5.5, compiler, CMake and
Ninja are reused (`env.sh`).

```bash
cd rust/esp && python3 -m venv .venv
.venv/bin/pip install -r ~/.platformio/packages/framework-espidf/tools/requirements/requirements.core.txt -c <(grep -v '^#' requirements-pins.txt) pyyaml
```
