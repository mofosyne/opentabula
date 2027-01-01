# Contributing to OpenTabula

Thanks for helping. OpenTabula is free software (GPL-3.0-or-later, see [LICENSE](LICENSE)).
By sending a change you agree it is released under that licence. Only send code you
wrote or that has a compatible licence, and say where it came from.

## Start here
- [docs/CONTEXT.md](docs/CONTEXT.md): principles and architecture.
- [docs/boards/seeed-ee04/README.md](docs/boards/seeed-ee04/README.md): the pins and schematic of the one board supported so far.
- [docs/plan.md](docs/plan.md): what works and what is next; [docs/board-todo.md](docs/board-todo.md): what needs a real board.
- [layouts/README.md](layouts/README.md): writing widgets and scenes (Lua).

## No board needed
Layouts, widgets, `rust/core`, docs and the website are checked with the emulator
and host tests. You need a C/C++ compiler, `make` and stable Rust.

```bash
tools/check.sh
```

Render and look at the picture after changing a widget (commands in [CLAUDE.md](CLAUDE.md)).
Firmware changes (`rust/firmware`) need the board; say clearly what you did not try on hardware.

## Principles
- **Privacy:** nothing may send user data to an outside service without the owner's
  agreement. Calendar data never reaches code that can use the network.
- **Lua first:** protocols and service glue go in Lua. Rust core stays dependency-free.
- The C++ firmware in `firmware/` is frozen: fixes only.
- Minimum infrastructure: the device should work self-contained.
- New dependencies need discussion first, and an entry in [docs/licenses.md](docs/licenses.md).

## Pull requests
Work on a branch. Keep changes small, run `tools/check.sh`, explain what changed and
what is unverified. Use plain, short sentences in docs. Disagreement is welcome: open
an issue first for larger ideas.
