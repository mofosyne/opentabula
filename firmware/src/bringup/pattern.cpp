#include "pattern.h"

#include <string.h>

namespace pattern {
namespace {

void black(uint8_t* frame, int x, int y) {
    frame[y * (WIDTH / 8) + x / 8] &= ~(0x80 >> (x % 8));
}

// Fills the rectangle with black wherever keep(dx, dy) is true.
template <typename F>
void fill(uint8_t* frame, int x, int y, int w, int h, F keep) {
    for (int dy = 0; dy < h; dy++)
        for (int dx = 0; dx < w; dx++)
            if (keep(dx, dy)) black(frame, x + dx, y + dy);
}

void rect(uint8_t* frame, int x, int y, int w, int h) {
    fill(frame, x, y, w, h, [](int, int) { return true; });
}

}  // namespace

void draw(uint8_t* frame) {
    memset(frame, 0xFF, FRAME_BYTES);

    // 1 px border: all four edges must be visible.
    rect(frame, 0, 0, WIDTH, 1);
    rect(frame, 0, HEIGHT - 1, WIDTH, 1);
    rect(frame, 0, 0, 1, HEIGHT);
    rect(frame, WIDTH - 1, 0, 1, HEIGHT);

    // Letter F, top left: shows rotation and mirroring.
    rect(frame, 40, 40, 40, 200);
    rect(frame, 80, 40, 100, 40);
    rect(frame, 80, 120, 70, 40);

    // One small square, top right.
    rect(frame, WIDTH - 88, 40, 48, 48);

    // Fine detail: 8 px checkerboard, 1 px vertical and horizontal stripes.
    fill(frame, 240, 40, 160, 160, [](int x, int y) { return ((x / 8) + (y / 8)) % 2 == 0; });
    fill(frame, 440, 40, 120, 160, [](int x, int) { return x % 2 == 0; });
    fill(frame, 600, 120, 120, 80, [](int, int y) { return y % 2 == 0; });

    // 1, 2 and 3 blocks along the bottom, left to right.
    for (int group = 0; group < 3; group++)
        for (int i = 0; i <= group; i++) rect(frame, 80 + group * 260 + i * 48, 360, 32, 64);
}

}  // namespace pattern
