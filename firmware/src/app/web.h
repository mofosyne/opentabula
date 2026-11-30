// The device's web interface. Requests are served from pollWeb(), on the same
// task that draws, so the frame never changes while it is being sent.
#pragma once

#include <string>

#include "settings.h"
#include "slots.h"

namespace app {

struct WebSources {
    // Each fills its text when the reply is 200. `code` may be empty.
    ot::Reply (*screen)(const std::string& code, std::string& png);  // secrets hidden
    ot::Reply (*slots)(const std::string& code, std::string& json);
    ot::Value (*status)();
    // Authorises and validates a change; applying it happens after the reply.
    ot::Reply (*change)(ot::Endpoint endpoint, const std::string& code, const ot::Form& form);
};

void beginWeb(const WebSources& sources);  // once, after Wi-Fi has started
void pollWeb();

}  // namespace app
