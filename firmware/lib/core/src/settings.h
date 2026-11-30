// Who may change settings or read private data over the network, and which
// changes are acceptable.
#pragma once

#include <stdint.h>

#include <string>

#include "webapi.h"

namespace ot {

// A one-time code shown on the panel while the settings page is open. Changes
// are accepted only with it, so they need someone who can see the device.
class AccessCode {
public:
    static constexpr int LENGTH = 8;         // 40 bits
    static constexpr int MAX_FAILURES = 10;  // then refused until reopened

    enum class Result { Ok, Closed, Wrong, Locked };

    void open(uint32_t (*random)());  // a fresh code
    void close() { code_.clear(); }
    bool isOpen() const { return !code_.empty(); }
    const std::string& text() const { return code_; }  // empty when closed
    std::string display() const;                        // "ABCD-EFGH"
    // Case, spaces and dashes in `given` do not matter.
    Result check(const std::string& given);

private:
    std::string code_;
    int failures_ = 0;
};

// `length` characters from the access code's alphabet (no 0 O 1 I).
std::string randomText(int length, uint32_t (*random)());

struct Form {
    std::string latitude, longitude, place, ssid, password;
    std::string url, remove;  // the calendar
};

struct Change {
    enum class Kind { None, Location, Wifi, Calendar };
    Kind kind = Kind::None;
    bool move = false;  // latitude and longitude were given
    double latitude = 0, longitude = 0;
    std::string place, ssid, password;  // an empty place keeps the current name
    std::string calendar;               // its https address; empty removes it
};

// Tidies a calendar address ("webcal://" becomes "https://"). False unless it is
// a usable https one.
bool normalizeCalendarUrl(std::string& url);

struct Reply {
    int status;  // HTTP
    std::string message;
};

// Checks the code, then the fields. `change` is filled only for a 202 reply;
// applying it is the caller's job. `own_link` says the request came over the
// device's own access point, the only way a calendar address is taken from the
// web: anyone on a shared network could read it on the way.
Reply acceptChange(Endpoint endpoint, AccessCode& access, const std::string& code, const Form& form, Change& change,
                   bool own_link = false);

// Whether the screen and slot data may be read: freely while nothing private is
// set, otherwise (200) only with the code.
Reply allowReading(bool private_data, AccessCode& access, const std::string& code);

}  // namespace ot
