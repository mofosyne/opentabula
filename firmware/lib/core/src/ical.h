// Reads an iCalendar (RFC 5545) file piece by piece, so its size does not matter,
// and keeps the events of the coming days for the "cal" slot.
//
// Repeats: DAILY, WEEKLY, MONTHLY and YEARLY with INTERVAL, COUNT, UNTIL, BYDAY,
// BYMONTHDAY, BYMONTH, WKST and a single BYSETPOS, plus EXDATE and occurrences
// that were moved or cancelled. Anything else is counted as skipped, not guessed.
//
// Times are shown in the device's own time zone. A time given in another zone is
// converted with that zone's definition (VTIMEZONE) from the same file.
#pragma once

#include <stddef.h>

#include <memory>
#include <string>

#include "slots.h"

namespace ot {

struct CalendarWindow {
    long long now_utc = 0;  // seconds since 1970
    long utc_offset = 0;    // of the device's time zone, now
    std::string zone;       // its name, such as "Australia/Melbourne"
    int days = 8;           // today and the days after it
};

class CalendarReader {
public:
    static constexpr size_t MAX_LINE = 1024;  // longer lines are cut
    static constexpr int MAX_KEPT = 300;      // events and repeating series near the window
    static constexpr int MAX_LISTED = 20;

    explicit CalendarReader(const CalendarWindow& window);
    ~CalendarReader();

    void feed(const char* data, size_t len);

    // False unless the text was one whole calendar. The slot:
    //   today, tomorrow  "YYYY-MM-DD"
    //   events           list, in order: date, title, all_day, and where they apply
    //                    start and end ("HH:MM", on `date`) and until (last date)
    //   more             events beyond MAX_LISTED
    //   skipped          events or series that could not be read
    //   incomplete       true when there were too many to keep
    bool finish(Value& slot);

private:
    struct State;
    std::unique_ptr<State> state_;
};

}  // namespace ot
