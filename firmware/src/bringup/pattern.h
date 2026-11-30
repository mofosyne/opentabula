// Bring-up test pattern. Plain C++ so it can also be rendered on a host.
// Frame format: 800x480, 1 bpp, row-major, MSB leftmost, 1 = white.
#pragma once

#include <stddef.h>
#include <stdint.h>

namespace pattern {

constexpr int WIDTH = 800;
constexpr int HEIGHT = 480;
constexpr size_t FRAME_BYTES = WIDTH / 8 * HEIGHT;

void draw(uint8_t* frame);

}  // namespace pattern
