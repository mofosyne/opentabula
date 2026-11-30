#include "button.h"

#include <Arduino.h>
#include <esp_timer.h>

#include <atomic>

namespace app {

namespace {

constexpr uint32_t SAMPLE_US = 10000;

struct Button {
    int pin;
    ot::Press press;
    std::atomic<ot::PressEvent> pending{ot::PressEvent::None};
} buttons[MAX_BUTTONS];
int watched = 0;

void onSample(void*) {
    for (int i = 0; i < watched; i++) {
        const ot::PressEvent event = buttons[i].press.sample(digitalRead(buttons[i].pin) == LOW, millis());
        if (event != ot::PressEvent::None) buttons[i].pending = event;
    }
}

}  // namespace

bool beginButtons(const int* pins, int count) {
    watched = count < MAX_BUTTONS ? count : MAX_BUTTONS;
    for (int i = 0; i < watched; i++) {
        buttons[i].pin = pins[i];
        pinMode(pins[i], INPUT);  // external pull-up
    }
    esp_timer_create_args_t args = {};
    args.callback = onSample;
    args.name = "buttons";
    esp_timer_handle_t timer;
    return esp_timer_create(&args, &timer) == ESP_OK && esp_timer_start_periodic(timer, SAMPLE_US) == ESP_OK;
}

ot::PressEvent takePress(int index) {
    return index >= 0 && index < watched ? buttons[index].pending.exchange(ot::PressEvent::None) : ot::PressEvent::None;
}

}  // namespace app
