// The device's HTTP endpoints. The web server registers its routes from this
// table, and the API document is generated from it, so the two cannot drift.
#pragma once

#include <string>

namespace ot {

enum class Endpoint { Page, Screen, Status, SlotData, Api, Location, Wifi, Calendar };

struct Route {
    Endpoint endpoint;
    bool post;
    const char* path;
    const char* content_type;
    const char* doc;
};

constexpr Route ROUTES[] = {
    {Endpoint::Page, false, "/", "text/html; charset=utf-8", "Web page: the current screen, status and settings."},
    {Endpoint::Screen, false, "/screen.png", "image/png",
     "What is on the panel now: 800x480, 1-bit. On the settings page the QR code and access code are blanked. With a "
     "calendar set, the main screen is private: send the code in `X-Code` to get it, as it would be drawn now."},
    {Endpoint::Status, false, "/status.json", "application/json",
     "Network, battery, last update and script result. `screen_version` changes when the screen does."},
    {Endpoint::SlotData, false, "/slots.json", "application/json",
     "Every slot with its current value, as `slot(name)` returns it. `{}` when there is no data. With a calendar set, "
     "needs the code in `X-Code`."},
    {Endpoint::Api, false, "/api.md", "text/markdown; charset=utf-8", "This document."},
    {Endpoint::Location, true, "/settings/location", "text/plain; charset=utf-8",
     "Fields `latitude` and `longitude` (both, or neither to keep them) and `place` (a label up to 40 bytes; blank "
     "keeps it). Saves and fetches a new forecast."},
    {Endpoint::Wifi, true, "/settings/wifi", "text/plain; charset=utf-8",
     "Fields `ssid`, `password` (empty for an open network). Tries the network and saves it only if it can join."},
    {Endpoint::Calendar, true, "/settings/calendar", "text/plain; charset=utf-8",
     "Field `url` (an iCalendar `https://` or `webcal://` address), accepted only over the device's own access point; "
     "or `remove=1`, accepted from anywhere. The address is never returned."},
};

// HTTP endpoints followed by the draw API.
std::string apiDocument();

}  // namespace ot
