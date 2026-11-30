#pragma once

#include "pages.h"

namespace app {

// A QR code for `text`; empty on failure.
ot::QrCode makeQr(const char* text);

}  // namespace app
