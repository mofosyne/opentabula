// The Lua engine as a WebAssembly module: the firmware's own script host
// (script.cpp), with drawing and data passed to the host through imports.
#include <string.h>

#include <string>

#include "font.h"
#include "json_value.h"
#include "script.h"

#define HOST(name) extern "C" __attribute__((import_module("ot"), import_name(#name)))

HOST(clear) void host_clear(int color);
HOST(rect) void host_rect(int x, int y, int w, int h, int color, int fill);
HOST(line) void host_line(int x0, int y0, int x1, int y1, int width, int color);
HOST(circle) void host_circle(int x, int y, int r, int color, int fill);
HOST(polygon) void host_polygon(const int* points, int bytes, int color);
HOST(text) int host_text(int x, int y, const char* s, int len, int font, int align, int max_w, int color);
HOST(text_width) int host_text_width(const char* s, int len, int font);
HOST(file) int host_file(const char* name, int name_len, char* buf, int cap);
HOST(slot) int host_slot(const char* name, int name_len, char* buf, int cap);
HOST(log) void host_log(const char* s, int len);
HOST(local_time) long long host_local_time();
HOST(battery_percent) int host_battery_percent();
HOST(battery_mv) int host_battery_mv();

extern "C" void __wasm_call_ctors(void);

// The draw calls only need each font's name here: the host holds the glyphs.
namespace ot {

const Font FONTS[] = {{"sans18", nullptr, 0, nullptr, 0}, {"sans24", nullptr, 0, nullptr, 0},
                      {"bold24", nullptr, 0, nullptr, 0}, {"bold32", nullptr, 0, nullptr, 0},
                      {"bold48", nullptr, 0, nullptr, 0}, {"digits128", nullptr, 0, nullptr, 0}};
const int FONT_COUNT = 6;

const Font* findFont(const char* name) {
    for (const Font& f : FONTS)
        if (strcmp(f.name, name) == 0) return &f;
    return nullptr;
}

void Canvas::clear(Color c) { host_clear(c); }
void Canvas::fillRect(int x, int y, int w, int h, Color c) { host_rect(x, y, w, h, c, 1); }
void Canvas::rect(int x, int y, int w, int h, Color c) { host_rect(x, y, w, h, c, 0); }
void Canvas::line(int x0, int y0, int x1, int y1, int width, Color c) { host_line(x0, y0, x1, y1, width, c); }
void Canvas::fillCircle(int cx, int cy, int r, Color c) { host_circle(cx, cy, r, c, 1); }
void Canvas::circle(int cx, int cy, int r, Color c) { host_circle(cx, cy, r, c, 0); }
void Canvas::fillPolygon(const int* xs, const int* ys, int n, Color c) {
    int points[64];
    if (n < 0 || n > 32) return;
    for (int i = 0; i < n; i++) points[2 * i] = xs[i], points[2 * i + 1] = ys[i];
    host_polygon(points, 2 * n * sizeof(int), c);
}
int Canvas::textWidth(const Font& font, const char* str, size_t len) {
    return host_text_width(str, len, &font - FONTS);
}
int Canvas::text(const Font& font, int x, int y, const char* str, size_t len, Color c, Align align, int max_width) {
    return host_text(x, y, str, len, &font - FONTS, static_cast<int>(align), max_width, c);
}

}  // namespace ot

namespace {

using Reader = int (*)(const char*, int, char*, int);

bool fetch(Reader reader, const char* name, std::string& out) {
    const int len = reader(name, strlen(name), nullptr, 0);
    if (len < 0) return false;
    out.resize(len);
    return reader(name, strlen(name), out.empty() ? nullptr : &out[0], len) == len;
}

void* reallocate(void* ptr, size_t size) {
    if (size) return realloc(ptr, size);
    free(ptr);
    return nullptr;
}
// The host limits time and instructions, so the engine's own clock stands still.
uint32_t millis() { return 0; }
void logLine(const char* line) { host_log(line, strlen(line)); }

}  // namespace

extern "C" __attribute__((export_name("ot_draw"))) int ot_draw() {
    __wasm_call_ctors();
    std::string script, json;
    if (!fetch(host_file, "main.lua", script)) return 2;
    ot::Slots slots = ot::Value::map();
    for (const char* name : {"weather", "cal"})
        if (fetch(host_slot, name, json)) slots.set(name, trial::fromJson(json));

    ot::Context context;
    context.slots = &slots;
    context.local_time = host_local_time();
    context.battery_percent = host_battery_percent();
    context.battery_volts = host_battery_mv() / 1000.0f;
    ot::Limits limits;
    limits.memory_bytes = 64 * 1024 * 1024;  // the module's memory limit applies first
    limits.instructions = 0x7FFFFFFF;        // the runtime meters instructions
    ot::Canvas canvas(nullptr);
    const ot::Platform platform{reallocate, millis, logLine};
    const ot::Result result =
        ot::runScript(script.data(), script.size(), "=script", canvas, context, limits, platform);
    if (result.ok) return 0;
    const std::string message = "error: " + result.error;
    host_log(message.data(), message.size());
    return 1;
}
