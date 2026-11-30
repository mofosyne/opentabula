// Host tests for the calendar reader. All calendar data here is made up.
#include <string.h>

#include <string>

#include "host.h"
#include "ical.h"
#include "json.h"

namespace {

int failures = 0;

#define CHECK(condition)                                                  \
    do {                                                                  \
        if (!(condition)) {                                               \
            fprintf(stderr, "FAIL line %d: %s\n", __LINE__, #condition);  \
            failures++;                                                   \
        }                                                                 \
    } while (0)

// Saturday 2026-11-28 09:00 in a place 11 hours ahead of UTC.
const ot::CalendarWindow WINDOW{1795856400 - 39600, 39600, "Australia/Melbourne", 8};

const char* const MELBOURNE =
    "BEGIN:VTIMEZONE\nTZID:Australia/Melbourne\n"
    "BEGIN:STANDARD\nDTSTART:19700405T030000\nTZOFFSETFROM:+1100\nTZOFFSETTO:+1000\n"
    "RRULE:FREQ=YEARLY;BYMONTH=4;BYDAY=1SU\nEND:STANDARD\n"
    "BEGIN:DAYLIGHT\nDTSTART:19701004T020000\nTZOFFSETFROM:+1000\nTZOFFSETTO:+1100\n"
    "RRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=1SU\nEND:DAYLIGHT\nEND:VTIMEZONE\n";

std::string calendar(const std::string& inside) {
    return "BEGIN:VCALENDAR\nVERSION:2.0\n" + inside + "END:VCALENDAR\n";
}

std::string event(const std::string& lines) { return "BEGIN:VEVENT\n" + lines + "\nEND:VEVENT\n"; }

bool read(const std::string& text, ot::Value& slot, const ot::CalendarWindow& window = WINDOW, size_t chunk = 0) {
    ot::CalendarReader reader(window);
    if (!chunk) chunk = text.size() + 1;
    for (size_t at = 0; at < text.size(); at += chunk)
        reader.feed(text.data() + at, std::min(chunk, text.size() - at));
    return reader.finish(slot);
}

std::string field(ot::Value& item, const char* key) {
    const ot::Value* v = item.get(key);
    return v ? v->string : "";
}

// "28 09:00-10:00 Title; 30 Title" with "..30" for a later last day.
std::string listing(const std::string& inside, const ot::CalendarWindow& window = WINDOW) {
    ot::Value slot;
    if (!read(calendar(inside), slot, window)) return "(unreadable)";
    std::string out;
    for (ot::Value& item : slot.get("events")->items) {
        if (!out.empty()) out += "; ";
        out += field(item, "date").substr(8);
        const std::string start = field(item, "start"), end = field(item, "end"), until = field(item, "until");
        if (!start.empty() || !end.empty()) out += " " + start + "-" + end;
        if (!until.empty()) out += " .." + until.substr(8);
        out += " " + field(item, "title");
    }
    const long long skipped = slot.get("skipped")->integer;
    if (skipped) out += " [skipped " + std::to_string(skipped) + "]";
    return out;
}

#define EXPECT(inside, expected)                                                                  \
    do {                                                                                          \
        const std::string got = listing(inside);                                                  \
        if (got != (expected)) {                                                                  \
            fprintf(stderr, "FAIL line %d: got \"%s\"\n  wanted \"%s\"\n", __LINE__, got.c_str(), \
                    std::string(expected).c_str());                                               \
            failures++;                                                                           \
        }                                                                                         \
    } while (0)

void testSingle() {
    EXPECT("", "");
    EXPECT(event("DTSTART:20261128T100000\nDTEND:20261128T113000\nSUMMARY:Floating"), "28 10:00-11:30 Floating");
    EXPECT(event("DTSTART;TZID=Australia/Melbourne:20261129T100000\nDURATION:PT45M\nSUMMARY:Here"),
           "29 10:00-10:45 Here");
    EXPECT(event("DTSTART:20261128T230000Z\nDTEND:20261129T000000Z\nSUMMARY:UTC"), "29 10:00-11:00 UTC");
    EXPECT(event("DTSTART:20261129T100000\nSUMMARY:No end"), "29 10:00- No end");
    // Ended earlier today, still going, and beyond the window.
    EXPECT(event("DTSTART:20261128T070000\nDTEND:20261128T090000\nSUMMARY:Over"), "");
    EXPECT(event("DTSTART:20261128T080000\nDTEND:20261128T093000\nSUMMARY:Now"), "28 08:00-09:30 Now");
    EXPECT(event("DTSTART:20261127T220000\nDTEND:20261128T100000\nSUMMARY:Overnight"), "28 -10:00 Overnight");
    EXPECT(event("DTSTART:20261205T230000\nDTEND:20261206T010000\nSUMMARY:Edge"), "05 23:00- ..06 Edge");
    EXPECT(event("DTSTART:20261206T000000\nSUMMARY:Too far"), "");
    EXPECT(event("DTSTART;VALUE=DATE:20261128\nSUMMARY:Today"), "28 Today");
    EXPECT(event("DTSTART;VALUE=DATE:20261127\nDTEND;VALUE=DATE:20261128\nSUMMARY:Yesterday"), "");
    EXPECT(event("DTSTART;VALUE=DATE:20261101\nDTEND;VALUE=DATE:20261201\nSUMMARY:Long"), "28 ..30 Long");
    EXPECT(event("DTSTART;VALUE=DATE:20261130\nDURATION:P2D\nSUMMARY:Two"), "30 ..01 Two");
    EXPECT(event("DTSTART:20261129T100000\nSTATUS:CANCELLED\nSUMMARY:Off"), "");
    EXPECT(event("DTSTART:20261129T100000"), "29 10:00- (no title)");
    EXPECT(event("SUMMARY:No time"), " [skipped 1]");
    EXPECT(event("DTSTART:20261332T100000\nSUMMARY:Bad date"), " [skipped 1]");
    // All-day events come first within a day.
    EXPECT(event("DTSTART:20261129T080000\nSUMMARY:B") + event("DTSTART;VALUE=DATE:20261129\nSUMMARY:A") +
               event("DTSTART:20261128T180000\nSUMMARY:C"),
           "28 18:00- C; 29 A; 29 08:00- B");
}

void testText() {
    EXPECT(event("DTSTART:20261129T100000\nSUMMARY:One\\, two\\; three\\\\ four\\nfive"),
           "29 10:00- One, two; three\\ four five");
    EXPECT("BEGIN:VEVENT\r\nDTSTART:20261129T1\r\n 00000\r\nSUMMARY:Fol\r\n ded \r\n\tline\r\nEND:VEVENT\r\n",
           "29 10:00- Folded line");
    EXPECT(event("dtstart;tzid=\"Australia/Melbourne\":20261129T100000\nSummary;LANGUAGE=en;X=\"a:b;c\":Case"),
           "29 10:00- Case");
    // An event inside an event is not one, and changes nothing.
    EXPECT(event("DTSTART:20261129T100000\nSUMMARY:Outer\nBEGIN:VEVENT\nDTSTART:20261130T100000\nSUMMARY:Inner\n"
                 "END:VEVENT"),
           "29 10:00- Outer");
    // An alarm inside an event has its own fields.
    EXPECT(event("DTSTART:20261129T100000\nSUMMARY:Real\nBEGIN:VALARM\nSUMMARY:Alarm\nDTSTART:20261201T000000\n"
                 "END:VALARM"),
           "29 10:00- Real");
    ot::Value slot;
    CHECK(read(calendar(event("DTSTART:20261129T100000\nSUMMARY:" + std::string(119, 'x') + "\xC3\xA9yz")), slot));
    CHECK(slot.get("events")->items[0].get("title")->string == std::string(119, 'x'));  // not half a character
    CHECK(read(calendar(event("DESCRIPTION:" + std::string(100000, 'd') + "\nDTSTART:20261129T100000")), slot));
    CHECK(slot.get("events")->items.size() == 1);
    // Only what the screen needs is kept.
    CHECK(read(calendar(event("DTSTART:20261129T100000\nSUMMARY:S\nDESCRIPTION:secret-notes\nLOCATION:secret-place\n"
                              "ATTENDEE:mailto:someone@example.com\nUID:secret-id")),
               slot));
    CHECK(ot::toJson(slot).find("secret") == std::string::npos);
    CHECK(ot::toJson(slot).find("someone") == std::string::npos);
}

void testRepeats() {
    const std::string at = "DTSTART:20200101T100000\nSUMMARY:R\nRRULE:";  // a Wednesday
    EXPECT(event(at + "FREQ=DAILY;INTERVAL=1;UNTIL=20261130T100000"),
           "28 10:00- R; 29 10:00- R; 30 10:00- R");
    EXPECT(event(at + "FREQ=WEEKLY;BYDAY=MO,WE"), "30 10:00- R; 02 10:00- R");
    EXPECT(event(at + "FREQ=WEEKLY"), "02 10:00- R");
    EXPECT(event(at + "FREQ=MONTHLY"), "01 10:00- R");
    EXPECT(event(at + "FREQ=MONTHLY;BYDAY=-1MO"), "30 10:00- R");
    EXPECT(event(at + "FREQ=MONTHLY;BYDAY=TU;BYSETPOS=1"), "01 10:00- R");
    EXPECT(event(at + "FREQ=MONTHLY;BYMONTHDAY=-1"), "30 10:00- R");
    EXPECT(event("DTSTART;VALUE=DATE:19901203\nRRULE:FREQ=YEARLY\nSUMMARY:Birthday"), "03 Birthday");
    EXPECT(event("DTSTART:20261126T100000\nRRULE:FREQ=DAILY;COUNT=4\nSUMMARY:R"), "28 10:00- R; 29 10:00- R");
    EXPECT(event("DTSTART:20261129T100000\nRRULE:FREQ=DAILY;COUNT=1\nSUMMARY:R"), "29 10:00- R");
    EXPECT(event("DTSTART:20261129T100000\nRRULE:FREQ=DAILY;UNTIL=20261128T230000Z\nSUMMARY:R"), "29 10:00- R");
    EXPECT(event("DTSTART;VALUE=DATE:20261129\nRRULE:FREQ=DAILY;UNTIL=20261130\nSUMMARY:R"), "29 R; 30 R");
    // Ended long ago: neither shown nor counted.
    EXPECT(event(at + "FREQ=DAILY;UNTIL=20210101T000000Z"), "");
    // A multi-day repeat that began before today.
    EXPECT(event("DTSTART;VALUE=DATE:20261113\nDTEND;VALUE=DATE:20261116\nRRULE:FREQ=WEEKLY;INTERVAL=2\nSUMMARY:W"),
           "28 ..29 W");
    for (const char* rule : {"FREQ=HOURLY", "FREQ=DAILY;BYHOUR=9", "FREQ=YEARLY;BYWEEKNO=3", "FREQ=WEEKLY;BYDAY=2MO",
                             "FREQ=YEARLY;BYDAY=1MO", "FREQ=MONTHLY;BYDAY=MO,TU;BYSETPOS=1", "INTERVAL=2",
                             "FREQ=YEARLY;BYMONTH=1,12;BYDAY=TU;BYSETPOS=1",
                             "FREQ=DAILY;INTERVAL=0", "FREQ=DAILY;COUNT=x", "FREQ=DAILY;NEW=1"})
        EXPECT(event(at + rule), " [skipped 1]");
    EXPECT(event(at + "FREQ=WEEKLY\nRDATE:20261129T100000"), " [skipped 1]");
}

void testExceptions() {
    const std::string series = event("UID:s\nDTSTART;TZID=Australia/Melbourne:20261127T100000\n"
                                     "RRULE:FREQ=DAILY;UNTIL=20261201T000000Z\n"
                                     "EXDATE;TZID=Australia/Melbourne:20261129T100000\nSUMMARY:R");
    EXPECT(series, "28 10:00- R; 30 10:00- R; 01 10:00- R");
    // One occurrence moved, one cancelled; given before or after the series.
    const std::string moved = event("UID:s\nRECURRENCE-ID;TZID=Australia/Melbourne:20261130T100000\n"
                                    "DTSTART;TZID=Australia/Melbourne:20261202T150000\nSUMMARY:Moved");
    const std::string cancelled = event("UID:s\nRECURRENCE-ID:20261130T230000Z\nSTATUS:CANCELLED\n"
                                        "DTSTART:20261201T100000");
    EXPECT(series + moved + cancelled, "28 10:00- R; 02 15:00- Moved");
    EXPECT(moved + cancelled + series, "28 10:00- R; 02 15:00- Moved");
    // Moved out of the window: the original still disappears.
    EXPECT(series + event("UID:s\nRECURRENCE-ID;TZID=Australia/Melbourne:20261130T100000\n"
                          "DTSTART:20270301T150000\nSUMMARY:Later"),
           "28 10:00- R; 01 10:00- R");
    // Another series is not affected.
    EXPECT(series + event("UID:other\nRECURRENCE-ID;TZID=Australia/Melbourne:20261130T100000\nSTATUS:CANCELLED\n"
                          "DTSTART:20261130T100000"),
           "28 10:00- R; 30 10:00- R; 01 10:00- R");
    EXPECT(event("DTSTART;VALUE=DATE:20261128\nRRULE:FREQ=DAILY;COUNT=3\nEXDATE;VALUE=DATE:20261129\nSUMMARY:D"),
           "28 D; 30 D");
}

void testZones() {
    const std::string tokyo =
        "BEGIN:VTIMEZONE\nTZID:Tokyo Standard Time\nBEGIN:STANDARD\nDTSTART:16010101T000000\n"
        "TZOFFSETFROM:+0900\nTZOFFSETTO:+0900\nEND:STANDARD\nEND:VTIMEZONE\n";
    const std::string there =
        event("DTSTART;TZID=Tokyo Standard Time:20261129T100000\nDTEND;TZID=Tokyo Standard Time:20261129T110000\n"
              "SUMMARY:There");
    EXPECT(tokyo + there, "29 12:00-13:00 There");
    EXPECT(there + tokyo, "29 12:00-13:00 There");  // the definition may come last
    EXPECT(there, " [skipped 1]");                  // never guessed
    // Daylight saving, from the file: UTC times either side of 2027-04-04.
    ot::CalendarWindow april = WINDOW;
    april.now_utc = 1806624000;  // 2027-04-02 11:00 in Melbourne
    const std::string weekend = event("DTSTART:20270402T230000Z\nSUMMARY:Before") +
                                event("DTSTART:20270404T230000Z\nSUMMARY:After");
    CHECK(listing(MELBOURNE + weekend, april) == "03 10:00- Before; 05 09:00- After");
    CHECK(listing(weekend, april) == "03 10:00- Before; 05 10:00- After");  // no definition: today's offset
    // A weekly time in another zone keeps that zone's clock.
    const std::string series = event("DTSTART;TZID=Tokyo Standard Time:20270326T100000\nRRULE:FREQ=DAILY;COUNT=12\n"
                                     "SUMMARY:T");
    const std::string got = listing(MELBOURNE + tokyo + series, april);
    CHECK(got.rfind("02 12:00- T; 03 12:00- T; 04 11:00- T; 05 11:00- T", 0) == 0);
}

void testWholeFile() {
    const std::string text = calendar(MELBOURNE + event("UID:a\nDTSTART:20261129T100000\nSUMMARY:One\n"
                                                        "RRULE:FREQ=DAILY"));
    ot::Value whole, pieces;
    CHECK(read(text, whole));
    for (size_t chunk : {1, 2, 7, 64}) {
        CHECK(read(text, pieces, WINDOW, chunk));
        CHECK(ot::toJson(pieces) == ot::toJson(whole));
    }
    CHECK(field(whole, "today") == "2026-11-28" && field(whole, "tomorrow") == "2026-11-29");
    for (size_t cut = 0; cut + 2 < text.size(); cut++) CHECK(!read(text.substr(0, cut), pieces));
    CHECK(!read("<html>Sign in</html>", pieces));
    CHECK(!read("BEGIN:VEVENT\nEND:VEVENT\n", pieces));
    CHECK(!read(text + "BEGIN:VCALENDAR\n", pieces));

    std::string many;
    for (int i = 0; i < 30; i++) many += event("DTSTART:20261129T100000\nSUMMARY:E" + std::to_string(100 + i));
    CHECK(read(calendar(many), whole));
    CHECK(whole.get("events")->items.size() == ot::CalendarReader::MAX_LISTED);
    CHECK(whole.get("more")->integer == 10 && !whole.get("incomplete")->boolean);
    for (int i = 0; i < 400; i++) many += event("DTSTART:20261129T100000\nSUMMARY:F");
    CHECK(read(calendar(many), whole) && whole.get("incomplete")->boolean);
    // Past events cost nothing.
    std::string old;
    for (int i = 0; i < 5000; i++) old += event("DTSTART:20200101T100000\nSUMMARY:Old");
    CHECK(read(calendar(old + event("DTSTART:20261129T100000\nSUMMARY:New")), whole));
    CHECK(whole.get("events")->items.size() == 1 && !whole.get("incomplete")->boolean);
}

// Damaged input must not crash (the sanitizers watch).
void testNoise() {
    const std::string text = calendar(
        MELBOURNE + event("UID:a\nDTSTART;TZID=Australia/Melbourne:20261127T100000\nRRULE:FREQ=MONTHLY;BYDAY=-1FR;"
                          "COUNT=40\nEXDATE:20261127T100000\nSUMMARY:\"x\\\nDURATION:P1DT2H") +
        event("UID:a\nRECURRENCE-ID:20261128T000000Z\nDTSTART;VALUE=DATE:20261128\nDTEND;VALUE=DATE:20261130"));
    const char* const pieces[] = {":", ";", "=", "\"", "\n", "\n ", "BEGIN:VEVENT\n", "END:VEVENT\n", "9999", "00000101",
                                  "-", ",", "TZID=", "BEGIN:VTIMEZONE\n", "RRULE:FREQ=YEARLY;COUNT=100000\n"};
    uint32_t seed = 1;
    const auto random = [&](size_t n) { return (seed = seed * 1103515245 + 12345) / 65536 % n; };
    ot::Value slot;
    for (int round = 0; round < 20000; round++) {
        std::string changed = text;
        for (size_t edits = 1 + random(8); edits; edits--) {
            const size_t at = random(changed.size());
            switch (random(4)) {
                case 0: changed.erase(at, 1 + random(30)); break;
                case 1: changed.insert(at, pieces[random(sizeof pieces / sizeof *pieces)]); break;
                case 2: changed[at] = static_cast<char>(random(256)); break;
                default: changed[at] = static_cast<char>('0' + random(10));
            }
            if (changed.empty()) changed = "x";
        }
        read(changed, slot);
    }
}

}  // namespace

int main() {
    testSingle();
    testText();
    testRepeats();
    testExceptions();
    testZones();
    testWholeFile();
    testNoise();
    if (failures) return 1;
    puts("all calendar tests passed");
}
