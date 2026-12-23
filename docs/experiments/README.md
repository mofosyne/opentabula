# Experiments

Experiment logs: tests run on the board at one point in time, each in a dated folder with its write-up and
what it was made with: raw data, scripts, trial programs. Unlike the other docs they are not kept up to date as the code
changes: each records what was measured, on which firmware, and what was still unknown then.

- [2026-11-29-language-trials](2026-11-29-language-trials/README.md): what to write the firmware and the
  layouts in. Rust, WebAssembly and Berry, each tried on the board. Gives Rust with native Lua.

Measurements of one board are with that board:

- [Seeed EE04, chip cooling](../boards/seeed-ee04/experiments/2026-12-05-chip-cooling/README.md): the
  chip's own temperature after Wi-Fi, over half an hour of short wakes.
- [Seeed EE04, battery drain](../boards/seeed-ee04/experiments/2026-12-20-battery-drain/README.md): the
  battery's discharge curve, kept awake from full to empty (33.1 h). Gives the battery's figures in
  `rust/firmware/src/board.rs`.
