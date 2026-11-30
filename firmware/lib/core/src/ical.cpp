#include "ical.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <algorithm>
#include <cstdint>
#include <vector>

namespace ot {
namespace {

constexpr long long DAY = 86400;
constexpr long SLACK = 2;         // days either side, for time zones
constexpr long LOOK_BACK = 31;    // days: the longest repeating event followed
constexpr long MAX_WALK = 80000;  // days stepped through to count a COUNT rule
constexpr size_t MAX_ZONES = 20, MAX_OBSERVANCES = 64, MAX_EXCEPTIONS = 100, MAX_DEPTH = 8;
constexpr size_t MAX_TITLE = 120, MAX_ID = 200, MAX_FOUND = 400;

// ---------------------------------------------------------------- dates

// Days since 1970-01-01 and back (H. Hinnant, "chrono-Compatible Low-Level Date Algorithms").
long daysFromCivil(int y, int m, int d) {
    y -= m <= 2;
    const int era = (y >= 0 ? y : y - 399) / 400;
    const unsigned yoe = static_cast<unsigned>(y - era * 400);
    const unsigned doy = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1;
    const unsigned doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return era * 146097L + static_cast<long>(doe) - 719468;
}

struct Civil {
    int year, month, day;
};

Civil civilFromDays(long z) {
    z += 719468;
    const long era = (z >= 0 ? z : z - 146096) / 146097;
    const unsigned doe = static_cast<unsigned>(z - era * 146097);
    const unsigned yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    const unsigned doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    const unsigned mp = (5 * doy + 2) / 153;
    const int d = doy - (153 * mp + 2) / 5 + 1;
    const int m = mp < 10 ? mp + 3 : mp - 9;
    return {static_cast<int>(yoe + era * 400 + (m <= 2)), m, d};
}

int monthLength(int y, int m) {
    const int next_y = m == 12 ? y + 1 : y, next_m = m == 12 ? 1 : m + 1;
    return static_cast<int>(daysFromCivil(next_y, next_m, 1) - daysFromCivil(y, m, 1));
}

int weekdayOf(long day) { return static_cast<int>(((day + 4) % 7 + 7) % 7); }  // 0 = Sunday

long dayOf(long long seconds) { return static_cast<long>((seconds >= 0 ? seconds : seconds - DAY + 1) / DAY); }

std::string dateText(long day) {
    const Civil c = civilFromDays(day);
    char out[24];
    snprintf(out, sizeof out, "%04d-%02d-%02d", c.year, c.month, c.day);
    return out;
}

std::string timeText(long long seconds) {
    const int s = static_cast<int>(seconds - dayOf(seconds) * DAY);
    char out[16];
    snprintf(out, sizeof out, "%02d:%02d", s / 3600, s / 60 % 60);
    return out;
}

// ---------------------------------------------------------------- values

// A date or date-time as written: in UTC, in a named zone, or floating.
struct When {
    bool set = false;
    bool date = false;  // a whole day
    bool utc = false;
    long day = 0;
    int seconds = 0;  // into the day
    std::string zone;
    long long wall() const { return day * DAY + seconds; }
};

bool digits(const char* s, int n, int& out) {
    out = 0;
    for (int i = 0; i < n; i++) {
        if (s[i] < '0' || s[i] > '9') return false;
        out = out * 10 + (s[i] - '0');
    }
    return true;
}

// "20261130" or "20261130T090000", with an optional Z.
When parseWhen(const std::string& text, const std::string& zone) {
    When w;
    int y, m, d, h = 0, min = 0, s = 0;
    const char* p = text.c_str();
    if (text.size() < 8 || !digits(p, 4, y) || !digits(p + 4, 2, m) || !digits(p + 6, 2, d)) return w;
    if (y < 1 || m < 1 || m > 12 || d < 1 || d > monthLength(y, m)) return w;
    if (text.size() == 8) {
        w.date = true;
    } else {
        if ((text.size() != 15 && text.size() != 16) || p[8] != 'T' || !digits(p + 9, 2, h) ||
            !digits(p + 11, 2, min) || !digits(p + 13, 2, s) || h > 23 || min > 59 || s > 60)
            return w;
        if (text.size() == 16) {
            if (p[15] != 'Z') return w;
            w.utc = true;
        } else {
            w.zone = zone;
        }
    }
    w.day = daysFromCivil(y, m, d);
    w.seconds = h * 3600 + min * 60 + s;
    w.set = true;
    return w;
}

// "+1100", "-0330" or with seconds.
bool parseOffset(const std::string& text, long& out) {
    int h, m, s = 0;
    if ((text.size() != 5 && text.size() != 7) || (text[0] != '+' && text[0] != '-') ||
        !digits(text.c_str() + 1, 2, h) || !digits(text.c_str() + 3, 2, m) ||
        (text.size() == 7 && !digits(text.c_str() + 5, 2, s)) || h > 23 || m > 59)
        return false;
    out = (h * 3600L + m * 60 + s) * (text[0] == '-' ? -1 : 1);
    return true;
}

// "P1D", "PT1H30M", "P2W". -1 when unreadable or negative.
long long parseDuration(const std::string& text) {
    size_t i = 0;
    if (i < text.size() && text[i] == '+') i++;
    if (i >= text.size() || text[i++] != 'P') return -1;
    long long total = 0, number = -1;
    for (; i < text.size(); i++) {
        const char c = text[i];
        if (c >= '0' && c <= '9') {
            number = (number < 0 ? 0 : number * 10) + (c - '0');
            if (number > 10000000) return -1;
            continue;
        }
        if (c == 'T' && number < 0) continue;
        const long unit = c == 'W' ? 7 * DAY : c == 'D' ? DAY : c == 'H' ? 3600 : c == 'M' ? 60 : c == 'S' ? 1 : 0;
        if (!unit || number < 0) return -1;
        total += number * unit;
        number = -1;
    }
    return number < 0 ? total : -1;
}

std::vector<std::string> split(const std::string& text, char at) {
    std::vector<std::string> parts;
    size_t from = 0;
    while (true) {
        const size_t to = text.find(at, from);
        parts.push_back(text.substr(from, to == std::string::npos ? to : to - from));
        if (to == std::string::npos) return parts;
        from = to + 1;
    }
}

std::string upper(std::string s) {
    for (char& c : s)
        if (c >= 'a' && c <= 'z') c -= 'a' - 'A';
    return s;
}

// ---------------------------------------------------------------- repeats

struct Rule {
    enum class Every { Day, Week, Month, Year };
    Every every = Every::Day;
    int interval = 1;
    long count = 0;  // 0 = no limit
    When until;
    struct Weekday {
        int nth;  // 0 = every one; negative counts from the end of the month
        int day;
    };
    std::vector<Weekday> weekdays;
    std::vector<int> month_days, months;
    int week_start = 1;  // Monday
};

int weekdayNamed(const std::string& s) {
    const char* names[] = {"SU", "MO", "TU", "WE", "TH", "FR", "SA"};
    for (int i = 0; i < 7; i++)
        if (s == names[i]) return i;
    return -1;
}

bool integer(const std::string& s, long low, long high, long& out) {
    if (s.empty() || s.size() > 9) return false;
    char* end = nullptr;
    out = strtol(s.c_str(), &end, 10);
    return *end == '\0' && out >= low && out <= high;
}

// False for any rule this reader would not follow exactly.
bool parseRule(const std::string& text, Rule& rule) {
    bool has_every = false;
    long set_position = 0, n = 0;
    for (const std::string& part : split(upper(text), ';')) {
        if (part.empty()) continue;
        const size_t equals = part.find('=');
        if (equals == std::string::npos) return false;
        const std::string key = part.substr(0, equals), value = part.substr(equals + 1);
        if (key == "FREQ") {
            has_every = true;
            if (value == "DAILY") rule.every = Rule::Every::Day;
            else if (value == "WEEKLY") rule.every = Rule::Every::Week;
            else if (value == "MONTHLY") rule.every = Rule::Every::Month;
            else if (value == "YEARLY") rule.every = Rule::Every::Year;
            else return false;
        } else if (key == "INTERVAL") {
            if (!integer(value, 1, 1000, n)) return false;
            rule.interval = static_cast<int>(n);
        } else if (key == "COUNT") {
            if (!integer(value, 1, 100000, rule.count)) return false;
        } else if (key == "UNTIL") {
            rule.until = parseWhen(value, "");
            if (!rule.until.set) return false;
        } else if (key == "WKST") {
            rule.week_start = weekdayNamed(value);
            if (rule.week_start < 0) return false;
        } else if (key == "BYDAY") {
            for (const std::string& item : split(value, ',')) {
                if (item.size() < 2 || rule.weekdays.size() >= 60) return false;
                const int day = weekdayNamed(item.substr(item.size() - 2));
                std::string nth = item.substr(0, item.size() - 2);
                if (!nth.empty() && nth[0] == '+') nth.erase(0, 1);
                n = 0;
                if (day < 0 || (!nth.empty() && (!integer(nth, -5, 5, n) || n == 0))) return false;
                rule.weekdays.push_back({static_cast<int>(n), day});
            }
        } else if (key == "BYMONTHDAY" || key == "BYMONTH") {
            const bool month = key == "BYMONTH";
            std::vector<int>& list = month ? rule.months : rule.month_days;
            for (const std::string& item : split(value, ',')) {
                if (list.size() >= 40 || !integer(item, month ? 1 : -31, month ? 12 : 31, n) || n == 0) return false;
                list.push_back(static_cast<int>(n));
            }
        } else if (key == "BYSETPOS") {
            if (!integer(value, -5, 5, set_position) || set_position == 0) return false;
        } else {
            return false;
        }
    }
    if (!has_every) return false;
    const bool by_month = rule.every == Rule::Every::Month || (rule.every == Rule::Every::Year && !rule.months.empty());
    if (set_position) {  // "the second Tuesday", written the long way
        // It counts within the period, so a yearly rule must name one month.
        if (!by_month || (rule.every == Rule::Every::Year && rule.months.size() != 1) || rule.weekdays.size() != 1 ||
            rule.weekdays[0].nth || !rule.month_days.empty())
            return false;
        rule.weekdays[0].nth = static_cast<int>(set_position);
    }
    for (const Rule::Weekday& w : rule.weekdays)
        if (w.nth && !by_month) return false;
    if (rule.every == Rule::Every::Week && !rule.month_days.empty()) return false;
    if (rule.every == Rule::Every::Year && rule.months.empty() &&
        (!rule.weekdays.empty() || !rule.month_days.empty()))
        return false;
    return true;
}

bool contains(const std::vector<int>& list, int value) {
    return std::find(list.begin(), list.end(), value) != list.end();
}

// Whether a series starting on `start` has an occurrence on `day` (>= start).
bool occursOn(const Rule& rule, long start, long day) {
    const Civil first = civilFromDays(start), c = civilFromDays(day);
    if (!rule.months.empty() && !contains(rule.months, c.month)) return false;
    const int weekday = weekdayOf(day);
    switch (rule.every) {
        case Rule::Every::Day:
            if ((day - start) % rule.interval) return false;
            break;
        case Rule::Every::Week: {
            const auto week = [&](long d) { return d - (weekdayOf(d) - rule.week_start + 7) % 7; };
            if ((week(day) - week(start)) / 7 % rule.interval) return false;
            if (rule.weekdays.empty()) return weekday == weekdayOf(start);
            break;
        }
        case Rule::Every::Month:
            if (((c.year - first.year) * 12 + c.month - first.month) % rule.interval) return false;
            if (rule.weekdays.empty() && rule.month_days.empty()) return c.day == first.day;
            break;
        case Rule::Every::Year:
            if ((c.year - first.year) % rule.interval) return false;
            if (rule.months.empty() && c.month != first.month) return false;
            if (rule.weekdays.empty() && rule.month_days.empty()) return c.day == first.day;
            break;
    }
    const int length = monthLength(c.year, c.month);
    bool by_date = rule.month_days.empty();
    for (int n : rule.month_days) by_date |= c.day == (n > 0 ? n : length + n + 1);
    bool by_weekday = rule.weekdays.empty();
    for (const Rule::Weekday& w : rule.weekdays)
        by_weekday |= weekday == w.day && (w.nth == 0 || (w.nth > 0 ? (c.day - 1) / 7 + 1 == w.nth
                                                                      : (length - c.day) / 7 + 1 == -w.nth));
    return by_date && by_weekday;
}

// ---------------------------------------------------------------- time zones

// One "STANDARD" or "DAYLIGHT" part: from `start` (wall time) the offset is `to`.
struct Observance {
    When start;
    long from = 0, to = 0;
    std::string rule;
};

struct Zone {
    std::string name;
    std::vector<Observance> observances;
};

long offsetIn(const Zone& zone, long long wall) {
    long long latest = 0;
    long offset = 0;
    bool found = false;
    const auto consider = [&](long long onset, long to) {
        if (onset <= wall && (!found || onset > latest)) latest = onset, offset = to, found = true;
    };
    const Observance* earliest = nullptr;
    for (const Observance& o : zone.observances) {
        if (!earliest || o.start.wall() < earliest->start.wall()) earliest = &o;
        consider(o.start.wall(), o.to);
        Rule rule;
        if (o.rule.empty() || !parseRule(o.rule, rule) || rule.every != Rule::Every::Year) continue;
        const int year = civilFromDays(dayOf(wall)).year;
        const int month = rule.months.empty() ? civilFromDays(o.start.day).month : rule.months[0];
        for (int y = year - 1; y <= year; y++) {
            if (y < 1) continue;
            const long first = daysFromCivil(y, month, 1);
            for (long day = first; day < first + monthLength(y, month); day++) {
                if (day < o.start.day || !occursOn(rule, o.start.day, day)) continue;
                if (rule.until.set && day > rule.until.day) continue;
                consider(day * DAY + o.start.seconds, o.to);
            }
        }
    }
    if (found) return offset;
    return earliest ? earliest->from : 0;
}

// ---------------------------------------------------------------- events

struct Event {
    When start, end, replaces;  // replaces: RECURRENCE-ID, the occurrence this stands for
    long long duration = -1;
    std::string title, id, rule;
    std::vector<When> exceptions;
    bool cancelled = false;
    bool unsupported = false;
};

struct Found {
    long long start, end;  // local time
    bool all_day;
    std::string title;
};

// Text values escape commas, semicolons and line breaks. Cut at a character boundary.
std::string textValue(const std::string& raw) {
    std::string out;
    for (size_t i = 0; i < raw.size(); i++) {
        char c = raw[i];
        if (c == '\\' && i + 1 < raw.size()) {
            c = raw[++i];
            if (c == 'n' || c == 'N') c = ' ';
        }
        out += static_cast<uint8_t>(c) < 0x20 ? ' ' : c;
    }
    if (out.size() > MAX_TITLE) {
        size_t cut = MAX_TITLE;
        while (cut > 0 && (static_cast<uint8_t>(out[cut]) & 0xC0) == 0x80) cut--;
        out.resize(cut);
    }
    return out;
}

}  // namespace

struct CalendarReader::State {
    CalendarWindow window;
    long long now = 0;  // local
    long today = 0;

