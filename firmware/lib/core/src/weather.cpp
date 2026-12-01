#include "weather.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>

namespace ot {
namespace {

// Not a general JSON parser: it finds the keys of this one flat answer.

// The text between the brackets of `"key":[...]` after `from`; empty when absent.
std::string arrayOf(const std::string& json, size_t from, const std::string& key) {
    const std::string needle = "\"" + key + "\":[";
    const size_t at = json.find(needle, from);
    if (at == std::string::npos) return {};
    const size_t start = at + needle.size();
    const size_t end = json.find(']', start);
    return end == std::string::npos ? std::string() : json.substr(start, end - start);
}

std::vector<std::string> items(const std::string& list) {
    std::vector<std::string> out;
    size_t pos = 0;
    while (!list.empty() && pos <= list.size()) {
        size_t comma = list.find(',', pos);
        if (comma == std::string::npos) comma = list.size();
        std::string item = list.substr(pos, comma - pos);
        if (item.size() >= 2 && item.front() == '"') item = item.substr(1, item.size() - 2);
        out.push_back(std::move(item));
        pos = comma + 1;
    }
    return out;
}

bool numberOf(const std::string& json, size_t from, const std::string& key, double& out) {
    const std::string needle = "\"" + key + "\":";
    const size_t at = json.find(needle, from);
    if (at == std::string::npos) return false;
    const char* start = json.c_str() + at + needle.size();
    char* end = nullptr;
    out = strtod(start, &end);
    return end != start;
}

// The string under `key`, with "\/" unescaped; empty when absent.
std::string textOf(const std::string& json, const std::string& key) {
    const std::string needle = "\"" + key + "\":\"";
    const size_t at = json.find(needle);
    if (at == std::string::npos) return {};
    std::string out;
    for (size_t i = at + needle.size(); i < json.size() && json[i] != '"' && out.size() < 64; i++)
        if (json[i] != '\\') out += json[i];
    return out;
}

// A numeric item, rounded; absent or "null" gives nil.
Value rounded(const std::vector<std::string>& list, size_t i) {
    if (i >= list.size()) return {};
    char* end = nullptr;
    const double v = strtod(list[i].c_str(), &end);
    if (end == list[i].c_str() || !(fabs(v) < 1e6)) return {};
    return Value(static_cast<int>(lround(v)));
}

// A numeric item to one decimal place; absent or "null" gives nil.
Value tenths(const std::vector<std::string>& list, size_t i) {
    if (i >= list.size()) return {};
    char* end = nullptr;
    const double v = strtod(list[i].c_str(), &end);
    if (end == list[i].c_str() || !(fabs(v) < 1e6)) return {};
    return Value(static_cast<double>(lround(v * 10)) / 10);
}

}  // namespace

std::string openMeteoUrl(double latitude, double longitude, int days) {
    char buf[360];
    snprintf(buf, sizeof buf,
             "https://api.open-meteo.com/v1/forecast?latitude=%.2f&longitude=%.2f"
             "&current=temperature_2m,weather_code&hourly=temperature_2m"
             "&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,uv_index_max"
             "&timezone=auto&forecast_days=%d",
             latitude, longitude, days);
    return buf;
}

bool parseOpenMeteo(const std::string& json, const std::string& place, Value& slot, long& utc_offset_seconds,
                    std::string* zone) {
    const size_t daily = json.find("\"daily\":{");
    if (daily == std::string::npos) return false;
    const auto dates = items(arrayOf(json, daily, "time"));
    if (dates.empty()) return false;

    double number = 0;
    utc_offset_seconds = numberOf(json, 0, "utc_offset_seconds", number) && fabs(number) <= 18 * 3600
                             ? static_cast<long>(number)
                             : 0;

    slot = Value::map();
    slot.set("place", place);
    if (zone) *zone = textOf(json, "timezone");

    const size_t current = json.find("\"current\":{");
    if (current != std::string::npos && numberOf(json, current, "temperature_2m", number) && fabs(number) < 1e6) {
        Value now = Value::map();
        now.set("temp", static_cast<int>(lround(number)));
        if (numberOf(json, current, "weather_code", number)) now.set("code", static_cast<int>(number));
        slot.set("now", std::move(now));
    }

    const auto codes = items(arrayOf(json, daily, "weather_code"));
    const auto maxes = items(arrayOf(json, daily, "temperature_2m_max"));
    const auto mins = items(arrayOf(json, daily, "temperature_2m_min"));
    const auto rain = items(arrayOf(json, daily, "precipitation_probability_max"));
    const auto uv = items(arrayOf(json, daily, "uv_index_max"));
    const size_t hourly = json.find("\"hourly\":{");
    std::vector<std::string> times, temps;
    if (hourly != std::string::npos) {
        times = items(arrayOf(json, hourly, "time"));
        temps = items(arrayOf(json, hourly, "temperature_2m"));
    }

    Value days = Value::list();
    for (size_t i = 0; i < dates.size() && i < 16; ++i) {
        Value day = Value::map();
        day.set("date", dates[i]);
        day.set("code", rounded(codes, i));
        day.set("max", rounded(maxes, i));
        day.set("min", rounded(mins, i));
        day.set("rain", rounded(rain, i));
        day.set("uv", rounded(uv, i));
        // From the hourly list: `temps`, one per hour of the day by the hour in
        // its time (temps[1] is 00:00; nil where missing; on a daylight saving
        // day a repeated hour keeps its first value), and 08:00, 12:00, 16:00.
        Value hours = Value::list();
        for (int hour = 0; hour < 24; ++hour) hours.push(Value());
        std::vector<bool> filled(24, false);
        for (size_t h = 0; h < times.size() && h < temps.size(); ++h) {
            if (times[h].size() < 13 || times[h].compare(0, 10, dates[i]) != 0) continue;
            const int hour = atoi(times[h].substr(11, 2).c_str());
            if (hour < 0 || hour > 23) continue;
            if (!filled[hour]) {
                hours.items[hour] = tenths(temps, h);
                filled[hour] = true;
            }
            if (hour == 8) day.set("morning", rounded(temps, h));
            if (hour == 12) day.set("midday", rounded(temps, h));
            if (hour == 16) day.set("afternoon", rounded(temps, h));
        }
        day.set("temps", std::move(hours));
        days.push(std::move(day));
    }
    slot.set("days", std::move(days));
    return true;
}

}  // namespace ot
