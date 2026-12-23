# Script languages for the device

**Status: research, 2026-11-30. Leaning to keep Lua (2026-12-01):** no
candidate beat it on the board (see [the Berry trial](experiments/2026-11-29-language-trials/berry-trial/README.md)
and [the WebAssembly trial](experiments/2026-11-29-language-trials/wasm-trial/README.md)), and its quirks can be eased
by the host (strict mode for globals, documented gotchas). Apart from Lua,
nothing here has been run on the board. It comes from project pages, docs and
parts of source code. "Not found" means not found in what was read. Footprints
are the projects' own claims.

## The problem

Scripts written by the user or an LLM run inside our firmware on an ESP32-S3
(16 MB flash, 8 MB PSRAM), one fresh instance per run. A language must:

1. embed as a library in our firmware, called from Rust or C;
2. have a hard memory limit set by the host;
3. be stoppable by the host, in a way the script cannot swallow;
4. run source on the device (downloaded bytecode is not accepted);
5. have a licence that suits the project.

Newer, technically innovative languages are preferred.

## Languages made for microcontrollers

| Language | Since | Licence | Distinctive | Claimed footprint |
|---|---|---|---|---|
| [MicroQuickJS](https://github.com/bellard/mquickjs) | 2025 (first commit 22 Dec) | MIT | JavaScript subset, no `malloc`, runs inside one buffer | 10 kB RAM, about 100 kB code (Arm) |
| [Toit](https://github.com/toitlang/toit) | about 2021 (unverified) | LGPL-2.1, libraries MIT | Tasks and monitors, no `async` | Not found |
| [PikaPython](https://github.com/pikasTech/PikaPython) | 2021 (earliest tag seen) | MIT | Python subset for very small chips | 4 kB RAM, 64 kB flash |
| [Berry](https://github.com/berry-lang/berry) | 2019 | MIT | Small register VM, solidification into flash | Under 40 KiB code, under 4 KiB heap (Cortex-M4) |
| [LispBM](https://github.com/svenssonjoel/lispBM) | 2020 or earlier | GPL-3.0 | Lisp with Erlang-style messages and pattern matching | Not found |
| [AtomVM](https://github.com/atomvm/AtomVM) | about 2017 (inferred) | Apache-2.0 | Erlang, Elixir and Gleam; processes | 1.75 MB flash partition for the VM |
| [MicroPython](https://github.com/micropython/micropython) | about 2014 (unverified) | MIT | Python | Not found |
| [Moddable XS](https://github.com/Moddable-OpenSource/moddable) | Not looked up | Mixed, engine headers LGPL-3.0 | Current JavaScript standard on microcontrollers | Not found |
| Lua 5.4 (today, a general embeddable language) | 1993 | MIT | | Not looked up |

## Against the needs

| Language | Embeds in our firmware | Memory limit | Stop a runaway | Runs source on device |
|---|---|---|---|---|
| **Lua** | **Yes, running** | **Tested** | **Tested, also inside `pcall`** | Yes |
| **MicroQuickJS** | C library; no ESP32 port documented | **Yes**, the buffer given to it | **Yes**, interrupt marked uncatchable (read in source) | Yes |
| Berry | C library | Replaced at build time | Periodic hook; stopping unproven, `try` may catch it | Yes |
| MicroPython | Has an embed port; appears to be one instance | Fixed heap (from its example) | Not found | Yes |
| Moddable XS | Needs its own build tools; plain ESP-IDF use not found | Creation settings and allocator hooks | Metering built in at compile time; catching not determined | Optional; modules normally precompiled |
| LispBM | C library, ESP32 listed | Not found in current docs | Evaluator can be paused; no quota found | Yes |
| PikaPython | C library | Not found | Not found | Not checked |
| AtomVM | Own ESP-IDF project; use as a library not found | Not found | Preemptive scheduler; details not read | No, compiled on a computer |
| Toit | Not documented; ships whole firmware | Not found | A task that never waits blocks the others | Not checked |

Not made for microcontrollers, so set aside here: Wren (no runaway stop found),
[Luau](https://luau.org/sandbox) (typed Lua with a designed sandbox, C++, no
ESP32 port found), Koto, Rune and Rhai (Rust), QuickJS-NG.

## MicroQuickJS in more detail

- The host passes a buffer to `JS_NewContext`; the engine allocates only there.
- `JS_SetInterruptHandler`: when the handler asks to stop, `mquickjs.c` throws an
  error flagged uncatchable, and the unwinder skips every `catch`.
- "Close to ES5", always strict. `for of` works on arrays only. The README does
  not list `let`, `const`, classes or arrow functions, so assume they are missing
  until tried.
- Its bytecode is not verified; the README says to run only trusted bytecode.
- About a year old; last commit 21 Nov 2026 (`7dbcb77`).

## Compact languages comparable to Lua

Sizes are each project's own claim, on different machines, so they compare
only roughly.

| Language | Syntax | Size claim | Host caps memory | Host stops a runaway | Licence | Latest seen |
|---|---|---|---|---|---|---|
| Lua | Own, `end` blocks | **Measured in our firmware (ESP32-S3): 79 KB core, 114 KB with the libraries we include** | Allocator, **tested** | Hook, **tested** | MIT | 5.5.1, 2026 |
| Berry | Lua-like, `def`/`end`, classes | Claims under 40 KiB; **measured on our board 133 KB at `-O2`, as Lua's 130 KB** | **Tested: host allocator, 512 KB cap** | **Tested: hook plus jump past `try`** | MIT | master Nov 2026; in Tasmota. See [the Berry trial](experiments/2026-11-29-language-trials/berry-trial/README.md) |
| Wren | Class-based, braces, fibers | VM under 4,000 semicolons | Allocator; out-of-memory unclear | None found | MIT | 0.4.0, 2021 |
| Gravity | Swift-like, classes, fibers | under 200 KB (64-bit) | Stack and recursion limits | `setaborted` flag | MIT | 0.9.9, Oct 2026 |
| Squirrel | C-like, classes, generators, coroutines | about 7k lines of C++, 100 to 150 KB | Global allocator only, not per VM | **No**: its debug hook cannot abort (source read) | MIT | 3.2, 2022 |
| Umka | Go-like, **static types** | Not found | Usage readout only | Call and return hooks only | BSD-2 | 1.5.7 |
| PocketPy | Python 3 | Not found | Allocator | `py_interrupt`, untested | MIT | 2.2.0 |
| mruby/c | Ruby subset | under 40 KB RAM | Not found | Not found | BSD-3 | Not found; needs bytecode compiled elsewhere (inferred from mruby) |
| Janet | Lisp, fibers, PEG parsing | under 1 MB in all | Allocator macros; out of memory exits by default | `janet_interpreter_interrupt`; whether a script can trap it untested | MIT | 1.43.0; has sandbox flags |
| Fe | Lisp | under 800 lines | **Fixed buffer** | Not found | MIT | 15 commits |
| Elk | JavaScript subset; no `while`, arrays or closures | 20 KB flash, about 100 bytes RAM | **Fixed buffer** | Not found | AGPL-3.0 or commercial | 3.0.0; has an ESP32 example |
| mJS | JavaScript subset, no exceptions | 50 KB flash, under 1 KB RAM | Not found | Not found | GPL-2.0 or commercial | Used in Mongoose OS |
| MicroQuickJS | JavaScript, close to ES5 | 100 KB code, 10 kB RAM (Arm) | **Fixed buffer** | **Uncatchable interrupt** (source read) | MIT | Nov 2026 |
| Jim Tcl | Tcl | 85 to 130 KB | Not found | Not found | BSD-2 | Since 2005 |
| my_basic | BASIC | under 128 KB | Allocator | Not found | MIT | Since 2011 or so |
| Kuroko | Python-like | about 500 KB | Counts bytes, no cap found | Signal raises `KeyboardInterrupt`, likely catchable by `try` | MIT | |
| Pawn | C-like, compiled to bytecode | Not found | Not found | Not found | | GitHub copy archived, moved to Codeberg |
| Cyber | Own | Not found | Not found | Not found | MIT | |

## Proposed test (not yet agreed)

On a PC, then the board: which JavaScript features work, the weather layout
(same picture, under 0.5 s), a memory limit of 512 KB, and endless loops,
including inside `try`.

## Other sources

[mquickjs.c](https://raw.githubusercontent.com/bellard/mquickjs/main/mquickjs.c),
[Berry configuration](https://raw.githubusercontent.com/berry-lang/berry/master/default/berry_conf.h),
[MicroPython embed port](https://github.com/micropython/micropython/tree/master/ports/embed),
[XS headers](https://raw.githubusercontent.com/Moddable-OpenSource/moddable/public/xs/includes/xs.h),
[LispBM docs](https://www.lispbm.com/documentation.html),
[AtomVM docs](https://doc.atomvm.org/latest),
[Toit tasks](https://docs.toit.io/language/tasks),
[Wren](https://github.com/wren-lang/wren),
[Rhai safety](https://rhai.rs/book/safety/),
[Koto](https://github.com/koto-lang/koto),
[Rune](https://github.com/rune-rs/rune),
[QuickJS-NG](https://github.com/quickjs-ng/quickjs).
