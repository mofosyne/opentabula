// OpenTabula hardware bring-up. Draws a test pattern once, then reports
// buttons and battery over USB serial. Stays awake so the port stays up.
// Serial commands: i = report, r = redraw.
#include <Arduino.h>
#include <SPI.h>
#include <driver/gpio.h>

#include "../hw/board.h"
#include "../hw/epd_uc8179.h"
#include "pattern.h"

namespace {

constexpr uint32_t HEARTBEAT_MS = 5000;
constexpr uint32_t DEBOUNCE_MS = 20;

uint8_t frame[pattern::FRAME_BYTES];
epd::BusyLog busy_log;
uint8_t ext_flash_id[2][3];  // [MISO pulled down, up]

struct Button {
    int stable = HIGH;
    int raw = HIGH;
    uint32_t changed_at = 0;
} buttons[3];

float battery_volts() {
    digitalWrite(board::ADC_EN, HIGH);
    delay(10);
    uint32_t sum = 0;
    for (int i = 0; i < 16; i++) sum += analogReadMilliVolts(board::BAT_ADC);
    digitalWrite(board::ADC_EN, LOW);
    return sum / 16 * 2 / 1000.0f;  // 10k/10k divider
}

// JEDEC ID of the driver board's own SPI flash (read only). Read twice, with
// MISO pulled each way: if the answer follows the pull, nothing is driving it.
void read_ext_flash_id() {
    SPIClass bus(HSPI);
    bus.begin(board::FLASH_SCK, board::FLASH_MISO, board::FLASH_MOSI, -1);
    pinMode(board::FLASH_CS, OUTPUT);
    digitalWrite(board::FLASH_CS, HIGH);
    bus.beginTransaction(SPISettings(1000000, MSBFIRST, SPI_MODE0));

    digitalWrite(board::FLASH_CS, LOW);
    bus.transfer(0xAB);  // release from deep power-down
    digitalWrite(board::FLASH_CS, HIGH);
    delay(1);

    for (int pass = 0; pass < 2; pass++) {
        gpio_set_pull_mode((gpio_num_t)board::FLASH_MISO,
                           pass == 0 ? GPIO_PULLDOWN_ONLY : GPIO_PULLUP_ONLY);
        delay(1);
        digitalWrite(board::FLASH_CS, LOW);
        bus.transfer(0x9F);
        for (uint8_t& b : ext_flash_id[pass]) b = bus.transfer(0);
        digitalWrite(board::FLASH_CS, HIGH);
    }
    bus.endTransaction();
    bus.end();
}

void report() {
    Serial.println("--- report");
    Serial.printf("flash %u bytes, psram %u bytes\n", ESP.getFlashChipSize(), ESP.getPsramSize());
    for (int pass = 0; pass < 2; pass++)
        Serial.printf("ext flash JEDEC id (MISO pulled %s): %02X %02X %02X\n",
                      pass == 0 ? "down" : "up", ext_flash_id[pass][0], ext_flash_id[pass][1],
                      ext_flash_id[pass][2]);
    Serial.printf("busy: before=%d after=%d edges=%d", busy_log.level_before, busy_log.level_after,
                  busy_log.count);
    for (int i = 0; i < busy_log.count; i++)
        Serial.printf(" [%u ms -> %d]", busy_log.at_ms[i], busy_log.level[i]);
    Serial.println();
}

void redraw() {
    Serial.println("refreshing panel...");
    pattern::draw(frame);
    epd::show(frame, sizeof frame, busy_log);
    report();
}

void poll_buttons() {
    for (int i = 0; i < 3; i++) {
        Button& b = buttons[i];
        const int raw = digitalRead(board::BUTTONS[i]);
        if (raw != b.raw) {
            b.raw = raw;
            b.changed_at = millis();
        } else if (raw != b.stable && millis() - b.changed_at >= DEBOUNCE_MS) {
            b.stable = raw;
            Serial.printf("button%d (GPIO%d) %s\n", i + 1, board::BUTTONS[i],
                          raw == LOW ? "pressed" : "released");
        }
    }
}

}  // namespace

void setup() {
    Serial.begin(115200);

    pinMode(board::PWR_EN, OUTPUT);
    digitalWrite(board::PWR_EN, HIGH);
    pinMode(board::ADC_EN, OUTPUT);
    digitalWrite(board::ADC_EN, LOW);
    for (int pin : board::BUTTONS) pinMode(pin, INPUT);
    delay(2000);  // let the host open the USB port

    read_ext_flash_id();
    redraw();
}

void loop() {
    static uint32_t last_beat = 0;
    poll_buttons();

    if (millis() - last_beat >= HEARTBEAT_MS) {
        last_beat = millis();
        Serial.printf("battery %.3f V, buttons %d %d %d\n", battery_volts(), buttons[0].stable,
                      buttons[1].stable, buttons[2].stable);
    }

    switch (Serial.read()) {
        case 'i': report(); break;
        case 'r': redraw(); break;
    }
    delay(1);
}
