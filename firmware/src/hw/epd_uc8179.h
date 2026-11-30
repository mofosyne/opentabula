// Minimal UC8179 / GD7965 driver: full refresh of a 1 bpp 800x480 frame.
#pragma once

#include <stddef.h>
#include <stdint.h>

namespace epd {

// Level changes seen on the BUSY pin during one refresh, in ms after the
// refresh command. Recorded so the polarity is measured, not assumed.
struct BusyLog {
    static constexpr int MAX = 8;
    int level_before;  // just before the refresh command
    int level_after;   // when we stopped watching
    int count;
    uint32_t at_ms[MAX];
    int level[MAX];
};

// Sends the frame, does one full refresh, then puts the panel to deep sleep.
// PWR_EN must already be high. False if BUSY did not signal a completed refresh.
bool show(const uint8_t* frame, size_t len, BusyLog& log);

// A rectangle of the panel. x and w must be multiples of 8.
struct Window {
    int x, y, w, h;
};

// Experimental: redraws only `window`, much faster than show() but leaving some
// of the old image behind, so show() is still needed now and then. `previous`
// must be the full frame now on the panel. Both frames are full size.
bool showPartial(const uint8_t* previous, const uint8_t* frame, Window window, BusyLog& log);

}  // namespace epd
