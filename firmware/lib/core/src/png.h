// The frame as a PNG, so a browser or a tool can see what is on the panel.
#pragma once

#include <stdint.h>

#include <string>

namespace ot {

// 800x480, 1-bit greyscale, stored uncompressed (about 48 KB).
std::string encodePng(const uint8_t* frame);

}  // namespace ot
