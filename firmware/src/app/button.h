// Watches active-low buttons from a timer, so a press made during a slow
// network or panel operation is not lost.
#pragma once

#include "press.h"

namespace app {

constexpr int MAX_BUTTONS = 3;

bool beginButtons(const int* pins, int count);  // false if the timer cannot start
ot::PressEvent takePress(int index);            // each event once

}  // namespace app
