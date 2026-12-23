// The same script run natively, to compare speed on the same chip.
#include <esp_heap_caps.h>
#include <esp_timer.h>
#include <string.h>

#include <string>

#include "../../guest/json_value.h"
#include "script.h"

namespace {
void* reallocate(void* ptr, size_t size) {
    if (size == 0) {
        heap_caps_free(ptr);
        return nullptr;
    }
    return heap_caps_realloc(ptr, size, MALLOC_CAP_SPIRAM);
}
uint32_t millis() { return static_cast<uint32_t>(esp_timer_get_time() / 1000); }
void logLine(const char*) {}
}  // namespace

extern "C" int trial_native_draw(uint8_t* frame, const char* script, int script_len, const char* weather,
                                 int weather_len, long long local_time, int percent, int millivolts) {
    ot::Slots slots = ot::Value::map();
    slots.set("weather", trial::fromJson(std::string(weather, weather_len)));
    ot::Context context;
    context.slots = &slots;
    context.local_time = local_time;
    context.battery_percent = percent;
    context.battery_volts = millivolts / 1000.0f;
    ot::Canvas canvas(frame);
    const ot::Platform platform{reallocate, millis, logLine};
    return ot::runScript(script, script_len, "=script", canvas, context, ot::Limits{}, platform).ok ? 0 : 1;
}