    std::string line;
    bool at_line_start = false;

    std::vector<std::string> open;  // component names, outermost first
    int too_deep = 0;
    bool began = false, ended = false, trailing = false;

    Event event;
    std::vector<Event> events;
    std::vector<std::pair<std::string, When>> replaced;  // series id, occurrence
    std::vector<Zone> zones;
    Zone zone;
    Observance observance;
    std::vector<When> extra_onsets;
    bool observance_ok = false;
    int skipped = 0;
    bool incomplete = false;

    bool near(long day) const { return day >= today - LOOK_BACK && day <= today + window.days + SLACK; }

    const Zone* zoneNamed(const std::string& name) const {
        for (const Zone& z : zones)
            if (z.name == name && !z.observances.empty()) return &z;
        return nullptr;
    }

    long long fromUtc(long long utc) const {
        const Zone* here = zoneNamed(window.zone);
        if (!here) return utc + window.utc_offset;
        const long guess = offsetIn(*here, utc + window.utc_offset);
        return utc + offsetIn(*here, utc + guess);
    }

    // The device's local time for `w`; false when its zone is unknown.
    bool toLocal(const When& w, long long& local) const {
        if (w.date) {
            local = w.day * DAY;
        } else if (w.utc) {
            local = fromUtc(w.wall());
        } else if (w.zone.empty() || w.zone == window.zone) {
            local = w.wall();
        } else {
            const Zone* z = zoneNamed(w.zone);
            if (!z) return false;
            local = fromUtc(w.wall() - offsetIn(*z, w.wall()));
        }
        return true;
    }

