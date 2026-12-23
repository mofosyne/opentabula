# Berry trial

A throwaway program that checks whether [Berry](https://github.com/berry-lang/berry)
could replace Lua as the layout language, driven from Rust on the PC and the
board. It is not the firmware.

- `scripts/weather.be`: the weather layout, ported by hand from
  `firmware/scripts/weather.lua`.
- `port/`: the drawing API for Berry (`ot_berry.c`), a port file with no file
  access (`ot_port.c`) and a locked-down `berry_conf.h`.
- `patches/caught-error-stack.patch`: a fix applied to Berry (see below).
- `host/`: the Rust side, drawing with `rust/core`; on the board it also runs
  native Lua on the same layout for comparison.

How a run is contained:

- **Memory:** every allocation goes through the host, which caps it (512 KB)
  and keeps all of a run's blocks on one list.
- **Runaway scripts:** Berry calls a hook every 32,768 instructions. Past the
  limit, the host jumps straight back to itself, past any `try` in the script,
  and frees the run's memory as a whole without asking Berry to clean up.
- **Out of memory** cannot be caught by a script in Berry: the run ends with an
  error.
- Removed: file access, `os`, `sys`, `time`, `debug`, `gc`, `introspect`,
  `solidify`, bytecode loading and saving, shared libraries.

## Results (2026-11-30)

**Works, contained, but no faster or smaller than Lua.** Same picture, about a
third slower, and the same compiled size.

| Check, on the board | Berry | Native Lua |
|---|---|---|
| Weather layout picture vs the C++ drawing | identical | identical |
| Weather layout, including a fresh VM and compiling | **61.4 ms** | **47.0 ms** |
| Layout's peak memory | 48.7 KB (4,612 Berry instructions) | 55 KB (firmware status) |
| Compiled library, `-O2`, all modules built | 133 KB | 130 KB |

| Containment check, on the board | Result |
|---|---|
| Script, syntax and host-call errors | returned as errors |
| Errors caught by the script in a loop | runs (after the patch) |
| Memory bomb, huge string | out of memory at the 512 KB cap, 20 ms |
| Endless recursion | out of memory at the cap, but slow: 2.8 s (the stack grows a little at a time) |
| Endless loop, also inside `try` | stopped by the instruction limit (2 million) after 0.54 s |
| `os.exit`, `open` | refused |
| 100 failing runs, 100 stopped runs | all errors / all stopped; internal memory 1 KB lower after the failing runs, unchanged after the stopped ones |

On the PC the layout took 0.6 ms. Most of the time on the board is drawing,
shared by both languages; Berry adds about 14 ms.

## Findings about Berry

1. **Memory-safety bug (fixed here by a patch):** a script that catches an
   error raised by the VM itself (for example `nil.x()`) inside a loop makes the
   VM write past the end of its stack after about 50 catches. Found with the
   address sanitizer; without it the PC trial crashed. Cause: the error message
   stays on the stack, and when the error is caught in the same function the
   stack top is not reset. The patch saves the top when a `try` begins and
   restores it on catch. Not reported upstream.
2. **`open()` stays available** even with `BE_USE_FILE_SYSTEM 0`; a test script
   created a file on the PC. The embedder's port file must make file calls fail,
   as `port/ot_port.c` does.
3. When the host passes more arguments than a function declares, an error raised
   with constant strings came back with the wrong message (`def render()`
   called with `ctx`). Not investigated; the tests declare `render(ctx)`.

## Run it

The Rust side no longer compiles against today's `rust/core`, whose `weather` module went in commit
`da7934d`; check out the commit before that one to run it (there the folder is `/berry-trial`).

Needs Berry's source in `.tools/berry/` (commit `9f6fbc9`, 11 Nov 2026, from
`codeload.github.com/berry-lang/berry`), with the patch applied
(`patch -p1 -d .tools/berry < patches/caught-error-stack.patch`), plus the setup
in [rust-trial](../../../rust-trial/README.md) and `wasm-trial/build/native.pbm`
(the C++ drawing to compare with; see [wasm-trial](../../../wasm-trial/README.md)).

```bash
make
cd host && cargo +stable run --release --target x86_64-unknown-linux-gnu
```

For the board, in `host/`:

```bash
. ../../../../rust-trial/env.sh && cargo build --release
esptool.py --chip esp32s3 elf2image --flash_mode dio --flash_freq 80m --flash_size 16MB -o target/berry-trial.bin target/xtensa-esp32s3-espidf/release/berry-trial
esptool.py --chip esp32s3 --port /dev/ttyACM0 write_flash 0x10000 target/berry-trial.bin
```

Restore the firmware with `pio run -d ../../../../firmware -e opentabula -t upload`.
