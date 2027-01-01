# Plan

**Updated 2027-01-01.** What works, what is next, and what waits for someone to want it. The principles and design
decisions are in [CONTEXT.md](CONTEXT.md) (sections 1 and 5). The first plan, in phases, was of 2026-12-01; most of it is
built, and it is in this file's Git history.

OpenTabula is **subject to change** until someone asks for it to be stable: an
[issue](https://github.com/mofosyne/opentabula/issues/new?title=Please%20keep%20this%20stable) is enough to start that talk.

## How we work

- Use it, find what gets in the way, fix that. Everyday use decides what is next, more than this list does.
- One board so far. Work done without it is checked with the emulator, host tests and CI, then listed in
  [board-todo.md](board-todo.md) until someone has tried it on the display.
- Lua first, and only what a real screen needs.

## Works now

"Built" means that the code is there and its tests pass. What was tried on the board, and what was not, is in
[board-todo.md](board-todo.md) and the document linked.

| Part | State |
|---|---|
| Firmware in Rust | In use on one board, in place of the C++ firmware. Installed from the website |
| Setup | Access point, or USB through the website's helper; one question at a time; settings menu, reset and OEM setup on the device |
| Screens | Widgets on a grid, up to five saved screens, ready-made screens, an editor on the device with a preview it draws itself |
| Data | Weather, calendar, news feeds, bin days, fire danger and air quality, fetched on a schedule from hosts the owner allows |
| Lua modules | `json`, `time`, `text`, `qr`, `xml`, `ical`, `http`, `data` ([app-contract.md](app-contract.md)) |
| Packages | Added by address, allowed by holding the top button; not signed |
| Updates | From the web page or the website, back to the old one if the new one fails ([updates.md](updates.md)); not signed |
| Page apps | A sticky note and a room booking, with export, import and local feeds |
| Battery | Deep sleep, a log of readings, days left ([sleep.md](sleep.md)), and a calculator on the website |
| Grey | Four levels ([grey.md](grey.md)); longer checks on the board are left |

## Next

1. **Setup and everyday use without help.** Someone new gets from the box to a useful screen, and always sees what is
   still to set and where.
2. **Clear the board tests** in [board-todo.md](board-todo.md), most of all: setup from a phone, a real calendar, the
   buttons, updates, OEM setup, and a full charge in normal use.
3. **Fix what those find** before adding more widgets.

## Later, if someone wants it

Nothing here is promised. An issue that says what you would use it for moves it up.

- **Signed** packages and firmware ([updates.md](updates.md), "Open decisions").
- **HTTPS from the device**, so that passwords travel encrypted. Its memory and speed on the board must be measured first;
  browsers would warn about the certificate.
- **The rest of the local address rules**: check the address a name resolves to, and warn when one source reaches both
  the local network and the internet.
- **Page apps**: a `.local` name and access codes for them, the sticky note as a package, two displays together.
- **Sockets for Lua**, then MQTT and an OpenDisplay receiver and sender; a gateway for several screens (issue #11).
- **Other panels and sizes** (issue #14), images (PNG or BMP to the panel's levels), CalDAV.
- **Code editor**: show how a source's data reaches its widgets (issue #13).

## Not planned

- **A preview compiled to WebAssembly.** The device draws the editor's preview, and the emulator draws the same picture
  on a PC.
- **WebAssembly apps on the device**: 5.0 s against 46 ms in the trial ([CONTEXT.md](CONTEXT.md)).
- **Bluetooth**, and server apps on their own ports.
- **New features in the C++ firmware.** It is frozen: fixes only.

## Risks

- One board and few users: what was not tried may not work.
- Lua's C code is not walled off; a flaw there reaches the firmware.
- Some data comes from services that can change or stop (bin days, fire danger, air quality).
- Each widget, screen and setting is one more thing to keep working.
