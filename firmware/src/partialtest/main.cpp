// Partial refresh experiment. Middle button or serial 'g': ten partial updates.
// Top button or serial 'f': full refresh of the same picture, to compare.
#include <Arduino.h>
#include <string.h>

#include "../hw/board.h"
#include "../hw/epd_uc8179.h"
#include "canvas.h"
#include "press.h"

namespace {

constexpr int STEPS = 10;
constexpr int MAX_PARTIALS = 30;  // then clean the panel before going on
constexpr epd::Window WINDOW{40, 112, 720, 208};

uint8_t frame[ot::FRAME_BYTES];
uint8_t shown[ot::FRAME_BYTES];  // what is on the panel
int count = 0;
int partials = 0;  // since the last full refresh

void label(ot::Canvas& canvas, const char* font, int x, int y, const char* text) {
    canvas.text(*ot::findFont(font), x, y, text, strlen(text), ot::BLACK);
}

void draw() {
    ot::Canvas canvas(frame);
    canvas.clear(ot::WHITE);
    label(canvas, "bold32", 40, 24, "Partial refresh test");
    label(canvas, "sans18", 40, 76, "Only the framed area is redrawn by a partial update.");
    canvas.rect(WINDOW.x - 2, WINDOW.y - 2, WINDOW.w + 4, WINDOW.h + 4, ot::BLACK);

    // A number that changes, a block that flips, and a pattern that does not change.
    char number[8];
    snprintf(number, sizeof number, "%d", count);
    label(canvas, "digits128", 64, 140, number);
    if (count % 2) canvas.fillRect(320, 136, 180, 160, ot::BLACK);
    for (int y = 0; y < 10; y++)
        for (int x = 0; x < 11; x++)
            if ((x + y) % 2 == 0) canvas.fillRect(544 + x * 16, 136 + y * 16, 16, 16, ot::BLACK);

    label(canvas, "sans24", 40, 340, "This text is outside the area and should not change.");
    label(canvas, "sans18", 40, 440, "Middle button: 10 partial updates.   Top button: full refresh.");
}

void full() {
    draw();
    epd::BusyLog log;
    const uint32_t start = millis();
    const bool ok = epd::show(frame, sizeof frame, log);
    Serial.printf("full: %s, refresh %u ms, total %lu ms\n", ok ? "ok" : "NO BUSY SIGNAL",
                  log.count ? log.at_ms[log.count - 1] : 0, millis() - start);
    memcpy(shown, frame, sizeof frame);
    partials = 0;
}

void partial() {
    count++;
    draw();
    epd::BusyLog log;
    const uint32_t start = millis();
    const bool ok = epd::showPartial(shown, frame, WINDOW, log);
    Serial.printf("partial %d: %s, refresh %u ms, total %lu ms\n", count, ok ? "ok" : "NO BUSY SIGNAL",
                  log.count ? log.at_ms[log.count - 1] : 0, millis() - start);
    memcpy(shown, frame, sizeof frame);
    partials++;
}

void run() {
    if (partials + STEPS > MAX_PARTIALS) full();
    for (int i = 0; i < STEPS; i++) {
        partial();
        delay(800);
    }
    Serial.printf("done: %d partial updates since the last full refresh\n", partials);
}

}  // namespace

void setup() {
    Serial.begin(115200);
    pinMode(board::PWR_EN, OUTPUT);
    digitalWrite(board::PWR_EN, HIGH);
    for (int pin : board::BUTTONS) pinMode(pin, INPUT);
    delay(2000);
    full();
}

void loop() {
    static ot::Press top, middle;
    if (top.sample(digitalRead(board::BUTTONS[0]) == LOW, millis()) == ot::PressEvent::Short) full();
    if (middle.sample(digitalRead(board::BUTTONS[1]) == LOW, millis()) == ot::PressEvent::Short) run();
    switch (Serial.read()) {
        case 'f': full(); break;
        case 'g': run(); break;
    }
    delay(10);
}
