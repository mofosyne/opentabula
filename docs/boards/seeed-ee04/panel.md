# The panel: UC8179, 800 x 480

How the firmware drives it (`rust/firmware/src/panel.rs`) and what was measured on this board. The
design of grey drawing is in [grey.md](../../grey.md).

## Partial refresh (used by the Rust firmware for small changes, such as a clock)
The Rust firmware (`rust/firmware/src/panel.rs`, rules in `rust/core/src/clock.rs`) uses a partial refresh when at most half the screen changed, a full refresh was done less than an hour ago, and fewer than 30 partial ones since. After a sleep it draws the old picture again from the time and battery it was drawn with, and uses it only if its hash matches the picture on the panel; otherwise it does a full refresh. Not yet checked over days, or in the cold.
Measured on this board (2026-11-29), BUSY time: full 3.86 s, partial 0.88 s (4.3 s and 1.19 s including reset, transfer and power off). User judged the framed area clean after 10 partial updates (one visual check, indoors; temperature range and long-term effect untested). Test: `pio run -d firmware -e partialtest -t upload`.
- Command values (forced temperature `E0 02`, `E5 6E`; window `91`/`90`) follow Seeed's [UC8179_Defines.h](https://github.com/Seeed-Studio/Seeed_GFX/blob/master/TFT_Drivers/UC8179_Defines.h), which showed no licence statement; the driver code is our own.
- [Waveshare's precautions](https://www.waveshare.com/wiki/7.5inch_e-Paper_HAT_Manual) for a 7.5" panel (not confirmed to be this one): full refresh after several partial ones or the image can be damaged; refresh interval of at least 180 s recommended; at least one refresh every 24 hours.

## Grey levels

First trial, 2026-12-22. The panel shows 4 grey levels with waveforms loaded into the controller's registers, as TRMNL's
firmware does since 1.6 ([its blog post](https://trmnl.com/blog/custom-luts)). `panel grey` on the
USB console draws four bands, white to black, with waveforms of our own (`Panel::show_grey`): the
pixel's bits in the 0x10 and 0x13 buffers pick one of four tables; each clears, drives to white,
then pushes toward black for 0, 4, 10 or 24 frames (arguments: `panel grey W L D B VCOM`).
- On this board: the owner saw 4 distinct shades. BUSY 1.87 s, 2.3 s in all, at room temperature.
  Not tried cold, nor checked for ghosting or over time.
- This first trial's waveform was not DC balanced, and its VCOM (0x82 = 0x26) a guess. The one
  in use now is balanced, with VCOM 0x00: below.
- GxEPD2_4G has 4-grey tables for this panel (GDEY075T7), but no licence, so none were copied.

### With the balanced waveform

Seen on the board, 2026-12-22: the balanced waveform (2.4 s) gave a clean screen, with the
light fill and crisp text (the owner's look, indoors, after one refresh). With step 4, the small
dark grey text (the week's lows and rain, 18 px) read fine too (2026-12-22, the same way).

The white was a little less bright than after the stock refresh. On the board (2026-12-23,
the owner's look): a longer white drive (48 frames) made no difference; VCOM near 0 V (0x82 =
0x00, from 0x26) helped; ending white with a push toward white, instead of 24 idle frames,
helped more. Both are now the defaults. The grey refresh takes 2.9 s. Switching between the two
(`grey on` / `grey off` on the USB console, same scene), the owner saw the same white.