    // ------------------------------------------------ reading

    void read(const std::string& text) {
        if (text.empty()) return;
        size_t i = text.find_first_of(";:");
        if (i == std::string::npos) return;
        const std::string name = upper(text.substr(0, i));
        std::string zone_id, range;
        while (i < text.size() && text[i] == ';') {
            const size_t equals = text.find('=', ++i);
            if (equals == std::string::npos) return;
            const std::string key = upper(text.substr(i, equals - i));
            std::string value;
            i = equals + 1;
            while (i < text.size() && text[i] != ';' && text[i] != ':') {
                if (text[i] == '"') {
                    const size_t quote = text.find('"', i + 1);
                    if (quote == std::string::npos) return;
                    value += text.substr(i + 1, quote - i - 1);
                    i = quote + 1;
                } else {
                    value += text[i++];
                }
            }
            if (key == "TZID") zone_id = value;
            if (key == "RANGE") range = value;
        }
        if (i >= text.size() || text[i] != ':') return;
        const std::string value = text.substr(i + 1);

        if (name == "BEGIN") return begin(upper(value));
        if (name == "END") return end(upper(value));
        if (open.empty() || too_deep) return;
        const std::string& in = open.back();
        if (in == "VEVENT" && open.size() == 2) {
            if (name == "DTSTART") {
                event.start = parseWhen(value, zone_id);
            } else if (name == "DTEND") {
                event.end = parseWhen(value, zone_id);
            } else if (name == "DURATION") {
                event.duration = parseDuration(value);
            } else if (name == "SUMMARY") {
                event.title = textValue(value);
            } else if (name == "UID") {
                event.id = value.substr(0, MAX_ID);
            } else if (name == "RRULE") {
                if (!event.rule.empty()) event.unsupported = true;
                event.rule = value;
            } else if (name == "EXDATE") {
                for (const std::string& item : split(value, ',')) {
                    const When w = parseWhen(item, zone_id);
                    if (!w.set || !near(w.day)) continue;
                    if (event.exceptions.size() < MAX_EXCEPTIONS)
                        event.exceptions.push_back(w);
                    else
                        event.unsupported = true;
                }
            } else if (name == "RECURRENCE-ID") {
                event.replaces = parseWhen(value, zone_id);
                if (!range.empty() || !event.replaces.set) event.unsupported = true;
            } else if (name == "RDATE" || name == "EXRULE") {
                event.unsupported = true;
            } else if (name == "STATUS") {
                event.cancelled = upper(value) == "CANCELLED";
            }
        } else if (in == "VTIMEZONE") {
            if (name == "TZID") zone.name = value.substr(0, MAX_ID);
        } else if ((in == "STANDARD" || in == "DAYLIGHT") && open.size() >= 2 && open[open.size() - 2] == "VTIMEZONE") {
            if (name == "DTSTART") {
                observance.start = parseWhen(value, "");
            } else if (name == "TZOFFSETFROM") {
                parseOffset(value, observance.from);
            } else if (name == "TZOFFSETTO") {
                observance_ok = parseOffset(value, observance.to);
            } else if (name == "RRULE") {
                observance.rule = value.substr(0, MAX_ID);
            } else if (name == "RDATE") {
                for (const std::string& item : split(value, ',')) {
                    const When w = parseWhen(item, "");
                    if (w.set && extra_onsets.size() < MAX_OBSERVANCES) extra_onsets.push_back(w);
                }
            }
        }
    }

