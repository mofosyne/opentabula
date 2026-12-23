# WebAssembly engine trial

A throwaway program that checks whether the Lua layout engine can run as a
WebAssembly module inside [WAMR](https://github.com/bytecodealliance/wasm-micro-runtime)
on this board, driven from Rust. It is not the firmware.

`guest/` builds the firmware's own `script.cpp` and Lua into `engine.wasm`, whose
only imports are the contract's drawing and data calls (module `ot`).
`components/wamr_host/` is a small C bridge over WAMR; `host/` is the Rust side,
the same on the PC and the board, drawing with `rust/core`.

## Results (2026-11-29)

**Correct and contained, but too slow.** The weather layout took **5.0 s** on the
board against **46 ms** for native Lua on the same chip, script and data. The
target set beforehand was under 1 s.

| Check, on the board | Result |
|---|---|
| Picture compared with the C++ drawing on a PC | identical, in WebAssembly and native |
| Weather layout, WebAssembly | 5.0 s (about 109 times native) |
| Loading the module | 170 ms |
| Smallest script, including a fresh instance | about 165 to 200 ms |
| Script, syntax and host-call errors | returned as errors |
| Memory bombs, deep recursion, deep nesting | returned as errors (up to 14.5 s to run out of memory) |
| Endless loop, also inside `pcall` | stopped by the instruction limit after 6.1 s (32 million) |
| 100 failing runs | all errors; internal memory about 1 KB lower afterwards, cause not checked |
| Module size | 238 KB |
| Memory: module loaded / module memory for the layout | about 85 KB internal and 240 KB PSRAM / 192 KB |

On the PC the same module took 76 ms, using about 6.25 million instructions.

The cache-friendly endless loop ran about 5.2 million instructions a second on the
board. The layout needs about 6.25 million, so even if it ran as well as that
loop it would take about 1.2 s: moving memory around is unlikely to reach 1 s.
(A first attempt to prefer internal memory did not change the setting, so
placement was not actually measured.)

Settings: classic interpreter (the only WAMR mode with exception handling, which
Lua needs), instruction metering on, `-O2`, 240 MHz, 80 MHz octal PSRAM, 64 KB
data cache.

Not tried: other runtimes, WAMR's fast interpreter or ahead-of-time compiling
(neither supports the exception handling Lua needs), apps compiled from Rust,
which need no exception handling, and Lua built to avoid it (for example with
Binaryen's Asyncify).

## Run it

Needs, in `.tools/` (ignored by git), the unpacked
[wasi-sdk 34](https://github.com/WebAssembly/wasi-sdk/releases/tag/wasi-sdk-34)
(`.tools/wasi-sdk/`) and
[WAMR 2.4.6 source](https://github.com/bytecodealliance/wasm-micro-runtime/releases/tag/WAMR-2.4.6)
(`.tools/wamr/`), plus the setup in [rust/esp](../../../../rust/esp/README.md).

```bash
./guest/build.sh
make -C ../../../../tests build/render && (cd ../../../../tests && build/render ../firmware/scripts/weather.lua "$OLDPWD/build/native.pbm" fixtures/open-meteo.json)
cmake -S pc -B build/pc && cmake --build build/pc -j8
cd host && cargo +stable run --release --target x86_64-unknown-linux-gnu -- --instructions
```

For the board, in `host/`:

```bash
. ../../../../../rust/esp/env.sh && cargo build --release
esptool.py --chip esp32s3 elf2image --flash_mode dio --flash_freq 80m --flash_size 16MB -o target/wasm-trial.bin target/xtensa-esp32s3-espidf/release/wasm-trial
esptool.py --chip esp32s3 --port /dev/ttyACM0 write_flash 0x10000 target/wasm-trial.bin
```

Restore the firmware with `pio run -d ../../../../../firmware -e opentabula -t upload`.
After changing `sdkconfig.defaults`, run
`cargo clean --release -p esp-idf-sys` and check the generated `sdkconfig`.
