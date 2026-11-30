#pragma once

#include <string>

#include "slots.h"

namespace ot {

// Bytes that are not valid UTF-8 become U+FFFD; non-finite numbers become null.
std::string toJson(const Value& value);

}  // namespace ot
