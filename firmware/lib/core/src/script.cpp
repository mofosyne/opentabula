#include "script.h"

#include <limits.h>
#include <math.h>
#include <string.h>

// The ESP32 toolchain's <limits.h> leaves these out in C++; luaconf.h needs them.
#ifndef LLONG_MAX
#define LLONG_MAX __LONG_LONG_MAX__
#define LLONG_MIN (-LLONG_MAX - 1LL)
#define ULLONG_MAX (LLONG_MAX * 2ULL + 1ULL)
#endif

extern "C" {
#include "lauxlib.h"
#include "lua.h"
#include "lualib.h"
}

// Lua errors longjmp through these functions, so the lua_CFunctions here must
// not keep objects with destructors alive across any call that can raise.

namespace ot {
namespace {

constexpr int HOOK_STEP = 1000;
constexpr int COORD_LIMIT = 4000;  // far off screen, small enough that loops stay short
constexpr size_t TEXT_LIMIT = 1024;

struct Run {
    Canvas* canvas;
    const Context* context;
    const Limits* limits;
    const Platform* platform;
    const char* source;
    size_t source_len;
    const char* name;
    size_t memory = 0;
    size_t peak_memory = 0;
    long instructions = 0;
    uint32_t started = 0;
    bool exhausted = false;
};

Run& runOf(lua_State* L) { return **static_cast<Run**>(lua_getextraspace(L)); }

// ---------------------------------------------------------------- limits

void* allocate(void* ud, void* ptr, size_t old_size, size_t new_size) {
    Run& run = *static_cast<Run*>(ud);
    if (!ptr) old_size = 0;  // Lua passes the object type here
    if (new_size == 0) {
        run.memory -= old_size;
        if (ptr) run.platform->reallocate(ptr, 0);
        return nullptr;
    }
    if (new_size > old_size && run.memory - old_size + new_size > run.limits->memory_bytes) return nullptr;
    void* out = run.platform->reallocate(ptr, new_size);
    if (out) {
        run.memory = run.memory - old_size + new_size;
        if (run.memory > run.peak_memory) run.peak_memory = run.memory;
    }
    return out;
}

void hook(lua_State* L, lua_Debug*);

// Once a limit is hit, fail on every following instruction so that pcall in
// the script cannot carry on.
int exhaust(lua_State* L, const char* what) {
    runOf(L).exhausted = true;
    lua_sethook(L, hook, LUA_MASKCOUNT, 1);
    return luaL_error(L, "%s limit exceeded", what);
}

void checkTime(lua_State* L) {
    Run& run = runOf(L);
    if (run.exhausted || run.platform->millis() - run.started > run.limits->milliseconds) exhaust(L, "time");
}

void hook(lua_State* L, lua_Debug*) {
    Run& run = runOf(L);
    run.instructions += HOOK_STEP;
    if (run.exhausted || run.instructions > run.limits->instructions) exhaust(L, "instruction");
    checkTime(L);
}

// ---------------------------------------------------------------- arguments

int toCoord(double v) {
    if (!(v > -COORD_LIMIT)) return -COORD_LIMIT;  // also catches NaN
    if (v > COORD_LIMIT) return COORD_LIMIT;
    return static_cast<int>(floor(v + 0.5));
}

int coord(lua_State* L, int arg) { return toCoord(luaL_checknumber(L, arg)); }

// Fields of an optional trailing options table.
int optionInt(lua_State* L, int opts, const char* key, int fallback) {
    if (lua_isnoneornil(L, opts)) return fallback;
    luaL_checktype(L, opts, LUA_TTABLE);
    if (lua_getfield(L, opts, key) != LUA_TNIL) {
        if (!lua_isnumber(L, -1)) return luaL_error(L, "option '%s' must be a number", key);
        fallback = toCoord(lua_tonumber(L, -1));
    }
    lua_pop(L, 1);
    return fallback;
}

bool optionBool(lua_State* L, int opts, const char* key) {
    if (lua_isnoneornil(L, opts)) return false;
    luaL_checktype(L, opts, LUA_TTABLE);
    lua_getfield(L, opts, key);
    const bool v = lua_toboolean(L, -1);
    lua_pop(L, 1);
    return v;
}

Color optionColor(lua_State* L, int opts) { return optionInt(L, opts, "color", BLACK) ? WHITE : BLACK; }

// The returned string stays valid: it is anchored by the options table.
const char* optionString(lua_State* L, int opts, const char* key, const char* fallback) {
    if (lua_isnoneornil(L, opts)) return fallback;
    luaL_checktype(L, opts, LUA_TTABLE);
    const int type = lua_getfield(L, opts, key);
    if (type != LUA_TNIL) {
        if (type != LUA_TSTRING) luaL_error(L, "option '%s' must be a string", key);
        fallback = lua_tostring(L, -1);
    }
    lua_pop(L, 1);
    return fallback;
}

const Font& fontNamed(lua_State* L, const char* name) {
    const Font* font = findFont(name);
    if (!font) luaL_error(L, "unknown font '%s'", name);
    return *font;
}

Canvas& canvasOf(lua_State* L) {
    checkTime(L);
    return *runOf(L).canvas;
}

// ---------------------------------------------------------------- draw API

int api_clear(lua_State* L) {
    canvasOf(L).clear(luaL_optinteger(L, 1, WHITE) ? WHITE : BLACK);
    return 0;
}

int api_rect(lua_State* L) {
    const int x = coord(L, 1), y = coord(L, 2), w = coord(L, 3), h = coord(L, 4);
    const Color c = optionColor(L, 5);
    if (optionBool(L, 5, "fill"))
        canvasOf(L).fillRect(x, y, w, h, c);
    else
        canvasOf(L).rect(x, y, w, h, c);
    return 0;
}

int api_line(lua_State* L) {
    const int x0 = coord(L, 1), y0 = coord(L, 2), x1 = coord(L, 3), y1 = coord(L, 4);
    const int width = optionInt(L, 5, "width", 1);
    canvasOf(L).line(x0, y0, x1, y1, width, optionColor(L, 5));
    return 0;
}

int api_circle(lua_State* L) {
    const int x = coord(L, 1), y = coord(L, 2), r = coord(L, 3);
    const Color c = optionColor(L, 4);
    if (optionBool(L, 4, "fill"))
        canvasOf(L).fillCircle(x, y, r, c);
    else
        canvasOf(L).circle(x, y, r, c);
    return 0;
}

int api_polygon(lua_State* L) {
    luaL_checktype(L, 1, LUA_TTABLE);
    const lua_Unsigned n = lua_rawlen(L, 1);
    luaL_argcheck(L, n >= 6 && n <= 64 && n % 2 == 0, 1, "need 3 to 32 x,y pairs");
    int xs[32], ys[32];
    for (unsigned i = 0; i < n; i++) {
        lua_rawgeti(L, 1, i + 1);
        luaL_argcheck(L, lua_isnumber(L, -1), 1, "points must be numbers");
        const int value = toCoord(lua_tonumber(L, -1));
        if (i % 2)  // not (i % 2 ? ys : xs)[i / 2]: GCC's bounds sanitizer miscompiles that
            ys[i / 2] = value;
        else
            xs[i / 2] = value;
        lua_pop(L, 1);
    }
    canvasOf(L).fillPolygon(xs, ys, static_cast<int>(n / 2), optionColor(L, 2));
    return 0;
}

int api_text(lua_State* L) {
    const int x = coord(L, 1), y = coord(L, 2);
    luaL_checkany(L, 3);
    lua_settop(L, 4);  // so the string pushed next cannot be taken for the options
    size_t len = 0;
    const char* str = luaL_tolstring(L, 3, &len);
    if (len > TEXT_LIMIT) len = TEXT_LIMIT;
    const Font& font = fontNamed(L, optionString(L, 4, "font", "sans24"));
    const char* align_name = optionString(L, 4, "align", "left");
    Align align = Align::Left;
    if (strcmp(align_name, "center") == 0)
        align = Align::Center;
    else if (strcmp(align_name, "right") == 0)
        align = Align::Right;
    else if (strcmp(align_name, "left") != 0)
        return luaL_error(L, "align must be left, center or right");
    const int max_w = optionInt(L, 4, "max_w", 0);
    const Color c = optionColor(L, 4);
    lua_pushinteger(L, canvasOf(L).text(font, x, y, str, len, c, align, max_w));
    return 1;
}

int api_text_width(lua_State* L) {
    size_t len = 0;
    const char* str = luaL_checklstring(L, 1, &len);
    if (len > TEXT_LIMIT) len = TEXT_LIMIT;
    const Font& font = fontNamed(L, luaL_optstring(L, 2, "sans24"));
    checkTime(L);
    lua_pushinteger(L, Canvas::textWidth(font, str, len));
    return 1;
}

void pushValue(lua_State* L, const Value& v) {
    luaL_checkstack(L, 4, "slot data too deep");
    switch (v.type) {
        case Value::Type::Nil: lua_pushnil(L); break;
        case Value::Type::Bool: lua_pushboolean(L, v.boolean); break;
        case Value::Type::Int: lua_pushinteger(L, v.integer); break;
        case Value::Type::Number: lua_pushnumber(L, v.number); break;
        case Value::Type::String: lua_pushlstring(L, v.string.data(), v.string.size()); break;
        case Value::Type::List:
        case Value::Type::Map:
            lua_createtable(L, 0, 0);
            for (size_t i = 0; i < v.items.size(); i++) {
                pushValue(L, v.items[i]);
                if (v.type == Value::Type::Map)
                    lua_setfield(L, -2, v.keys[i].c_str());
                else
                    lua_rawseti(L, -2, static_cast<lua_Integer>(i + 1));
            }
            break;
    }
}

// A fresh copy each call, so a script cannot change what others read.
int api_slot(lua_State* L) {
    const char* name = luaL_checkstring(L, 1);
    const Slots* slots = runOf(L).context->slots;
    if (slots) {
        for (size_t i = 0; i < slots->keys.size(); i++) {
            if (slots->keys[i] == name) {
                pushValue(L, slots->items[i]);
                return 1;
            }
        }
    }
    lua_pushnil(L);
    return 1;
}

int api_print(lua_State* L) {
    const int n = lua_gettop(L);
    luaL_Buffer buffer;
    luaL_buffinit(L, &buffer);
    for (int i = 1; i <= n; i++) {
        if (i > 1) luaL_addchar(&buffer, ' ');
        luaL_tolstring(L, i, nullptr);
        luaL_addvalue(&buffer);
    }
    luaL_pushresult(&buffer);
    runOf(L).platform->log(lua_tostring(L, -1));
    return 0;
}

// strftime with a checked format: unknown conversions are not portable.
int ctx_time(lua_State* L) {
    const char* format = luaL_optstring(L, 1, "%H:%M");
    for (const char* p = format; *p; p++) {
        if (*p != '%') continue;
        ++p;
        if (!*p || !strchr("aAbBdeHIjmMpSyY%", *p)) return luaL_error(L, "unsupported time format");
    }
    const time_t t = runOf(L).context->local_time;
    if (t == 0) {
        lua_pushnil(L);
        return 1;
    }
    struct tm parts;
    gmtime_r(&t, &parts);  // already shifted to local time
    char out[96];
    const size_t len = strftime(out, sizeof out, format, &parts);
    lua_pushlstring(L, out, len);
    return 1;
}

int ctx_battery(lua_State* L) {
    const Context& context = *runOf(L).context;
    if (context.battery_percent < 0) {
        lua_pushnil(L);
        return 1;
    }
    lua_pushinteger(L, context.battery_percent);
    lua_pushnumber(L, context.battery_volts);
    return 2;
}

struct Entry {
    const char* name;
    lua_CFunction function;
    const char* signature;
    const char* doc;
};

const Entry DRAW_API[] = {
    {"clear", api_clear, "clear([color])", "Fill the screen. Default WHITE."},
    {"rect", api_rect, "rect(x, y, w, h [, {fill=, color=}])", "Rectangle outline, or filled with fill=true."},
    {"line", api_line, "line(x1, y1, x2, y2 [, {width=, color=}])", "Straight line, width 1 to 32."},
    {"circle", api_circle, "circle(x, y, r [, {fill=, color=}])", "Circle outline, or filled with fill=true."},
    {"polygon", api_polygon, "polygon({x1,y1, x2,y2, ...} [, {color=}])", "Filled polygon, 3 to 32 points."},
    {"text", api_text, "text(x, y, value [, {font=, align=, max_w=, color=}])",
     "Text with y at the top of the line. align is left, center or right about x. max_w cuts with an "
     "ellipsis. Returns the width drawn."},
    {"text_width", api_text_width, "text_width(str [, font])", "Width of the text in pixels."},
    {"slot", api_slot, "slot(name)", "Data from a connector, or nil when there is none."},
    {"print", api_print, "print(...)", "Write to the device log."},
};

const Entry CTX_API[] = {
    {"time", ctx_time, "ctx.time([format])",
     "Local time with strftime codes aAbBdeHIjmMpSyY%. Default \"%H:%M\". nil if the clock is not set."},
    {"battery", ctx_battery, "ctx.battery()", "Returns percent, volts. nil if unknown."},
};

// setmetatable without __gc: finalisers run with the limits switched off.
int safeSetmetatable(lua_State* L) {
    if (lua_istable(L, 2)) {
        lua_pushliteral(L, "__gc");
        if (lua_rawget(L, 2) != LUA_TNIL) return luaL_error(L, "__gc is not allowed");
        lua_pop(L, 1);
    }
    const int n = lua_gettop(L);
    lua_pushvalue(L, lua_upvalueindex(1));
    lua_insert(L, 1);
    lua_call(L, n, 1);
    return 1;
}

void openSandbox(lua_State* L) {
    const luaL_Reg libs[] = {{LUA_GNAME, luaopen_base},
                             {LUA_TABLIBNAME, luaopen_table},
                             {LUA_STRLIBNAME, luaopen_string},
                             {LUA_MATHLIBNAME, luaopen_math},
                             {LUA_UTF8LIBNAME, luaopen_utf8}};
    for (const luaL_Reg& lib : libs) {
        luaL_requiref(L, lib.name, lib.func, 1);
        lua_pop(L, 1);
    }
    for (const char* name : {"dofile", "loadfile", "load", "collectgarbage", "warn"}) {
        lua_pushnil(L);
        lua_setglobal(L, name);
    }
    lua_getglobal(L, "setmetatable");
    lua_pushcclosure(L, safeSetmetatable, 1);
    lua_setglobal(L, "setmetatable");

    for (const Entry& e : DRAW_API) lua_register(L, e.name, e.function);
    const struct { const char* name; int value; } constants[] = {
        {"WIDTH", WIDTH}, {"HEIGHT", HEIGHT}, {"BLACK", BLACK}, {"WHITE", WHITE}};
    for (const auto& c : constants) {
        lua_pushinteger(L, c.value);
        lua_setglobal(L, c.name);
    }
}

// Everything that can raise runs in here, under lua_pcall.
int protectedRun(lua_State* L) {
    Run& run = runOf(L);
    openSandbox(L);
    lua_sethook(L, hook, LUA_MASKCOUNT, HOOK_STEP);
    if (luaL_loadbufferx(L, run.source, run.source_len, run.name, "t") != LUA_OK) return lua_error(L);
    lua_call(L, 0, 0);
    if (lua_getglobal(L, "render") != LUA_TFUNCTION) return luaL_error(L, "script has no render(ctx) function");
    lua_createtable(L, 0, 2);
    for (const Entry& e : CTX_API) {
        lua_pushcfunction(L, e.function);
        lua_setfield(L, -2, e.name);
    }
    lua_call(L, 1, 0);
    return 0;
}

}  // namespace

Result runScript(const char* source, size_t len, const char* name, Canvas& canvas, const Context& context,
                 const Limits& limits, const Platform& platform) {
    Result result;
    Run run{&canvas, &context, &limits, &platform, source, len, name};
    run.started = platform.millis();

    lua_State* L = lua_newstate(allocate, &run);
    if (!L) {
        result.error = "not enough memory to start Lua";
        return result;
    }
    *static_cast<Run**>(lua_getextraspace(L)) = &run;
    canvas.clear(WHITE);
    lua_pushcfunction(L, protectedRun);
    result.ok = lua_pcall(L, 0, 0, 0) == LUA_OK;
    if (!result.ok) {
        const char* message = lua_tostring(L, -1);
        result.error = message ? message : "error without a message";
    } else if (run.exhausted) {  // the script swallowed the limit error
        result.ok = false;
        result.error = "limit exceeded";
    }
    lua_sethook(L, nullptr, 0, 0);
    lua_close(L);
    result.peak_memory = run.peak_memory;
    result.milliseconds = platform.millis() - run.started;
    return result;
}

std::string apiMarkdown() {
    std::string out =
        "# Draw API\n\nGenerated from the registration table in `script.cpp`.\n\n"
        "A script defines `render(ctx)`. The screen is WIDTH x HEIGHT (800 x 480), colours are BLACK and "
        "WHITE, and (0, 0) is the top left.\n\n| Call | What it does |\n|---|---|\n";
    for (const Entry& e : DRAW_API) out += std::string("| `") + e.signature + "` | " + e.doc + " |\n";
    for (const Entry& e : CTX_API) out += std::string("| `") + e.signature + "` | " + e.doc + " |\n";
    out += "\nFonts: ";
    for (int i = 0; i < FONT_COUNT; i++) out += std::string(i ? ", " : "") + "`" + FONTS[i].name + "`";
    out += " (`digits128` has only digits and `% - . : ? \xC2\xB0`).\n";
    out +=
        "\nAvailable Lua libraries: base (without dofile, loadfile, load), table, string, math, utf8.\n";
    return out;
}

}  // namespace ot