    void begin(const std::string& component) {
        if (ended) trailing = true;
        if (too_deep || open.size() >= MAX_DEPTH) {
            too_deep++;
            return;
        }
        if (open.empty()) {
            if (component != "VCALENDAR") return;
            began = true;
        }
        open.push_back(component);
        if (component == "VEVENT" && open.size() == 2) event = Event();
        if (component == "VTIMEZONE") zone = Zone();
        if (component == "STANDARD" || component == "DAYLIGHT") {
            observance = Observance();
            observance_ok = false;
            extra_onsets.clear();
        }
    }

    // A zone keeps its newest parts when there are too many.
    void addObservance(const Observance& o) {
        if (zone.observances.size() < MAX_OBSERVANCES) {
            zone.observances.push_back(o);
            return;
        }
        auto oldest = std::min_element(zone.observances.begin(), zone.observances.end(),
                                       [](const Observance& a, const Observance& b) {
                                           return a.start.wall() < b.start.wall();
                                       });
        if (oldest->start.wall() < o.start.wall()) *oldest = o;
    }

    void end(const std::string& component) {
        if (too_deep) {
            too_deep--;
            return;
        }
        if (open.empty() || open.back() != component) return;  // finish() then fails
        open.pop_back();
        if (component == "VEVENT") {
            if (open.size() == 1) keep();
        } else if (component == "STANDARD" || component == "DAYLIGHT") {
            if (!observance_ok || !observance.start.set) return;
            addObservance(observance);
            for (const When& w : extra_onsets) addObservance({w, observance.from, observance.to, ""});
        } else if (component == "VTIMEZONE") {
            if (zones.size() < MAX_ZONES) zones.push_back(std::move(zone));
        } else if (component == "VCALENDAR" && open.empty()) {
            ended = true;
        }
    }

