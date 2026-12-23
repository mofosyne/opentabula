# Experiments

Experiment logs: tests run on the board at one point in time, each in a dated folder with its write-up, raw data
and the script that draws it. Unlike the other docs they are not kept up to date as the code
changes: each records what was measured, on which firmware, and what was still unknown then.

- [2026-12-20-battery-drain](2026-12-20-battery-drain/README.md): the battery's discharge curve, kept
  awake from full to empty (33.1 h). Gives `power::CURVE`.
- [2026-11-30-berry-trial](2026-11-30-berry-trial/README.md): Berry instead of Lua for layouts, on the
  PC and the board. It works, but is no smaller and about a third slower, so Lua stayed.
