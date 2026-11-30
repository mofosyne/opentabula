// Runs a Lua layout script: render(ctx) draws one frame through the draw API.
// Rendering is pure: the same script, slots and context give the same frame.
#pragma once

#include <stddef.h>
#include <stdint.h>
#include <time.h>

#include <string>

#include "canvas.h"
#include "slots.h"

namespace ot {

struct Context {
    const Slots* slots = nullptr;
    time_t local_time = 0;  // seconds since 1970 in local time; 0 = clock not set
    float battery_volts = 0;
    int battery_percent = -1;  // -1 = unknown
};

struct Limits {
    size_t memory_bytes = 1024 * 1024;
    long instructions = 5000000;
    uint32_t milliseconds = 3000;
};

// What the script host needs from the machine it runs on.
struct Platform {
    void* (*reallocate)(void* ptr, size_t size);  // size 0 frees
    uint32_t (*millis)();
    void (*log)(const char* line);
};

struct Result {
    bool ok = false;
    std::string error;
    size_t peak_memory = 0;
    uint32_t milliseconds = 0;
};

Result runScript(const char* source, size_t len, const char* name, Canvas& canvas, const Context& context,
                 const Limits& limits, const Platform& platform);

// The draw API reference, generated from the table that registers it.
std::string apiMarkdown();

}  // namespace ot