    // Drops, as early as possible, what cannot appear in the window.
    void keep() {
        if (event.replaces.set && near(event.replaces.day)) {
            if (replaced.size() < MAX_KEPT)
                replaced.emplace_back(event.id, event.replaces);
            else
                incomplete = true;
        }
        if (event.cancelled) return;
        if (!event.start.set) {
            skipped++;
            return;
        }
        long span = 0;  // days
        if (event.end.set)
            span = std::max(0L, event.end.day - event.start.day);
        else if (event.duration > 0)
            span = static_cast<long>(std::min<long long>(event.duration / DAY + 1, 100000));
        if (event.start.day > today + window.days + SLACK) return;
        Rule rule;
        const bool repeats = !event.rule.empty() && !event.replaces.set;
        if (!repeats) {
            if (event.start.day + span < today - SLACK) return;
        } else {
            if (!parseRule(event.rule, rule)) {
                skipped++;
                return;
            }
            if (span > LOOK_BACK) event.unsupported = true;
            if (rule.until.set && rule.until.day + std::min(span, LOOK_BACK) < today - SLACK) return;
        }
        if (event.unsupported) {
            skipped++;
            return;
        }
        if (events.size() < MAX_KEPT)
            events.push_back(std::move(event));
        else
            incomplete = true;
    }

