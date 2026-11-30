#include "epd_uc8179.h"

#include <Arduino.h>
#include <SPI.h>

#include <initializer_list>

#include "board.h"

namespace epd {
namespace {

// A full refresh takes about 4 s on this panel.
constexpr uint32_t REFRESH_TIMEOUT_MS = 15000;
constexpr uint32_t BUSY_TIMEOUT_MS = 5000;

const SPISettings SPI_CFG(4000000, MSBFIRST, SPI_MODE0);

void transfer(bool is_data, const uint8_t* bytes, size_t len) {
    digitalWrite(board::EPD_DC, is_data ? HIGH : LOW);
    digitalWrite(board::EPD_CS, LOW);
    SPI.beginTransaction(SPI_CFG);
    SPI.writeBytes(bytes, len);
    SPI.endTransaction();
    digitalWrite(board::EPD_CS, HIGH);
}

void command(uint8_t cmd, std::initializer_list<uint8_t> args = {}) {
    transfer(false, &cmd, 1);
    if (args.size()) transfer(true, args.begin(), args.size());
}

// BUSY_N per the controller family: low while busy. See BusyLog.
void wait_idle() {
    delay(10);
    const uint32_t start = millis();
    while (digitalRead(board::EPD_BUSY) == LOW && millis() - start < BUSY_TIMEOUT_MS) delay(5);
}

// Records BUSY edges until the panel has gone busy and come back, or times out.
bool watch_refresh(BusyLog& log) {
    int last = log.level_before;
    bool was_busy = false;
    const uint32_t start = millis();
    while (millis() - start < REFRESH_TIMEOUT_MS) {
        const int now = digitalRead(board::EPD_BUSY);
        if (now != last && log.count < BusyLog::MAX) {
            log.at_ms[log.count] = millis() - start;
            log.level[log.count] = now;
            log.count++;
        }
        last = now;
        was_busy |= now == LOW;
        if (was_busy && now == HIGH) break;
        delay(1);
    }
    log.level_after = last;
    return was_busy && last == HIGH;
}

// Wakes the controller from deep sleep with a hardware reset.
void wake() {
    pinMode(board::EPD_CS, OUTPUT);
    digitalWrite(board::EPD_CS, HIGH);
    pinMode(board::EPD_DC, OUTPUT);
    pinMode(board::EPD_RST, OUTPUT);
    pinMode(board::EPD_BUSY, INPUT);
    SPI.begin(board::EPD_SCK, -1, board::EPD_MOSI, -1);

    // Hardware reset (also wakes the panel from deep sleep).
    digitalWrite(board::EPD_RST, HIGH);
    delay(20);
    digitalWrite(board::EPD_RST, LOW);
    delay(4);
    digitalWrite(board::EPD_RST, HIGH);
    delay(20);
    wait_idle();
}

void refreshAndSleep(BusyLog& log, bool& ok) {
    log.level_before = digitalRead(board::EPD_BUSY);
    command(0x12);  // refresh
    ok = watch_refresh(log);

    command(0x02);  // power off
    wait_idle();
    command(0x07, {0xA5});  // deep sleep
}

// The window's rows of a full frame, after the command that selects a buffer.
void sendWindow(uint8_t cmd, const uint8_t* frame, Window window) {
    constexpr int STRIDE = 800 / 8;
    command(cmd);
    for (int row = window.y; row < window.y + window.h; row++)
        transfer(true, frame + row * STRIDE + window.x / 8, window.w / 8);
}

}  // namespace

bool show(const uint8_t* frame, size_t len, BusyLog& log) {
    log = BusyLog{};
    wake();

    command(0x01, {0x07, 0x07, 0x3F, 0x3F});  // power setting
    command(0x04);                            // power on
    wait_idle();
    command(0x00, {0x1F});                    // panel: black/white, LUT from OTP
    command(0x61, {0x03, 0x20, 0x01, 0xE0});  // resolution 800x480
    command(0x15, {0x00});                    // single SPI
    command(0x50, {0x29, 0x07});              // data polarity: 1 = white
    command(0x60, {0x22});                    // gate/source non-overlap

    // "Old" buffer all white, then the new frame.
    uint8_t white[100];
    memset(white, 0xFF, sizeof white);
    command(0x10);
    for (size_t sent = 0; sent < len; sent += sizeof white)
        transfer(true, white, min(sizeof white, len - sent));
    command(0x13);
    transfer(true, frame, len);

    bool ok;
    refreshAndSleep(log, ok);
    return ok;
}

// Command values follow Seeed_GFX's UC8179_Defines.h; see docs/CONTEXT.md.
bool showPartial(const uint8_t* previous, const uint8_t* frame, Window window, BusyLog& log) {
    log = BusyLog{};
    if (window.x < 0 || window.y < 0 || window.w <= 0 || window.h <= 0 || window.x % 8 || window.w % 8 ||
        window.x + window.w > 800 || window.y + window.h > 480)
        return false;
    wake();

    command(0x00, {0x1F});  // panel: black/white, waveforms from OTP
    command(0x04);          // power on
    wait_idle();
    command(0xE0, {0x02});  // use the temperature given next, not the sensor's
    command(0xE5, {0x6E});  // the value that selects the partial waveform
    command(0x50, {0xA9, 0x07});  // 1 = white, border left floating

    const int right = window.x + window.w - 1, bottom = window.y + window.h - 1;
    command(0x91);  // partial mode
    command(0x90, {static_cast<uint8_t>(window.x >> 8), static_cast<uint8_t>(window.x),
                   static_cast<uint8_t>(right >> 8), static_cast<uint8_t>(right),
                   static_cast<uint8_t>(window.y >> 8), static_cast<uint8_t>(window.y),
                   static_cast<uint8_t>(bottom >> 8), static_cast<uint8_t>(bottom), 0x01});
    sendWindow(0x10, previous, window);  // reset lost the controller's copy
    sendWindow(0x13, frame, window);

    bool ok;
    refreshAndSleep(log, ok);
    return ok;
}

}  // namespace epd
