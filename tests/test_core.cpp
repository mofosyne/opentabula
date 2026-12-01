// Host tests: parser, drawing bounds and script limits.
#include <string.h>

#include "host.h"
#include "json.h"
#include "pages.h"
#include "png.h"
#include "settings.h"
#include "press.h"
#include "weather.h"

namespace {

int failures = 0;

#define CHECK(condition)                                                  \
    do {                                                                  \
        if (!(condition)) {                                               \
            fprintf(stderr, "FAIL line %d: %s\n", __LINE__, #condition);  \
            failures++;                                                   \
        }                                                                 \
    } while (0)

// Guard bytes around the frame catch drawing outside it.
uint8_t memory[ot::FRAME_BYTES + 128];
uint8_t* const frame = memory + 64;

ot::Result run(const std::string& script, const ot::Context& context = {}) {
    ot::Canvas canvas(frame);
    ot::Limits limits;
    limits.milliseconds = 2000;
    return ot::runScript(script.data(), script.size(), "=t", canvas, context, limits, host::platform);
}

bool fails(const std::string& script, const char* with) {
    const ot::Result r = run(script);
    if (r.ok || r.error.find(with) == std::string::npos) {
        fprintf(stderr, "  got ok=%d error=%s\n", r.ok, r.error.c_str());
        return false;
    }
    return true;
}

int blackPixels() {
    int n = 0;
    for (size_t i = 0; i < ot::FRAME_BYTES; i++) n += __builtin_popcount(static_cast<uint8_t>(~frame[i]));
    return n;
}

void testParser(const std::string& json) {
    ot::Value slot;
    long offset = 0;
    std::string zone;
    CHECK(ot::parseOpenMeteo(R"({"timezone":"A\/B","daily":{"time":["2026-01-01"]}})", "x", slot, offset, &zone));
    CHECK(zone == "A/B");
    CHECK(ot::parseOpenMeteo(json, "Here", slot, offset, &zone));
    CHECK(offset == 39600 && zone == "Australia/Melbourne");
    ot::Context context;
    ot::Slots slots = ot::Value::map();
    slots.set("weather", slot);
    context.slots = &slots;
    const ot::Result r = run(R"(
        function render()
          local w = slot("weather")
          assert(w.place == "Here")
          assert(w.now.temp == 16 and w.now.code == 2)
          assert(#w.days == 5)
          assert(w.days[1].max == 23 and w.days[1].min == 12 and w.days[1].rain == 55)
          assert(w.days[1].morning and w.days[1].midday and w.days[1].afternoon)
          for _, day in ipairs(w.days) do
            assert(#day.temps == 24)
            for h = 1, 24 do assert(math.type(day.temps[h]) == "float") end
          end
          assert(math.floor(w.days[1].temps[9] + 0.5) == w.days[1].morning)
          assert(w.days[5].rain == nil)
          w.place = "changed"
          assert(slot("weather").place == "Here")
          assert(slot("missing") == nil)
        end)", context);
    CHECK(r.ok);
    if (!r.ok) fprintf(stderr, "  %s\n", r.error.c_str());
    // Placed by the hour in each time: a missing hour is nil, a repeated one keeps its first value.
    CHECK(ot::parseOpenMeteo(R"({"hourly":{"time":["2026-04-05T01:00","2026-04-05T02:00","2026-04-05T02:00",)"
                             R"("2026-04-05T04:00"],"temperature_2m":[1.04,2.0,9.0,4.0]},"daily":{"time":["2026-04-05"]}})",
                             "x", slot, offset));
    const auto& temps = slot.get("days")->items[0].get("temps")->items;
    CHECK(temps.size() == 24 && temps[0].type == ot::Value::Type::Nil && temps[1].number == 1.0 &&
          temps[2].number == 2.0 && temps[3].type == ot::Value::Type::Nil && temps[4].number == 4.0);
    CHECK(!ot::parseOpenMeteo("", "x", slot, offset));
    CHECK(!ot::parseOpenMeteo("{\"error\":true}", "x", slot, offset));
    for (size_t cut = 0; cut < json.size(); cut += 7) ot::parseOpenMeteo(json.substr(0, cut), "x", slot, offset);
}

void testDrawing() {
    CHECK(run("function render() rect(0, 0, 10, 10, {fill=true}) end").ok);
    CHECK(blackPixels() == 100);
    CHECK(run("function render() rect(-5, -5, 10, 10, {fill=true}) end").ok);
    CHECK(blackPixels() == 25);
    CHECK(run("function render() rect(3, 0, 20, 1, {fill=true}) end").ok);
    CHECK(blackPixels() == 20);
    CHECK(run("function render() polygon({0,0, 10,0, 10,10, 0,10}) end").ok);
    CHECK(blackPixels() == 100);
    CHECK(run(R"(
        function render()
          for _, v in ipairs({-1e300, -9999, -1, 0, 799, 480, 9999, 1e300, 0/0}) do
            rect(v, v, v, v, {fill=true}) rect(v, v, v, v) line(v, -v, -v, v, {width=1e9})
            circle(v, v, v, {fill=true}) circle(v, v, v) text(v, v, "Hello", {font="digits128"})
            polygon({v, v, -v, v, v, -v})
          end
        end)").ok);
    CHECK(run("function render() assert(text(0, 0, 'a long line of text', {max_w=60}) <= 60) end").ok);
    CHECK(run("function render() text(0, 0, '\\255\\195') text(0, 40, 42) end").ok);
}

void testLimits() {
    CHECK(fails("function render() while true do end end", "limit exceeded"));
    CHECK(fails("while true do end", "limit exceeded"));
    CHECK(fails("function render() while true do pcall(function() while true do end end) end end",
                "limit exceeded"));
    CHECK(fails("function render() while true do clear() end end", "limit exceeded"));
    CHECK(fails("function render() local t = {} while true do t[#t+1] = string.rep('x', 10000) .. #t end end",
                "memory"));
    CHECK(fails("function render() string.rep('x', 1 << 30) end", "memory"));
    CHECK(fails("function render() setmetatable({}, {__gc = function() while true do end end}) end", "__gc"));
    CHECK(fails("function render() local function f() return f() + 1 end local function g() g() g() end g() end",
                "memory"));  // the memory cap is reached before Lua's own stack limit
    CHECK(fails("x = " + std::string(5000, '(') + "1", "stack overflow"));
}

void testSandbox() {
    CHECK(run(R"(function render()
        for _, name in ipairs({"io","os","require","package","debug","coroutine","load","loadfile","dofile"}) do
          assert(_G[name] == nil, name)
        end
        assert(setmetatable({}, {__index = {a = 1}}).a == 1)
      end)").ok);
    CHECK(fails("\x1bLua", "binary"));
    CHECK(fails("x = 1", "no render"));
    CHECK(fails("function render(", "t:1:"));
    CHECK(fails("function render()\n  nothing()\nend", "t:2:"));
    CHECK(fails("function render() error({}) end", "error"));
    CHECK(fails("function render(ctx) ctx.time('%Q') end", "time format"));
    CHECK(fails("function render() text(0,0,'x',{font='nope'}) end", "unknown font"));
    CHECK(run("function render(ctx) assert(ctx.time() == nil and ctx.battery() == nil) end").ok);
}

}  // namespace

// Samples every 10 ms; '#' is down, '.' is up. Returns the events, S or H.
std::string presses(const std::string& samples) {
    ot::Press press;
    std::string events;
    uint32_t now = 0;
    for (char c : samples) {
        const ot::PressEvent e = press.sample(c == '#', now += 10);
        if (e != ot::PressEvent::None) events += e == ot::PressEvent::Short ? 'S' : 'H';
    }
    return events;
}

void testButton() {
    const std::string up(10, '.');
    CHECK(presses(up + std::string(25, '#') + up) == "S");
    CHECK(presses(up + "#.#.####################.#.#." + up) == "S");  // bounce at both ends
    CHECK(presses(up + std::string(25, '#') + "..#.." + up) == "S");   // chatter on release
    CHECK(presses(up + "##" + up) == "");                              // glitch
    CHECK(presses(up + std::string(200, '#') + up) == "");             // neither short nor held
    CHECK(presses(up + std::string(500, '#')) == "H");                 // reported while held, once
    CHECK(presses(up + std::string(500, '#') + up) == "H");            // and nothing on release
    CHECK(presses(up + std::string(350, '#') + "..#.#" + std::string(40, '#') + up) == "H");
    CHECK(presses(up + std::string(25, '#') + up + std::string(25, '#') + up) == "SS");
    CHECK(presses(std::string(500, '#') + up + std::string(25, '#') + up) == "HS");  // works after a hold
}

void testJson() {
    ot::Value m = ot::Value::map();
    m.set("a", 1).set("b", 2).set("a", 3);  // replaces, not repeats
    CHECK(ot::toJson(m) == R"({"a":3,"b":2})");
    CHECK(m.get("b") && m.get("b")->integer == 2 && !m.get("c"));
    ot::Value v = ot::Value::map();
    v.set("a", 1).set("b", true).set("c", 2.5).set("d", ot::Value()).set("e", ot::Value::list().push("x").push(ot::Value::map()));
    CHECK(ot::toJson(v) == R"({"a":1,"b":true,"c":2.5,"d":null,"e":["x",{}]})");
    CHECK(ot::toJson("q\"\\\n\x01") == R"("q\"\\\u000a\u0001")");
    CHECK(ot::toJson("\xC2\xB0") == "\"\xC2\xB0\"");
    CHECK(ot::toJson("\xFF\xC0\xAF") == "\"\xEF\xBF\xBD\xEF\xBF\xBD\xEF\xBF\xBD\"");
    CHECK(ot::toJson("\xE2\x82") == "\"\xEF\xBF\xBD\xEF\xBF\xBD\"");  // cut short
    CHECK(ot::toJson(0.0 / 0.0) == "null");
}

void testPng() {
    memset(frame, 0xFF, ot::FRAME_BYTES);
    const std::string png = ot::encodePng(frame);
    CHECK(png.compare(0, 8, "\x89PNG\r\n\x1a\n") == 0);
    CHECK(png.size() > ot::FRAME_BYTES && png.size() < ot::FRAME_BYTES + 1024);
    CHECK(png.compare(png.size() - 8, 4, "IEND") == 0);
}

uint32_t counter = 0;
uint32_t countingRandom() { return counter++; }

void testAccessCode() {
    using Result = ot::AccessCode::Result;
    ot::AccessCode access;
    CHECK(!access.isOpen() && access.display().empty());
    CHECK(access.check("") == Result::Closed && access.check("ABCDEFGH") == Result::Closed);
    counter = 0;
    access.open(countingRandom);
    CHECK(access.text() == "ABCDEFGH" && access.display() == "ABCD-EFGH");
    CHECK(access.check("ABCDEFGH") == Result::Ok && access.check(" abcd-efgh ") == Result::Ok);
    CHECK(access.check("ABCDEFG") == Result::Wrong && access.check("ABCDEFGHA") == Result::Wrong);
    for (int i = 0; i < 20; i++) CHECK(access.check("") == Result::Wrong);  // empty never locks
    for (int i = 2; i < ot::AccessCode::MAX_FAILURES; i++) CHECK(access.check("ZZZZZZZZ") == Result::Wrong);
    CHECK(access.check("ABCDEFGH") == Result::Locked);
    access.open(countingRandom);  // reopening gives a new code
    CHECK(access.text() == "JKLMNPQR" && access.check("ABCDEFGH") == Result::Wrong);
    CHECK(access.check("JKLMNPQR") == Result::Ok);
    access.close();
    CHECK(access.check("JKLMNPQR") == Result::Closed);
}

void testChanges() {
    using Kind = ot::Change::Kind;
    ot::AccessCode access;
    ot::Form form;
    form.latitude = " -37.81 ";
    form.longitude = "144.96";
    form.place = " Home ";
    form.ssid = "net";
    form.password = "example-password";
    ot::Change change;
    const auto status = [&](ot::Endpoint e, const char* code) {
        change = ot::Change();
        const int s = ot::acceptChange(e, access, code, form, change).status;
        CHECK((s == 202) == (change.kind != Kind::None));
        return s;
    };
    CHECK(status(ot::Endpoint::Location, "ABCDEFGH") == 403);
    counter = 0;
    access.open(countingRandom);
    CHECK(status(ot::Endpoint::Location, "") == 401 && status(ot::Endpoint::Wifi, "nope") == 401);
    CHECK(status(ot::Endpoint::Location, "ABCD-EFGH") == 202);
    CHECK(change.kind == Kind::Location && change.latitude == -37.81 && change.longitude == 144.96);
    CHECK(change.place == "Home");
    for (const char* bad : {"", "91", "-90.1", "1e1", "nan", "inf", "0x10", "12abc", "--1", "."}) {
        form.latitude = bad;
        CHECK(status(ot::Endpoint::Location, "ABCDEFGH") == 400);
    }
    form.latitude = "0";
    form.longitude = "180.5";
    CHECK(status(ot::Endpoint::Location, "ABCDEFGH") == 400);
    form.longitude = "-180";
    for (const std::string& bad : {std::string(41, 'x'), std::string("a\nb")}) {
        form.place = bad;
        CHECK(status(ot::Endpoint::Location, "ABCDEFGH") == 400);
    }
    form.place = "  ";  // keeps the name
    CHECK(status(ot::Endpoint::Location, "ABCDEFGH") == 202 && change.move && change.place.empty());
    CHECK(status(ot::Endpoint::Location, "ABCDEFGH") == 202);
    form.latitude = form.longitude = " ";
    CHECK(status(ot::Endpoint::Location, "ABCDEFGH") == 400);  // nothing to change
    form.place = "Name only";
    CHECK(status(ot::Endpoint::Location, "ABCDEFGH") == 202 && !change.move && change.place == "Name only");
    form.longitude = "10";  // one without the other
    CHECK(status(ot::Endpoint::Location, "ABCDEFGH") == 400);
    CHECK(status(ot::Endpoint::Wifi, "ABCDEFGH") == 202 && change.ssid == "net");
    for (const std::string& good : {std::string(), std::string(8, 'p'), std::string(63, 'p'), std::string(64, 'a')}) {
        form.password = good;
        CHECK(status(ot::Endpoint::Wifi, "ABCDEFGH") == 202 && change.password == good);
    }
    for (const std::string& bad : {std::string(7, 'p'), std::string(64, 'p'), std::string(65, 'a'), std::string("abc\tdefgh")}) {
        form.password = bad;
        CHECK(status(ot::Endpoint::Wifi, "ABCDEFGH") == 400);
    }
    form.password = "";
    for (const std::string& bad : {std::string(), std::string(33, 's'), std::string("a\0b", 3)}) {
        form.ssid = bad;
        CHECK(status(ot::Endpoint::Wifi, "ABCDEFGH") == 400);
    }
    CHECK(status(ot::Endpoint::Screen, "ABCDEFGH") == 404);
}

void testCalendarSetting() {
    std::string url = "  webcal://example.com/a%20b.ics?key=1 ";
    CHECK(ot::normalizeCalendarUrl(url) && url == "https://example.com/a%20b.ics?key=1");
    url = "HTTPS://example.com/c.ics";
    CHECK(ot::normalizeCalendarUrl(url) && url == "https://example.com/c.ics");
    for (const std::string& bad :
         {std::string(), std::string("http://example.com/a"), std::string("https://"), std::string("https:///a"),
          std::string("example.com/a.ics"), std::string("https://a b"), std::string("https://a\nb"),
          std::string("https://a\0b", 11), "https://" + std::string(1000, 'a')}) {
        std::string copy = bad;
        CHECK(!ot::normalizeCalendarUrl(copy) && copy == bad);
    }

    ot::AccessCode access;
    ot::Form form;
    form.url = "https://example.com/private.ics";
    ot::Change change;
    const auto send = [&](const char* code, bool own_link) {
        change = ot::Change();
        const ot::Reply reply = ot::acceptChange(ot::Endpoint::Calendar, access, code, form, change, own_link);
        CHECK((reply.status == 202) == (change.kind == ot::Change::Kind::Calendar));
        CHECK(reply.message.find("example.com") == std::string::npos);  // never repeated back
        return reply.status;
    };
    CHECK(send("ABCDEFGH", true) == 403);  // settings page closed
    counter = 0;
    access.open(countingRandom);
    CHECK(send("ZZZZZZZZ", true) == 401);
    CHECK(send("ABCDEFGH", false) == 403);  // not over a shared network
    CHECK(send("ABCDEFGH", true) == 202 && change.calendar == form.url);
    form.url = "ftp://example.com";
    CHECK(send("ABCDEFGH", true) == 400);
    form.url = "";
    CHECK(send("ABCDEFGH", true) == 400);
    form.remove = "1";
    CHECK(send("ABCDEFGH", false) == 202 && change.calendar.empty());
}

void testReadingPrivateData() {
    ot::AccessCode access;
    CHECK(ot::allowReading(false, access, "").status == 200);
    CHECK(ot::allowReading(true, access, "").status == 403);
    CHECK(ot::allowReading(true, access, "ABCDEFGH").status == 403);  // settings page closed
    counter = 0;
    access.open(countingRandom);
    for (int i = 0; i < 20; i++) CHECK(ot::allowReading(true, access, "").status == 401);  // never locks
    CHECK(ot::allowReading(true, access, "abcd-efgh").status == 200);
    for (int i = 0; i < ot::AccessCode::MAX_FAILURES; i++)
        CHECK(ot::allowReading(true, access, "ZZZZZZZZ").status == 401);
    CHECK(ot::allowReading(true, access, "ABCDEFGH").status == 429);
}

// Two settings pages that differ only in their secrets must look the same once
// hidden, or the web copy would leak them.
void testHiddenSecrets() {
    static uint8_t other[ot::FRAME_BYTES];
    ot::SettingsInfo info;
    const char widest[] = "WWWW-WWWW";
    CHECK(ot::Canvas::textWidth(*ot::findFont("bold24"), widest, strlen(widest)) <= 232);  // shown uncut
    info.ssid = std::string(32, 'W');
    info.ip = "255.255.255.255";
    info.hostname = "opentabula";
    info.place = std::string(40, 'W');
    info.last_update = std::string(60, 'W');
    for (int n : {21, 25, 29, 33, 41}) {
        info.qr.size = n;
        info.qr.modules.assign(n * n, 1);
        info.code = "WWWW-WWWW";
        ot::Canvas a(frame);
        ot::drawSettings(a, info);
        info.qr.modules.assign(n * n, 0);
        info.code = "2222-2222";
        ot::Canvas b(other);
        ot::drawSettings(b, info);
        CHECK(memcmp(frame, other, ot::FRAME_BYTES) != 0);
        ot::hideSettingsSecrets(a);
        ot::hideSettingsSecrets(b);
        CHECK(memcmp(frame, other, ot::FRAME_BYTES) == 0);
    }
}

void testHiddenAccessPointSecrets() {
    static uint8_t other[ot::FRAME_BYTES];
    const char password[] = "WWWWWWWWWW";
    CHECK(ot::Canvas::textWidth(*ot::findFont("bold24"), password, strlen(password)) <= 360);  // shown uncut
    for (int n : {21, 25, 29, 33, 41}) {
        ot::AccessPointInfo info;
        info.ssid = "OpenTabula-WWWW";
        info.address = "http://192.168.4.1/";
        info.message = std::string(100, 'W');
        info.join.size = info.open.size = n;
        info.join.modules.assign(n * n, 1);
        info.open.modules.assign(n * n, 1);
        info.password = password;
        info.code = "WWWW-WWWW";
        ot::Canvas a(frame);
        ot::drawAccessPoint(a, info);
        info.join.modules.assign(n * n, 0);
        info.open.modules.assign(n * n, 0);
        info.password = "2222222222";
        info.code = "2222-2222";
        ot::Canvas b(other);
        ot::drawAccessPoint(b, info);
        CHECK(memcmp(frame, other, ot::FRAME_BYTES) != 0);
        ot::hideAccessPointSecrets(a);
        ot::hideAccessPointSecrets(b);
        CHECK(memcmp(frame, other, ot::FRAME_BYTES) == 0);
    }
}

int main(int argc, char** argv) {
    memset(memory, 0xA5, sizeof memory);
    testParser(host::readFile(argc > 1 ? argv[1] : "fixtures/open-meteo.json"));
    testDrawing();
    testLimits();
    testSandbox();
    testButton();
    testJson();
    testPng();
    testAccessCode();
    testChanges();
    testCalendarSetting();
    testReadingPrivateData();
    testHiddenSecrets();
    testHiddenAccessPointSecrets();
    for (int i = 0; i < 64; i++) CHECK(memory[i] == 0xA5 && memory[sizeof memory - 1 - i] == 0xA5);
    if (failures) return 1;
    puts("all core tests passed");
}
