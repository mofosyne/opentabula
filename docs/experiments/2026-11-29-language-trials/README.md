# Language trials, 2026-11-29 to 2026-12-01

What should the firmware be written in, and what should layouts be written in? Three throwaway
programs, each run on the board. They are not the firmware, and are not kept up to date with it.

| Trial | Question | Result |
|---|---|---|
| [rust-trial](rust-trial/README.md) | Can Rust do what the firmware needs: Lua under limits, the panel, Wi-Fi, HTTPS? | Yes. The firmware was ported to Rust |
| [wasm-trial](wasm-trial/README.md) | Can layouts run in a WebAssembly sandbox (Lua inside WAMR)? | Works, but the weather layout took 5.0 s against 46 ms native. Not used |
| [berry-trial](berry-trial/README.md) | Is Berry a better layout language than Lua? | Works, about a third slower and no smaller. Not used |

Together they gave the present design: Rust, with native Lua for layouts. Other languages were compared
on paper: [script-languages.md](../../script-languages.md).

**Running them today:** `rust-trial` still builds. `wasm-trial` and `berry-trial` do not: they use the
`weather` module that `rust/core` lost in commit `da7934d`. Check out the commit before it to run them.
After moving a trial's folder, delete its old `target/` first: ESP-IDF's build remembers the path.

The folders were at the top of the repository until 2026-12-23. The setup for building, which was in
`rust-trial`, is now [rust/esp](../../../rust/esp/README.md).
