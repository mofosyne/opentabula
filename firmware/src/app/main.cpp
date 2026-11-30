// OpenTabula: connectors fill slots, a Lua script draws them, the panel shows
// the frame. This version stays awake and is set up in the web interface while
// the settings page is open (over the network or the device's own access point),
// or over the USB console.
#include <Arduino.h>
#include <ESPmDNS.h>
#include <Preferences.h>
#include <WiFi.h>
#include <esp_heap_caps.h>
#include <esp_timer.h>
#include <time.h>

#include <vector>

#include "../hw/board.h"
#include "../hw/epd_uc8179.h"
#include "button.h"
#include "canvas.h"
#include "fetch.h"
#include "ical.h"
#include "json.h"
#include "pages.h"
#include "png.h"
#include "qr.h"
#include "script.h"
#include "settings.h"
#include "weather.h"
#include "web.h"

SET_LOOP_TASK_STACK_SIZE(32 * 1024);  // the Lua parser recurses

extern const char LAYOUT_SCRIPT[] asm("_binary_scripts_weather_lua_start");

namespace {

constexpr uint32_t UPDATE_MS = 30 * 60 * 1000;
constexpr uint32_t RETRY_MS = 2 * 60 * 1000;
constexpr int64_t STALE_AFTER_US = 2LL * 60 * 60 * 1000000;  // without a successful update
constexpr size_t CALENDAR_MAX_BYTES = 8 * 1024 * 1024;
constexpr size_t CONSOLE_LINE = 1100;  // fits the longest calendar address
constexpr uint32_t WIFI_TIMEOUT_MS = 20000;
constexpr uint32_t CLOCK_TIMEOUT_MS = 10000;
constexpr time_t CLOCK_SET_AFTER = 1700000000;
constexpr int FORECAST_DAYS = 5;
constexpr char HOSTNAME[] = "opentabula";
constexpr int AP_IDLE_MINUTES = 10;  // then it closes, and updates resume
constexpr int AP_PASSWORD_LENGTH = 10;  // 50 bits
enum ButtonIndex { UP, SELECT };  // order given to beginButtons

struct Config {
    String ssid, password, place;
    String calendar;  // a secret address: never printed or served
    double latitude, longitude;
} config;

uint8_t frame[ot::FRAME_BYTES];
ot::Slots slots = ot::Value::map();
long utc_offset = 0;
bool have_weather = false;
int64_t fetched_at_us = 0;  // since boot, so setting the clock cannot move it
bool drawn_stale = false;   // the panel shows the out-of-date warning
std::string zone_name;      // the place's time zone, from the forecast
bool have_calendar = false;
int64_t calendar_fetched_at_us = 0;
String last_calendar = "not set";
bool screen_drawn = false;
bool show_settings = false;
uint32_t next_update = 0;
String last_update = "not yet";
String last_script = "not run";
uint32_t screen_version = 0;  // changes with the panel, for the web page
ot::AccessCode access_code;   // open while the settings page is
enum class Secrets { None, Settings, AccessPoint };
Secrets frame_secrets = Secrets::None;  // what the web copy of the panel must hide

// The access point, open from the settings page or by holding the middle button.
bool ap_active = false;
String ap_ssid, ap_password, ap_message;
uint32_t ap_used_at = 0;
ot::Change pending;           // accepted from the web, not yet applied
String wifi_change;           // outcome of the last change from the web

// ---------------------------------------------------------------- settings

void loadConfig() {
    Preferences prefs;
    prefs.begin("ot", false);
    config.ssid = prefs.getString("ssid", "");
    config.password = prefs.getString("pass", "");
    config.place = prefs.getString("place", "Melbourne");
    config.latitude = prefs.getDouble("lat", -37.81);
    config.longitude = prefs.getDouble("lon", 144.96);
    config.calendar = prefs.getString("cal", "");
    if (!config.calendar.isEmpty()) last_calendar = "not yet";
}

void saveConfig() {
    Preferences prefs;
    prefs.begin("ot", false);
    prefs.putString("ssid", config.ssid);
    prefs.putString("pass", config.password);
    prefs.putString("place", config.place);
    prefs.putDouble("lat", config.latitude);
    prefs.putDouble("lon", config.longitude);
    prefs.putString("cal", config.calendar);
}

// ---------------------------------------------------------------- drawing

void* scriptRealloc(void* ptr, size_t size) {
    if (size == 0) {
        heap_caps_free(ptr);
        return nullptr;
    }
    return heap_caps_realloc(ptr, size, MALLOC_CAP_SPIRAM);
}
uint32_t scriptMillis() { return millis(); }
void scriptLog(const char* line) { Serial.printf("lua: %s\n", line); }

float batteryVolts() {
    digitalWrite(board::ADC_EN, HIGH);
    delay(10);
    uint32_t sum = 0;
    for (int i = 0; i < 16; i++) sum += analogReadMilliVolts(board::BAT_ADC);
    digitalWrite(board::ADC_EN, LOW);
    return sum / 16 * 2 / 1000.0f;  // 10k/10k divider
}

int batteryPercent(float volts) {
    if (volts <= 2.5f) return -1;  // no battery reading
    return constrain(lroundf((volts - 3.30f) / 0.85f * 100), 0L, 100L);  // rough: linear from 3.30 V to 4.15 V
}

void showFrame() {
    epd::BusyLog busy;
    if (!epd::show(frame, sizeof frame, busy)) Serial.println("panel: no completion signal on BUSY");
    screen_drawn = true;
    screen_version++;
}

String apAddress() { return "http://" + WiFi.softAPIP().toString() + "/"; }

void drawAccessPointPage() {
    ot::Canvas canvas(frame);
    ot::AccessPointInfo info;
    info.ssid = ap_ssid.c_str();
    info.password = ap_password.c_str();
    info.address = apAddress().c_str();
    info.code = access_code.display();
    // Neither value needs escaping: both use only letters, digits and '-'.
    info.join = app::makeQr(("WIFI:T:WPA;S:" + ap_ssid + ";P:" + ap_password + ";;").c_str());
    info.open = app::makeQr((info.address + "#" + access_code.text()).c_str());
    info.message = ap_message.c_str();
    info.closes_after_min = AP_IDLE_MINUTES;
    ot::drawAccessPoint(canvas, info);
    frame_secrets = Secrets::AccessPoint;
    Serial.println("page: access point");
    showFrame();
}

void drawSettingsPage() {
    ot::Canvas canvas(frame);
    ot::SettingsInfo info;
    info.ssid = config.ssid.c_str();
    if (WiFi.status() == WL_CONNECTED) {
        info.ip = WiFi.localIP().toString().c_str();
        info.rssi = WiFi.RSSI();
    }
    info.hostname = HOSTNAME;
    info.place = config.place.c_str();
    info.last_update = last_update.c_str();
    info.battery_volts = batteryVolts();
    info.battery_percent = batteryPercent(info.battery_volts);
    if (!info.ip.empty()) {
        // The code goes after '#', which browsers do not send in requests.
        info.code = access_code.display();
        info.qr = app::makeQr(("http://" + info.ip + "/#" + access_code.text()).c_str());
    }
    ot::drawSettings(canvas, info);
    frame_secrets = Secrets::Settings;
    Serial.println("page: settings");
    showFrame();
}

bool outOfDate(bool have, int64_t since_us) { return have && esp_timer_get_time() - since_us >= STALE_AFTER_US; }
bool forecastStale() { return outOfDate(have_weather, fetched_at_us); }
bool calendarStale() { return outOfDate(have_calendar, calendar_fetched_at_us); }
bool anyStale() { return forecastStale() || calendarStale(); }

void markStale() {
    if (ot::Value* weather = slots.get("weather")) weather->set("stale", forecastStale());
    if (ot::Value* calendar = slots.get("cal")) calendar->set("stale", calendarStale());
}

// Draws the layout script's picture of the slots as they are now.
ot::Result renderMain(ot::Canvas& canvas) {
    markStale();
    ot::Context context;
    context.slots = &slots;
    const time_t now = time(nullptr);
    if (have_weather && now > CLOCK_SET_AFTER) context.local_time = now + utc_offset;
    context.battery_volts = batteryVolts();
    context.battery_percent = batteryPercent(context.battery_volts);

    const ot::Platform platform{scriptRealloc, scriptMillis, scriptLog};
    const ot::Result result = ot::runScript(LAYOUT_SCRIPT, strlen(LAYOUT_SCRIPT), "=weather.lua", canvas, context,
                                            ot::Limits{}, platform);
    if (!result.ok) {
        // Never leave a blank or half-drawn screen.
        canvas.clear(ot::WHITE);
        const ot::Font& title = *ot::findFont("bold32");
        const ot::Font& body = *ot::findFont("sans18");
        canvas.text(title, 24, 24, "Script error", 12, ot::BLACK);
        canvas.text(body, 24, 90, result.error.data(), result.error.size(), ot::BLACK, ot::Align::Left, 752);
    }
    return result;
}

void drawMainPage() {
    drawn_stale = anyStale();
    frame_secrets = Secrets::None;
    ot::Canvas canvas(frame);
    const ot::Result result = renderMain(canvas);
    if (result.ok)
        last_script = String("ok, ") + result.milliseconds + " ms, " + result.peak_memory + " bytes";
    else
        last_script = String("error: ") + result.error.c_str();
    Serial.printf("script: %s\n", last_script.c_str());
    showFrame();
}

void drawScreen() {
    if (ap_active)
        drawAccessPointPage();
    else if (show_settings)
        drawSettingsPage();
    else
        drawMainPage();
}

ot::Value webStatus() {
    ot::Value status = ot::Value::map();
    const float volts = batteryVolts();
    const int percent = batteryPercent(volts);
    const bool private_data = !config.calendar.isEmpty();
    // A script's error message could quote the private data it was drawing.
    const std::string script =
        private_data && last_script.startsWith("error") ? "error (shown on the screen)" : last_script.c_str();
    status.set("page", show_settings ? "settings" : "weather")
        .set("screen_version", static_cast<long long>(screen_version))
        .set("hostname", HOSTNAME)
        .set("access_point", ap_active)
        .set("ip", std::string((ap_active ? WiFi.softAPIP() : WiFi.localIP()).toString().c_str()))
        .set("ssid", std::string(config.ssid.c_str()))
        .set("rssi", static_cast<int>(WiFi.RSSI()))
        .set("place", std::string(config.place.c_str()))
        .set("last_update", std::string(last_update.c_str()))
        .set("stale", forecastStale())
        .set("script", script)
        .set("calendar", std::string(last_calendar.c_str()))
        .set("private", private_data)
        .set("battery_percent", percent < 0 ? ot::Value() : ot::Value(percent))
        .set("battery_volts", static_cast<double>(volts))
        .set("uptime_s", static_cast<long long>(esp_timer_get_time() / 1000000))
        .set("wifi_change", wifi_change.isEmpty() ? ot::Value() : ot::Value(std::string(wifi_change.c_str())));
    return status;
}

// What the web may see of the panel: never the access code or its QR code, and
// the main screen only with the code once it holds private data.
ot::Reply webScreen(const std::string& code, std::string& png) {
    const bool private_data = !config.calendar.isEmpty();
    // With the code, the main screen as it would be drawn now: the panel itself
    // shows the settings page for as long as the code works.
    if (private_data && (!code.empty() || frame_secrets == Secrets::None)) {
        const ot::Reply verdict = ot::allowReading(true, access_code, code);
        if (verdict.status != 200) return verdict;
        std::vector<uint8_t> main_screen(sizeof frame);
        ot::Canvas canvas(main_screen.data());
        renderMain(canvas);
        png = ot::encodePng(main_screen.data());
    } else if (frame_secrets == Secrets::None) {
        png = ot::encodePng(frame);
    } else {
        std::vector<uint8_t> copy(frame, frame + sizeof frame);
        ot::Canvas canvas(copy.data());
        if (frame_secrets == Secrets::Settings)
            ot::hideSettingsSecrets(canvas);
        else
            ot::hideAccessPointSecrets(canvas);
        png = ot::encodePng(copy.data());
    }
    return {200, ""};
}

ot::Reply webSlots(const std::string& code, std::string& json) {
    const ot::Reply verdict = ot::allowReading(!config.calendar.isEmpty(), access_code, code);
    if (verdict.status == 200) json = ot::toJson(slots);
    return verdict;
}

ot::Reply webChange(ot::Endpoint endpoint, const std::string& code, const ot::Form& form) {
    ot::Reply reply = ot::acceptChange(endpoint, access_code, code, form, pending, ap_active);
    if (reply.status == 202) ap_used_at = millis();
    if (reply.status == 202 && ap_active) {  // there is no internet here to talk about
        if (endpoint == ot::Endpoint::Wifi)
            reply.message = "Trying the network. This access point closes while it tries, and comes back if that fails.";
        else if (endpoint == ot::Endpoint::Location)
            reply.message = "Saved. The forecast updates after the access point is closed.";
        else if (!pending.calendar.empty())
            reply.message = "Saved. The calendar loads after the access point is closed.";
    }
    Serial.printf("web: change request, %d %s\n", reply.status, reply.message.c_str());
    return reply;
}

// ---------------------------------------------------------------- connectors

// Turns the radio off. The .local name service must stop first: it crashes if a
// network interface changes while it runs. False if still connected.
bool leaveWifi() {
    MDNS.end();
    WiFi.disconnect(true);
    const uint32_t start = millis();
    while (WiFi.status() == WL_CONNECTED && millis() - start < 3000) delay(50);
    return WiFi.status() != WL_CONNECTED;
}

bool connectWifi() {
    if (WiFi.status() == WL_CONNECTED) return true;
    MDNS.end();
    Serial.printf("wifi: connecting to \"%s\"\n", config.ssid.c_str());
    WiFi.persistent(false);
    WiFi.setHostname(HOSTNAME);
    WiFi.mode(WIFI_STA);
    WiFi.begin(config.ssid.c_str(), config.password.c_str());
    const uint32_t start = millis();
    while (WiFi.status() != WL_CONNECTED && millis() - start < WIFI_TIMEOUT_MS) delay(100);
    if (WiFi.status() != WL_CONNECTED) {
        WiFi.disconnect(true);  // the name service is already stopped
        return false;
    }
    Serial.printf("wifi: connected, %s\n", WiFi.localIP().toString().c_str());
    if (!MDNS.begin(HOSTNAME))
        Serial.println("wifi: cannot announce the .local name");
    else
        MDNS.addService("http", "tcp", 80);
    WiFi.setSleep(!show_settings);
    app::beginWeb({webScreen, webSlots, webStatus, webChange});
    return true;
}

// Certificate checks need the date, so the clock comes first.
bool syncClock() {
    if (time(nullptr) > CLOCK_SET_AFTER) return true;
    configTime(0, 0, "pool.ntp.org", "time.google.com");
    const uint32_t start = millis();
    while (time(nullptr) <= CLOCK_SET_AFTER && millis() - start < CLOCK_TIMEOUT_MS) delay(100);
    return time(nullptr) > CLOCK_SET_AFTER;
}

bool fetchWeather(std::string& error) {
    std::string body;
    const std::string url = ot::openMeteoUrl(config.latitude, config.longitude, FORECAST_DAYS);
    if (!app::httpsGet(url, 32 * 1024, body, error)) return false;
    ot::Value weather;
    long offset = 0;
    if (!ot::parseOpenMeteo(body, config.place.c_str(), weather, offset, &zone_name)) {
        error = "no forecast in the answer";
        return false;
    }
    utc_offset = offset;
    const time_t local = time(nullptr) + utc_offset;
    struct tm parts;
    gmtime_r(&local, &parts);
    char updated[8], weekday[8], month[8], updated_day[24];
    strftime(updated, sizeof updated, "%H:%M", &parts);
    strftime(weekday, sizeof weekday, "%a", &parts);
    strftime(month, sizeof month, "%b", &parts);
    snprintf(updated_day, sizeof updated_day, "%s %d %s", weekday, parts.tm_mday, month);
    weather.set("updated", updated).set("updated_day", updated_day).set("stale", false);
    slots.set("weather", std::move(weather));
    have_weather = true;
    fetched_at_us = esp_timer_get_time();
    return true;
}

// Needs the forecast first, for the time zone.
bool fetchCalendar(std::string& error) {
    if (!have_weather) {
        error = "waiting for the forecast, which gives the time zone";
        return false;
    }
    ot::CalendarWindow window;
    window.now_utc = time(nullptr);
    window.utc_offset = utc_offset;
    window.zone = zone_name;
    ot::CalendarReader reader(window);
    const auto feed = [&reader](const char* data, size_t len) { reader.feed(data, len); };
    if (!app::httpsRead(config.calendar.c_str(), CALENDAR_MAX_BYTES, feed, error)) return false;
    ot::Value calendar;
    if (!reader.finish(calendar)) {
        error = "the answer is not a complete calendar file";
        return false;
    }
    const time_t local = time(nullptr) + utc_offset;
    struct tm parts;
    gmtime_r(&local, &parts);
    char updated[8];
    strftime(updated, sizeof updated, "%H:%M", &parts);
    calendar.set("updated", updated).set("stale", false);
    slots.set("cal", std::move(calendar));
    have_calendar = true;
    calendar_fetched_at_us = esp_timer_get_time();
    return true;
}

// Fetches the calendar, or records why not. Earlier events stay until they can
// be replaced; with none, the slot carries the reason for the screen.
bool updateCalendar(const std::string& connection_error) {
    if (config.calendar.isEmpty()) return false;
    std::string error = connection_error;
    const bool ok = error.empty() && fetchCalendar(error);
    last_calendar = ok ? "ok" : error.c_str();
    Serial.printf("calendar: %s\n", last_calendar.c_str());
    if (!ok && !have_calendar) {
        ot::Value calendar = ot::Value::map();
        calendar.set("error", error);
        slots.set("cal", std::move(calendar));
    }
    return ok;
}

void update() {
    if (ap_active) {  // joining a network would end the access point
        Serial.println("update: waiting, the access point is on");
        next_update = millis() + RETRY_MS;
        Serial.println("update: done");
        return;
    }
    std::string error;
    bool ok = false;
    if (config.ssid.isEmpty())
        error = "Wi-Fi not set";
    else if (!connectWifi())
        error = "cannot join Wi-Fi";
    else if (!syncClock())
        error = "cannot get the time";
    const bool online = error.empty();
    if (online) ok = fetchWeather(error);

    last_update = ok ? "ok" : error.c_str();
    Serial.printf("update: %s\n", last_update.c_str());
    const bool calendar_ok = updateCalendar(online ? std::string() : error);
    markStale();
    // A failed update keeps what is on the panel, unless nothing is yet or the
    // data has just become out of date. The settings page is only redrawn when
    // asked, not by the periodic update.
    const bool newly_stale = anyStale() && !drawn_stale;
    if (!show_settings && (ok || calendar_ok || !screen_drawn || newly_stale)) drawMainPage();
    next_update = millis() + (ok ? UPDATE_MS : RETRY_MS);
    Serial.println("update: done");
}

// ---------------------------------------------------------------- pages

// Starts the radio with the current name and password.
bool raiseAccessPoint() {
    if (!WiFi.mode(WIFI_AP) || !WiFi.softAP(ap_ssid.c_str(), ap_password.c_str())) return false;
    app::beginWeb({webScreen, webSlots, webStatus, webChange});
    ap_active = true;
    ap_used_at = millis();
    return true;
}

void lowerAccessPoint() {
    if (!ap_active) return;
    WiFi.softAPdisconnect(true);
    ap_active = false;
}

void openSettings() {
    show_settings = true;
    // Wi-Fi power saving makes the web page slow; skip it while settings show.
    if (WiFi.status() == WL_CONNECTED) WiFi.setSleep(false);
    access_code.open(esp_random);  // truly random while Wi-Fi is on
    drawSettingsPage();
}

void closeSettings() {
    const bool was_ap = ap_active;
    lowerAccessPoint();
    show_settings = false;
    access_code.close();
    if (WiFi.status() == WL_CONNECTED) WiFi.setSleep(true);
    drawMainPage();
    if (was_ap) next_update = millis();  // rejoin the network now
}

void openAccessPoint() {
    if (ap_active) return;
    leaveWifi();
    WiFi.mode(WIFI_AP);  // the radio must be on for esp_random to be truly random
    ap_ssid = String("OpenTabula-") + ot::randomText(4, esp_random).c_str();
    ap_password = ot::randomText(AP_PASSWORD_LENGTH, esp_random).c_str();
    ap_message = "";
    access_code.open(esp_random);
    show_settings = true;
    if (!raiseAccessPoint()) {
        Serial.println("access point: cannot start");
        next_update = millis();
        drawSettingsPage();
        return;
    }
    drawAccessPointPage();
}

void handleButtons() {
    const ot::PressEvent select = app::takePress(SELECT), up = app::takePress(UP);
    if (select == ot::PressEvent::Hold)
        openAccessPoint();
    else if (select == ot::PressEvent::Short)
        show_settings ? closeSettings() : openSettings();
    else if (up == ot::PressEvent::Short && show_settings)
        openAccessPoint();
}

// ---------------------------------------------------------------- changes

// Drops what was fetched, and redraws at the next update even if that fails.
void forgetData() {
    slots = ot::Value::map();
    have_weather = have_calendar = false;
    screen_drawn = false;
}

void setLocation(double latitude, double longitude, const String& place) {
    config.latitude = latitude;
    config.longitude = longitude;
    if (!place.isEmpty()) config.place = place;
    saveConfig();
    Serial.println("location: saved");
    forgetData();
    update();
    if (show_settings) drawScreen();
}

// An empty address removes the calendar.
void setCalendar(const String& url) {
    config.calendar = url;
    saveConfig();
    last_calendar = url.isEmpty() ? "not set" : "not yet";
    Serial.println(url.isEmpty() ? "calendar: removed" : "calendar: saved");
    forgetData();  // so nothing from an earlier calendar stays on the panel
    update();
    if (show_settings) drawScreen();
}

// Saves the new network only once it has been joined, so a mistake typed into
// the web page cannot cut the device off.
void tryWifi(const String& ssid, const String& password) {
    const String old_ssid = config.ssid, old_password = config.password;
    const bool from_ap = ap_active;
    lowerAccessPoint();
    config.ssid = ssid;
    config.password = password;
    if (leaveWifi() && connectWifi()) {
        saveConfig();
        wifi_change = "joined " + ssid;
    } else {
        config.ssid = old_ssid;
        config.password = old_password;
        wifi_change = "could not join " + ssid;
        // Back where the request came from, with the same name and password.
        if (from_ap) {
            ap_message = "Could not join " + ssid + ". Check the name and password.";
            if (!raiseAccessPoint()) Serial.println("access point: cannot start");
        }
    }
    Serial.printf("wifi: %s\n", wifi_change.c_str());
    update();  // fetches, or rejoins the previous network; waits if the access point is on
    if (show_settings) drawScreen();
}

void applyPending() {
    if (pending.kind == ot::Change::Kind::None) return;
    const ot::Change change = pending;
    pending = ot::Change();
    delay(500);  // let the reply leave before the network goes away
    if (change.kind == ot::Change::Kind::Location)
        setLocation(change.move ? change.latitude : config.latitude, change.move ? change.longitude : config.longitude,
                    change.place.c_str());
    else if (change.kind == ot::Change::Kind::Calendar)
        setCalendar(change.calendar.c_str());
    else
        tryWifi(change.ssid.c_str(), change.password.c_str());
}

// ---------------------------------------------------------------- console

void printStatus() {
    Serial.printf("wifi: \"%s\" %s", config.ssid.c_str(),
                  WiFi.status() == WL_CONNECTED ? "connected " : "not connected");
    if (WiFi.status() == WL_CONNECTED)
        Serial.printf("%s, %d dBm", WiFi.localIP().toString().c_str(), WiFi.RSSI());
    Serial.println();
    if (ap_active) Serial.printf("access point: %s\n", ap_ssid.c_str());
    Serial.printf("location: %.2f %.2f %s\n", config.latitude, config.longitude, config.place.c_str());
    Serial.printf("last update: %s\n", last_update.c_str());
    Serial.printf("script: %s\n", last_script.c_str());
    Serial.printf("calendar: %s, %s\n", config.calendar.isEmpty() ? "no address" : "address set",
                  last_calendar.c_str());
    Serial.printf("free: %u heap, %u psram; battery %.2f V\n", ESP.getFreeHeap(), ESP.getFreePsram(),
                  batteryVolts());
}

// Splits at the first separator; the rest keeps its own spaces.
String takeWord(String& rest, char separator) {
    const int at = rest.indexOf(separator);
    String word = at < 0 ? rest : rest.substring(0, at);
    rest = at < 0 ? String() : rest.substring(at + 1);
    return word;
}

void runCommand(String line) {
    // "wifi<TAB>ssid<TAB>password" allows spaces; typed by hand, spaces separate.
    const char separator = line.indexOf('\t') >= 0 ? '\t' : ' ';
    const String command = takeWord(line, separator);
    if (command == "wifi") {
        const String ssid = takeWord(line, separator);
        if (ssid.isEmpty()) {
            Serial.println("usage: wifi SSID PASSWORD");
            return;
        }
        config.ssid = ssid;
        config.password = line;
        saveConfig();
        Serial.println("wifi: saved");
        lowerAccessPoint();
        leaveWifi();
        update();
        if (show_settings) drawScreen();
    } else if (command == "location") {
        const String lat = takeWord(line, separator), lon = takeWord(line, separator);
        char *lat_end = nullptr, *lon_end = nullptr;
        const double a = strtod(lat.c_str(), &lat_end), o = strtod(lon.c_str(), &lon_end);
        if (lat.isEmpty() || lon.isEmpty() || *lat_end || *lon_end || !(fabs(a) <= 90) || !(fabs(o) <= 180)) {
            Serial.println("usage: location LATITUDE LONGITUDE [NAME]");
            return;
        }
        setLocation(a, o, line);
    } else if (command == "calendar") {
        std::string url = line.c_str();
        if (line == "off")
            setCalendar("");
        else if (ot::normalizeCalendarUrl(url))
            setCalendar(url.c_str());
        else
            Serial.println("usage: calendar https://... (or webcal://...), or: calendar off");
    } else if (command == "fetch") {
        update();
    } else if (command == "redraw") {
        drawScreen();
    } else if (command == "settings") {  // same as the middle button
        show_settings ? closeSettings() : openSettings();
    } else if (command == "ap") {  // same as holding the middle button
        openAccessPoint();
    } else if (command == "status") {
        printStatus();
    } else if (command == "forget") {
        config.ssid = config.password = "";
        saveConfig();
        if (!ap_active) leaveWifi();
        Serial.println("wifi: forgotten");
    } else {
        Serial.println(
            "commands: status, wifi SSID PASSWORD, location LAT LON [NAME], calendar URL|off, fetch, redraw, settings, "
            "ap, forget");
    }
}

void pollConsole() {
    static String line;
    static bool too_long = false;
    while (Serial.available()) {
        const char c = Serial.read();
        if (c == '\n' || c == '\r') {
            if (too_long)
                Serial.println("line too long, ignored");  // not cut: half an address must not be saved
            else if (!line.isEmpty())
                runCommand(line);
            line = "";
            too_long = false;
        } else if (line.length() < CONSOLE_LINE) {
            line += c;
        } else {
            too_long = true;
        }
    }
}

}  // namespace

void setup() {
    Serial.setRxBufferSize(2 * CONSOLE_LINE);  // a long line may arrive during a download
    Serial.begin(115200);
    pinMode(board::PWR_EN, OUTPUT);
    digitalWrite(board::PWR_EN, HIGH);
    pinMode(board::ADC_EN, OUTPUT);
    digitalWrite(board::ADC_EN, LOW);
    const int pins[] = {board::BUTTONS[0], board::BUTTONS[1]};  // UP, SELECT
    if (!app::beginButtons(pins, 2)) Serial.println("buttons: cannot start");
    loadConfig();
    screen_version = esp_random() >> 1;  // so a restart looks like a change
    delay(1500);  // let the host open the USB port
    update();
}

void loop() {
    pollConsole();
    app::pollWeb();
    applyPending();
    handleButtons();
    if (ap_active && millis() - ap_used_at >= AP_IDLE_MINUTES * 60000u) closeSettings();
    if (static_cast<int32_t>(millis() - next_update) >= 0) update();
    delay(10);
}