    // ------------------------------------------------ choosing

    void add(std::vector<Found>& found, long long start, long long length, bool all_day, const std::string& title) {
        const long long end = start + length;
        const long long from = all_day ? today * DAY : now;
        const long long over = length > 0 ? end : start + 1;
        if (over <= from || start >= (today + window.days) * DAY) return;
        if (found.size() < MAX_FOUND)
            found.push_back({start, end, all_day, title.empty() ? "(no title)" : title});
        else
            incomplete = true;
    }

    // How long the event lasts, in seconds.
    bool lengthOf(const Event& e, long long start, long long& length) const {
        if (e.end.set) {
            long long end;
            if (!toLocal(e.end, end)) return false;
            length = end - start;
        } else {
            length = e.duration >= 0 ? e.duration : e.start.date ? DAY : 0;
        }
        if (e.start.date && length <= 0) length = DAY;
        length = std::max(0LL, length);
        return true;
    }

    bool excluded(const Event& e, const When& occurrence, long long local) const {
        const auto matches = [&](const When& x) {
            if (x.date || occurrence.date) return x.day == occurrence.day;
            long long other;
            return toLocal(x, other) && other == local;
        };
        for (const When& x : e.exceptions)
            if (matches(x)) return true;
        for (const auto& r : replaced)
            if (r.first == e.id && matches(r.second)) return true;
        return false;
    }

