// Open-Meteo forecast (https://open-meteo.com): request URL and parser.
// Adapted from mofosyne/crosspoint-reader lib/FeedReader/Weather (MIT).
#pragma once

#include <string>

#include "slots.h"

namespace ot {

std::string openMeteoUrl(double latitude, double longitude, int days);

// Turns the JSON answer into the "weather" slot. False when it holds no daily
// forecast. utc_offset_seconds is the offset of the location's time zone, and
// `zone` (if wanted) its name, empty when the answer has none.
bool parseOpenMeteo(const std::string& json, const std::string& place, Value& slot, long& utc_offset_seconds,
                    std::string* zone = nullptr);

}  // namespace ot
