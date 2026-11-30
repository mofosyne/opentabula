#include "settings.h"

#include <math.h>
#include <stdlib.h>

namespace ot {

namespace {

constexpr char ALPHABET[] = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";  // no 0 O 1 I

std::string trimmed(const std::string& s) {
    const size_t from = s.find_first_not_of(' ');
    return from == std::string::npos ? std::string() : s.substr(from, s.find_last_not_of(' ') - from + 1);
}

bool hasControl(const std::string& s) {
    for (char c : s)
        if (static_cast<uint8_t>(c) < 0x20 || c == 0x7F) return true;
    return false;
}

bool parseDegrees(const std::string& field, double limit, double& out) {
    const std::string s = trimmed(field);
    if (s.empty() || s.find_first_not_of("+-.0123456789") != std::string::npos) return false;
    char* end = nullptr;
    out = strtod(s.c_str(), &end);
    return *end == '\0' && fabs(out) <= limit;
}

bool validPassword(const std::string& s) {
    if (s.empty()) return true;  // open network
    if (s.size() == 64) return s.find_first_not_of("0123456789abcdefABCDEF") == std::string::npos;
    return s.size() >= 8 && s.size() <= 63 && !hasControl(s);
}

// The reply that refuses a request, or status 200 when the code is right.
Reply checkCode(AccessCode& access, const std::string& code) {
    switch (access.check(code)) {
        case AccessCode::Result::Closed:
            return {403, "Open the settings page on the device first (middle button)."};
        case AccessCode::Result::Locked:
            return {429, "Too many wrong codes. Close and reopen the settings page on the device."};
        case AccessCode::Result::Wrong: return {401, "Wrong code. Use the one on the device's screen."};
        case AccessCode::Result::Ok: break;
    }
    return {200, ""};
}

}  // namespace

bool normalizeCalendarUrl(std::string& url) {
    std::string s = trimmed(url);
    const auto starts = [&](const char* prefix) {
        size_t i = 0;
        for (; prefix[i]; i++)
            if (i >= s.size() || (s[i] | 0x20) != (prefix[i] | 0x20)) return false;
        return true;
    };
    if (starts("webcal://"))
        s = "https://" + s.substr(9);
    else if (starts("https://"))
        s = "https://" + s.substr(8);
    else
        return false;
    if (s.size() > 1000 || s.size() == 8 || s[8] == '/') return false;
    for (char c : s)
        if (static_cast<uint8_t>(c) <= 0x20 || static_cast<uint8_t>(c) >= 0x7F) return false;
    url = s;
    return true;
}

Reply allowReading(bool private_data, AccessCode& access, const std::string& code) {
    if (!private_data) return {200, ""};
    const Reply reply = checkCode(access, code);
    if (reply.status == 200) return reply;
    if (reply.status == 429) return reply;
    return {reply.status,
            "Hidden because a calendar is set. To view, open the settings page on the device (middle button) and use "
            "its code."};
}

std::string randomText(int length, uint32_t (*random)()) {
    std::string text;
    for (int i = 0; i < length; i++) text += ALPHABET[random() % 32];
    return text;
}

void AccessCode::open(uint32_t (*random)()) {
    code_ = randomText(LENGTH, random);
    failures_ = 0;
}

std::string AccessCode::display() const {
    return isOpen() ? code_.substr(0, LENGTH / 2) + "-" + code_.substr(LENGTH / 2) : std::string();
}

AccessCode::Result AccessCode::check(const std::string& given) {
    if (!isOpen()) return Result::Closed;
    if (failures_ >= MAX_FAILURES) return Result::Locked;
    std::string plain;
    for (char c : given)
        if (c != '-' && c != ' ') plain += c >= 'a' && c <= 'z' ? static_cast<char>(c - 'a' + 'A') : c;
    if (plain.empty()) return Result::Wrong;  // not a guess
    // Compare every character, so the time taken says nothing about the code.
    unsigned difference = plain.size() ^ code_.size();
    for (size_t i = 0; i < code_.size(); i++) difference |= (i < plain.size() ? plain[i] : 0) ^ code_[i];
    if (difference == 0) return Result::Ok;
    failures_++;
    return Result::Wrong;
}

Reply acceptChange(Endpoint endpoint, AccessCode& access, const std::string& code, const Form& form, Change& change,
                   bool own_link) {
    const Reply refusal = checkCode(access, code);
    if (refusal.status != 200) return refusal;

    Change next;
    if (endpoint == Endpoint::Location) {
        next.place = trimmed(form.place);
        next.move = !trimmed(form.latitude).empty() || !trimmed(form.longitude).empty();
        if (next.move) {
            if (!parseDegrees(form.latitude, 90, next.latitude))
                return {400, "Latitude must be from -90 to 90. Leave both blank to keep the current position."};
            if (!parseDegrees(form.longitude, 180, next.longitude))
                return {400, "Longitude must be from -180 to 180. Leave both blank to keep the current position."};
        } else if (next.place.empty()) {
            return {400, "Nothing to change: fill in a name, or a latitude and longitude."};
        }
        if (next.place.size() > 40 || hasControl(next.place)) return {400, "Place name must be at most 40 bytes."};
        next.kind = Change::Kind::Location;
        change = next;
        if (next.move) return {202, "Saved. Fetching the forecast for the new position."};
        return {202, "Saved the name. The forecast still uses the same latitude and longitude."};
    }
    if (endpoint == Endpoint::Wifi) {
        if (form.ssid.empty() || form.ssid.size() > 32 || hasControl(form.ssid))
            return {400, "Network name must be 1 to 32 bytes."};
        if (!validPassword(form.password))
            return {400, "Password must be 8 to 63 characters, 64 hex digits, or empty for an open network."};
        next.ssid = form.ssid;
        next.password = form.password;
        next.kind = Change::Kind::Wifi;
        change = next;
        return {202,
                "Trying the new network. If that fails, the device returns to the current one. "
                "Its address may change; check the settings page."};
    }
    if (endpoint == Endpoint::Calendar) {
        next.kind = Change::Kind::Calendar;
        if (form.remove.empty()) {
            if (!own_link)
                return {403,
                        "To keep the address private, add a calendar over the device's own access point (top button on "
                        "its settings page) or over USB."};
            next.calendar = form.url;
            if (!normalizeCalendarUrl(next.calendar))
                return {400, "Paste the calendar's address. It starts with https:// or webcal://."};
        }
        change = next;
        if (next.calendar.empty()) return {202, "Calendar removed."};
        return {202, "Saved. Loading the calendar."};
    }
    return {404, "No such setting."};
}

}  // namespace ot