    void expand(const Event& e, std::vector<Found>& found) {
        long long start, length;
        if (!toLocal(e.start, start) || !lengthOf(e, start, length)) {
            skipped++;
            return;
        }
        if (e.rule.empty() || e.replaces.set) {
            add(found, start, length, e.start.date, e.title);
            return;
        }
        Rule rule;
        if (!parseRule(e.rule, rule)) return;  // counted in keep()
        long long until = 0;
        if (rule.until.set && !rule.until.date) {
            When w = rule.until;
            if (!w.utc) w.zone = e.start.zone;
            if (!toLocal(w, until)) {
                skipped++;
                return;
            }
        }
        const long last = today + window.days + SLACK;
        const long span = static_cast<long>(std::min<long long>(length / DAY + 1, LOOK_BACK));
        // Counting has to start at the beginning; otherwise only the window matters.
        long day = rule.count ? e.start.day : std::max(e.start.day, today - SLACK - span);
        if (last - day > MAX_WALK) {
            skipped++;
            return;
        }
        long number = 0;
        for (; day <= last; day++) {
            if (day != e.start.day && !occursOn(rule, e.start.day, day)) continue;
            if (rule.count && ++number > rule.count) break;
            if (rule.until.set && rule.until.date && day > rule.until.day) break;
            if (day < today - SLACK - span) continue;
            When occurrence = e.start;
            occurrence.day = day;
            long long local;
            if (!toLocal(occurrence, local)) return;  // same zone as the start, which converted
            if (rule.until.set && !rule.until.date && local > until) break;
            if (!excluded(e, occurrence, local)) add(found, local, length, e.start.date, e.title);
        }
    }
};

CalendarReader::CalendarReader(const CalendarWindow& window) : state_(new State) {
    state_->window = window;
    state_->now = window.now_utc + window.utc_offset;
    state_->today = dayOf(state_->now);
}

CalendarReader::~CalendarReader() = default;

void CalendarReader::feed(const char* data, size_t len) {
    State& s = *state_;
    for (size_t i = 0; i < len; i++) {
        const char c = data[i];
        if (c == '\r') continue;
        if (c == '\n') {
            s.at_line_start = true;
            continue;
        }
        if (s.at_line_start) {
            s.at_line_start = false;
            if (c == ' ' || c == '\t') continue;  // a folded line carries on
            s.read(s.line);
            s.line.clear();
        }
        if (s.line.size() < MAX_LINE) s.line += c;
    }
}

bool CalendarReader::finish(Value& slot) {
    State& s = *state_;
    s.read(s.line);
    s.line.clear();
    if (!s.began || !s.ended || s.trailing) return false;
    // "now" depends on the zone file, which may have come after the events.
    s.now = s.fromUtc(s.window.now_utc);
    s.today = dayOf(s.now);

    std::vector<Found> found;
    for (const Event& e : s.events) s.expand(e, found);
    const auto shown_on = [&](const Found& f) { return std::max(dayOf(f.start), s.today); };
    std::sort(found.begin(), found.end(), [&](const Found& a, const Found& b) {
        if (shown_on(a) != shown_on(b)) return shown_on(a) < shown_on(b);
        if (a.all_day != b.all_day) return a.all_day;
        if (a.start != b.start) return a.start < b.start;
        if (a.title != b.title) return a.title < b.title;
        return a.end < b.end;
    });

    Value list = Value::list();
    const size_t listed = std::min<size_t>(found.size(), MAX_LISTED);
    for (size_t i = 0; i < listed; i++) {
        const Found& f = found[i];
        const long date = shown_on(f);
        const long last = f.end > f.start ? dayOf(f.end - 1) : dayOf(f.start);
        Value item = Value::map();
        item.set("date", dateText(date)).set("title", f.title).set("all_day", f.all_day);
        if (!f.all_day) {
            if (dayOf(f.start) == date) item.set("start", timeText(f.start));
            if (last == date && f.end > f.start) item.set("end", timeText(f.end));
        }
        if (last > date) item.set("until", dateText(last));
        list.push(std::move(item));
    }
    slot = Value::map();
    slot.set("today", dateText(s.today))
        .set("tomorrow", dateText(s.today + 1))
        .set("events", std::move(list))
        .set("more", static_cast<int>(found.size() - listed))
        .set("skipped", s.skipped)
        .set("incomplete", s.incomplete);
    return true;
}

}  // namespace ot
