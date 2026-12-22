# Grey levels: plan

**Status, 2026-12-22:** steps 1 to 4 done: the canvas, Lua (`LIGHT`, `DARK`), the emulator and the device draw grey; charts, weather icons and the week use it. Step 5 (longer checks on the board) to do. The panel shows 4 levels with our own waveforms (`panel grey`
on the USB console; [CONTEXT.md](CONTEXT.md#grey-levels-trial-2026-12-22)).

## The idea: keep the 1-bit frame, add a second plane

The controller takes each pixel from two bits: one in the 0x10 buffer, one in 0x13.

| Level | 0x13 (today's frame) | 0x10 (new "tone" plane) |
|---|---|---|
| White | 1 | 1 |
| Light grey | 1 | 0 |
| Dark grey | 0 | 1 |
| Black | 0 | 0 |

Today's frame is the 0x13 buffer unchanged: light grey reads as white and dark grey as black.
So the 1-bit frame stays a fair picture of the screen, and everything that uses it keeps working:
the partial refresh, the hash that skips unchanged pictures, the C++ comparison in CI.
A picture with no grey has a tone plane equal to the frame, and is shown as now.

## Steps

1. **Core** (`rust/core/src/canvas.rs`): `Color` gains `Light` and `Dark`. `Canvas` takes an
   optional tone plane; without one, Light draws white and Dark black. Host tests for each level.
2. **Lua host and emulator:** `LIGHT` and `DARK` beside `BLACK` and `WHITE` wherever a colour is
   taken. The emulator writes 2-bit greyscale PNGs (`png.rs`; standard PNG bit depth 2). The
   gallery and screen pictures follow. Regenerate `docs/api.md`.
3. **Firmware:**
   - A second 48 KB plane (PSRAM).
   - Refresh: no grey in the picture, as now. Grey, a full refresh with our waveform. A partial
     refresh only if the window holding every change (in either plane) has no grey before or
     after, so a clock beside a grey graph still changes with a partial refresh.
   - A DC-balanced waveform: as much push toward black as toward white in each table. The trial's
     is not. Plan: an extra black phase before the clear, of 20 frames less the grey push.
   - `/screen.png` in 2 bits.
4. **Widgets**, where grey helps and text stays black: the fill under graphs, grid lines, the
   shading of weather icons, the week's lows and rain.
Seen on the board, 2026-12-22: the balanced waveform (2.4 s) gave a clean screen, with the
light fill and crisp text (the owner's look, indoors, after one refresh). With step 4, the small
dark grey text (the week's lows and rain, 18 px) read fine too (2026-12-22, the same way).

The white was a little less bright than after the stock refresh. On the board (2026-12-23,
the owner's look): a longer white drive (48 frames) made no difference; VCOM near 0 V (0x82 =
0x00, from 0x26) helped; ending white with a push toward white, instead of 24 idle frames,
helped more. Both are now the defaults. The grey refresh takes 2.9 s. Switching between the two
(`grey on` / `grey off` on the USB console, same scene), the owner saw the same white.

5. **Check on the board:** refresh time and charge used, against the 3.9 s full refresh; ghosting
   after many grey refreshes; the shades in the cold (frame counts may need the panel's
   temperature); the VCOM value (0x82), now a guess.

## Open questions

- Should light grey in the 1-bit picture be a dither rather than white, so a graph's fill still
  shows in CI pictures and older builds? Dither changes the hash more often.
- A clock scene with grey: is a grey full refresh each minute, when the window touches grey,
  acceptable? Probably keep grey out of the clock's box instead.
- The trial refresh took 1.9 s, less than the stock full refresh (3.9 s). If it holds with a
  balanced waveform, grey could also be the cheaper full refresh. Not measured.
