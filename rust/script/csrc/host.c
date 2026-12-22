/* Runs a Lua layout script: render(ctx) draws one frame through the draw API.
 * A C port of firmware/lib/core/src/script.cpp.
 *
 * Lua raises errors with longjmp. Everything that can raise stays in C: the
 * host's callbacks (ot_*, implemented in Rust) never raise and never call Lua,
 * so no Rust frame is ever jumped over. */
#include "host.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "lauxlib.h"
#include "lua.h"
#include "lualib.h"

/* Implemented by the host (Rust). */
void *ot_realloc(void *ctx, void *ptr, size_t size); /* size 0 frees */
uint32_t ot_millis(void *ctx);
void ot_log(void *ctx, const char *s, size_t len);
void ot_draw_clear(void *ctx, int color);
void ot_draw_rect(void *ctx, int x, int y, int w, int h, int color, int fill);
void ot_draw_line(void *ctx, int x0, int y0, int x1, int y1, int width, int color);
void ot_draw_circle(void *ctx, int x, int y, int r, int color, int fill);
void ot_draw_polygon(void *ctx, const int *xs, const int *ys, int n, int color);
/* Width drawn, or -1 for an unknown font. */
int ot_draw_text(void *ctx, int x, int y, const char *s, size_t len, const char *font, int align, int max_w,
                 int color);
int ot_text_width(void *ctx, const char *s, size_t len, const char *font);
/* The slot's value in the encoding read by push_value; 0 if found. */
int ot_slot(void *ctx, const char *name, const unsigned char **data, size_t *len);
/* The script read the time of day (hours or minutes), not just the date. */
void ot_read_clock(void *ctx);
/* A library's Lua source for require(name); 0 if found. Valid until the next call. */
int ot_library(void *ctx, const char *name, const char **source, size_t *len);
/* For the time and text modules; each returns 0 on success and never raises. */
int ot_date_parse(const char *s, size_t len, int64_t *days);          /* "YYYY-MM-DD" */
int ot_date_time_parse(const char *s, size_t len, int64_t *seconds);  /* with "THH:MM[:SS]" */
int ot_date_format(int64_t days, char out[11]);                        /* "YYYY-MM-DD" and NUL */
/* Lines in the encoding read by push_value, or the shortened string as raw
 * bytes; valid until the next call. Nonzero for an unknown font. */
int ot_text_wrap(void *ctx, const char *s, size_t len, const char *font, int max_w, int max_lines,
                 const unsigned char **data, size_t *data_len);
int ot_text_shorten(void *ctx, const char *s, size_t len, const char *font, int max_w, const unsigned char **data,
                    size_t *data_len);
int ot_font_height(const char *font); /* -1 for an unknown font */
/* A QR code of the bytes at level 'L', 'M', 'Q' or 'H': *size modules a side,
 * row by row, one byte (0 or 1) each; valid until the next call. Nonzero if
 * the text does not fit. */
int ot_qr_encode(void *ctx, const char *s, size_t len, char level, const unsigned char **modules, int *size);
/* xml/1. ot_xml_valid: 0 if the text is UTF-8 (checked once, when the iterator is made).
 * ot_xml_next reads the next event, moving pos and depth (the open tags) on and keeping
 * the name of a tag that closed itself in `pending` (64 characters and a NUL); 0 for an
 * event (a list: kind, value, attributes, in the encoding read by push_value), 1 at the
 * end, 2 for an error with a sentence in err. */
int ot_xml_valid(const char *s, size_t len);
int ot_xml_next(void *ctx, const char *s, size_t len, size_t *pos, size_t *depth, char pending[65],
                const unsigned char **data, size_t *data_len, char err[128]);
/* ical/1. ot_ical_parse: a whole iCalendar text read in the device's time zone, as the
 * calendar slot is, as a value in the encoding read by push_value; nonzero with a sentence in
 * err (the clock is not set, not one whole calendar). Valid until the next call. */
int ot_ical_parse(void *ctx, const char *s, size_t len, int days, const unsigned char **data, size_t *data_len,
                  char err[128]);
/* Request runs: the request as a value in the encoding read by push_value (0 if given),
 * and the answer the script returned, as JSON text. */
int ot_request(void *ctx, const unsigned char **data, size_t *len);
void ot_response(void *ctx, const char *json, size_t len);
/* Fetch runs only: the source's own data set, and HTTP GET. Each returns 0 on
 * success. ot_data_get: -1 when there is no such value. ot_data_set takes the value
 * as JSON ("null" removes it); nonzero with a message in err. ot_http_get: 1 for a
 * failed request (the script gets nil and the message), 2 for one the host refuses
 * (an error in the script); err holds a sentence either way. The body and the
 * encoded values stay valid until the next call. */
int ot_data_get(void *ctx, const char *name, const unsigned char **data, size_t *len);
int ot_data_set(void *ctx, const char *name, const char *json, size_t len, char err[128]);
int ot_data_keys(void *ctx, const unsigned char **data, size_t *len);
int ot_http_get(void *ctx, const char *url, size_t url_len, const char *headers_json, size_t headers_len,
                int *status, const unsigned char **body, size_t *body_len, const unsigned char **response_headers,
                size_t *response_headers_len, char err[128]);
/* The widget's settings (a map) in the encoding read by push_value; 0 if given. */
int ot_settings(void *ctx, const unsigned char **data, size_t *len);
/* JSON text to a value in the encoding read by push_value; nonzero if not JSON. */
int ot_json_decode(void *ctx, const char *s, size_t len, const unsigned char **data, size_t *data_len);

enum {
    URL_LIMIT = 2048,
    HEADERS_LIMIT = 2048,
    HOOK_STEP = 1000,
    COORD_LIMIT = 4000,
    TEXT_LIMIT = 1024,
    WRAP_LIMIT = 4096,
    JSON_LIMIT = 256 * 1024,
    XML_LIMIT = 512 * 1024,
    ICAL_LIMIT = 512 * 1024,
    JSON_DEPTH = 32,
    LIBRARY_NAME_LIMIT = 32,
    BLACK = 0,
    WHITE = 1,
    LIGHT = 2, /* grey, docs/grey.md: white where the device has no grey */
    DARK = 3   /* and black there */
};

/* A colour as given: one of the four, else white for any other non-zero, as before grey. */
static int to_color(int v) { return v == BLACK || v == LIGHT || v == DARK ? v : WHITE; }

#define LIBRARIES_KEY "opentabula.libraries"


typedef struct {
    void *ctx;
    const ot_script_context *context;
    const ot_script_limits *limits;
    const char *source;
    size_t source_len;
    const char *name;
    int libraries; /* whether require() is offered */
    int mode;      /* OT_RUN_DRAW, OT_RUN_FETCH or OT_RUN_REQUEST */
    size_t memory, peak_memory;
    long instructions;
    uint32_t started;
    int exhausted;
} run_t;

static run_t *run_of(lua_State *L) { return *(run_t **)lua_getextraspace(L); }

/* ------------------------------------------------------------ limits */

static void *allocate(void *ud, void *ptr, size_t old_size, size_t new_size) {
    run_t *run = ud;
    if (!ptr) old_size = 0; /* Lua passes the object type here */
    if (new_size == 0) {
        run->memory -= old_size;
        if (ptr) ot_realloc(run->ctx, ptr, 0);
        return NULL;
    }
    if (new_size > old_size && run->memory - old_size + new_size > run->limits->memory_bytes) return NULL;
    void *out = ot_realloc(run->ctx, ptr, new_size);
    if (out) {
        run->memory = run->memory - old_size + new_size;
        if (run->memory > run->peak_memory) run->peak_memory = run->memory;
    }
    return out;
}

static void hook(lua_State *L, lua_Debug *ar);

/* Once a limit is hit, fail on every following instruction so that pcall in
 * the script cannot carry on. */
static int exhaust(lua_State *L, const char *what) {
    run_of(L)->exhausted = 1;
    lua_sethook(L, hook, LUA_MASKCOUNT, 1);
    return luaL_error(L, "%s limit exceeded", what);
}

static void check_time(lua_State *L) {
    run_t *run = run_of(L);
    if (run->exhausted || ot_millis(run->ctx) - run->started > run->limits->milliseconds) exhaust(L, "time");
}

static void hook(lua_State *L, lua_Debug *ar) {
    (void)ar;
    run_t *run = run_of(L);
    run->instructions += HOOK_STEP;
    if (run->exhausted || run->instructions > run->limits->instructions) exhaust(L, "instruction");
    check_time(L);
}

/* ------------------------------------------------------------ arguments */

static int to_coord(double v) {
    if (!(v > -COORD_LIMIT)) return -COORD_LIMIT; /* also catches NaN */
    if (v > COORD_LIMIT) return COORD_LIMIT;
    return (int)floor(v + 0.5);
}

static int coord(lua_State *L, int arg) { return to_coord(luaL_checknumber(L, arg)); }

/* Fields of an optional trailing options table. */
static int option_int(lua_State *L, int opts, const char *key, int fallback) {
    if (lua_isnoneornil(L, opts)) return fallback;
    luaL_checktype(L, opts, LUA_TTABLE);
    if (lua_getfield(L, opts, key) != LUA_TNIL) {
        if (!lua_isnumber(L, -1)) return luaL_error(L, "option '%s' must be a number", key);
        fallback = to_coord(lua_tonumber(L, -1));
    }
    lua_pop(L, 1);
    return fallback;
}

static int option_bool(lua_State *L, int opts, const char *key) {
    if (lua_isnoneornil(L, opts)) return 0;
    luaL_checktype(L, opts, LUA_TTABLE);
    lua_getfield(L, opts, key);
    int v = lua_toboolean(L, -1);
    lua_pop(L, 1);
    return v;
}

static int option_color(lua_State *L, int opts) { return to_color(option_int(L, opts, "color", BLACK)); }

/* The returned string stays valid: it is anchored by the options table. */
static const char *option_string(lua_State *L, int opts, const char *key, const char *fallback) {
    if (lua_isnoneornil(L, opts)) return fallback;
    luaL_checktype(L, opts, LUA_TTABLE);
    int type = lua_getfield(L, opts, key);
    if (type != LUA_TNIL) {
        if (type != LUA_TSTRING) luaL_error(L, "option '%s' must be a string", key);
        fallback = lua_tostring(L, -1);
    }
    lua_pop(L, 1);
    return fallback;
}

static void *ctx_of(lua_State *L) {
    check_time(L);
    return run_of(L)->ctx;
}

/* ------------------------------------------------------------ draw API */

static int api_clear(lua_State *L) {
    int c = to_color((int)luaL_optinteger(L, 1, WHITE));
    ot_draw_clear(ctx_of(L), c);
    return 0;
}

static int api_rect(lua_State *L) {
    int x = coord(L, 1), y = coord(L, 2), w = coord(L, 3), h = coord(L, 4);
    int c = option_color(L, 5);
    int fill = option_bool(L, 5, "fill");
    ot_draw_rect(ctx_of(L), x, y, w, h, c, fill);
    return 0;
}

static int api_line(lua_State *L) {
    int x0 = coord(L, 1), y0 = coord(L, 2), x1 = coord(L, 3), y1 = coord(L, 4);
    int width = option_int(L, 5, "width", 1);
    int c = option_color(L, 5);
    ot_draw_line(ctx_of(L), x0, y0, x1, y1, width, c);
    return 0;
}

static int api_circle(lua_State *L) {
    int x = coord(L, 1), y = coord(L, 2), r = coord(L, 3);
    int c = option_color(L, 4);
    int fill = option_bool(L, 4, "fill");
    ot_draw_circle(ctx_of(L), x, y, r, c, fill);
    return 0;
}

static int api_polygon(lua_State *L) {
    luaL_checktype(L, 1, LUA_TTABLE);
    lua_Unsigned n = lua_rawlen(L, 1);
    luaL_argcheck(L, n >= 6 && n <= 64 && n % 2 == 0, 1, "need 3 to 32 x,y pairs");
    int xs[32], ys[32];
    for (unsigned i = 0; i < n; i++) {
        lua_rawgeti(L, 1, i + 1);
        luaL_argcheck(L, lua_isnumber(L, -1), 1, "points must be numbers");
        int value = to_coord(lua_tonumber(L, -1));
        if (i % 2) ys[i / 2] = value; else xs[i / 2] = value;
        lua_pop(L, 1);
    }
    int c = option_color(L, 2);
    ot_draw_polygon(ctx_of(L), xs, ys, (int)(n / 2), c);
    return 0;
}

static int api_text(lua_State *L) {
    int x = coord(L, 1), y = coord(L, 2);
    luaL_checkany(L, 3);
    lua_settop(L, 4); /* so the string pushed next cannot be taken for the options */
    size_t len = 0;
    const char *str = luaL_tolstring(L, 3, &len);
    if (len > TEXT_LIMIT) len = TEXT_LIMIT;
    const char *font = option_string(L, 4, "font", "sans24");
    const char *align_name = option_string(L, 4, "align", "left");
    int align = 0;
    if (strcmp(align_name, "center") == 0) align = 1;
    else if (strcmp(align_name, "right") == 0) align = 2;
    else if (strcmp(align_name, "left") != 0) return luaL_error(L, "align must be left, center or right");
    int max_w = option_int(L, 4, "max_w", 0);
    int c = option_color(L, 4);
    int width = ot_draw_text(ctx_of(L), x, y, str, len, font, align, max_w, c);
    if (width < 0) return luaL_error(L, "unknown font '%s'", font);
    lua_pushinteger(L, width);
    return 1;
}

static int api_text_width(lua_State *L) {
    size_t len = 0;
    const char *str = luaL_checklstring(L, 1, &len);
    if (len > TEXT_LIMIT) len = TEXT_LIMIT;
    const char *font = luaL_optstring(L, 2, "sans24");
    int width = ot_text_width(ctx_of(L), str, len, font);
    if (width < 0) return luaL_error(L, "unknown font '%s'", font);
    lua_pushinteger(L, width);
    return 1;
}

/* Slot values arrive encoded by the host:
 * 0 nil, 1 false, 2 true, 3 int (8 bytes LE), 4 number (8 bytes LE),
 * 5 string (4-byte LE length, bytes), 6 list (4-byte count, items),
 * 7 map (4-byte count, then string key and value pairs). */
typedef struct {
    const unsigned char *p, *end;
} reader_t;

static uint64_t read_le(lua_State *L, reader_t *r, int bytes) {
    if (r->end - r->p < bytes) luaL_error(L, "slot data damaged");
    uint64_t v = 0;
    for (int i = 0; i < bytes; i++) v |= (uint64_t)r->p[i] << (8 * i);
    r->p += bytes;
    return v;
}

static void push_string(lua_State *L, reader_t *r) {
    size_t len = (size_t)read_le(L, r, 4);
    if ((size_t)(r->end - r->p) < len) luaL_error(L, "slot data damaged");
    lua_pushlstring(L, (const char *)r->p, len);
    r->p += len;
}

static void push_value(lua_State *L, reader_t *r) {
    luaL_checkstack(L, 4, "slot data too deep");
    int tag = (int)read_le(L, r, 1);
    switch (tag) {
    case 0: lua_pushnil(L); break;
    case 1: lua_pushboolean(L, 0); break;
    case 2: lua_pushboolean(L, 1); break;
    case 3: lua_pushinteger(L, (lua_Integer)(int64_t)read_le(L, r, 8)); break;
    case 4: {
        uint64_t bits = read_le(L, r, 8);
        double d;
        memcpy(&d, &bits, sizeof d);
        lua_pushnumber(L, d);
        break;
    }
    case 5: push_string(L, r); break;
    case 6: {
        uint32_t n = (uint32_t)read_le(L, r, 4);
        lua_createtable(L, 0, 0);
        for (uint32_t i = 0; i < n; i++) {
            push_value(L, r);
            lua_rawseti(L, -2, (lua_Integer)i + 1);
        }
        break;
    }
    case 7: {
        uint32_t n = (uint32_t)read_le(L, r, 4);
        lua_createtable(L, 0, 0);
        for (uint32_t i = 0; i < n; i++) {
            push_string(L, r);
            push_value(L, r);
            lua_rawset(L, -3);
        }
        break;
    }
    default: luaL_error(L, "slot data damaged");
    }
}

/* A fresh copy each call, so a script cannot change what others read. */
static int api_slot(lua_State *L) {
    const char *name = luaL_checkstring(L, 1);
    const unsigned char *data;
    size_t len;
    if (ot_slot(ctx_of(L), name, &data, &len) != 0) {
        lua_pushnil(L);
        return 1;
    }
    reader_t r = {data, data + len};
    push_value(L, &r);
    return 1;
}

/* A printed line, cut with "..." once it is full. */
typedef struct {
    char text[1024];
    size_t len;
} line_t;

static void line_add(line_t *line, const char *s, size_t n) {
    size_t room = sizeof line->text - 4 - line->len; /* room for "..." and the end */
    if (line->len > sizeof line->text - 4) return;
    if (n > room) {
        memcpy(line->text + line->len, s, room);
        line->len += room;
        memcpy(line->text + line->len, "...", 3);
        line->len = sizeof line->text - 1; /* full: nothing more is added */
        return;
    }
    memcpy(line->text + line->len, s, n);
    line->len += n;
}

static void line_str(line_t *line, const char *s) { line_add(line, s, strlen(s)); }

static int plain_name(const char *s, size_t n) {
    if (n == 0 || !(s[0] == '_' || ((s[0] | 32) >= 'a' && (s[0] | 32) <= 'z'))) return 0;
    for (size_t i = 1; i < n; i++)
        if (!(s[i] == '_' || (s[i] >= '0' && s[i] <= '9') || ((s[i] | 32) >= 'a' && (s[i] | 32) <= 'z'))) return 0;
    return 1;
}

/* A value as print shows it: tables as {1, 2, name = "x", sub = {...}}, three levels deep, at
 * most 40 entries each. Reads tables raw and converts nothing in place, so lua_next is safe. */
static void line_value(lua_State *L, line_t *line, int index, int depth) {
    char num[40];
    switch (lua_type(L, index)) {
    case LUA_TNUMBER:
        if (lua_isinteger(L, index)) snprintf(num, sizeof num, "%lld", (long long)lua_tointeger(L, index));
        else snprintf(num, sizeof num, "%.14g", lua_tonumber(L, index));
        line_str(line, num);
        return;
    case LUA_TSTRING: {
        size_t n;
        const char *s = lua_tolstring(L, index, &n);
        if (depth > 0) line_add(line, "\"", 1);
        line_add(line, s, n);
        if (depth > 0) line_add(line, "\"", 1);
        return;
    }
    case LUA_TTABLE: break;
    default:
        if (lua_type(L, index) == LUA_TBOOLEAN) line_str(line, lua_toboolean(L, index) ? "true" : "false");
        else if (lua_isnil(L, index)) line_str(line, "nil");
        else line_str(line, luaL_typename(L, index));
        return;
    }
    if (luaL_getmetafield(L, index, "__tostring") != LUA_TNIL) {
        lua_pop(L, 1);
        size_t n;
        const char *s = luaL_tolstring(L, index, &n);
        line_add(line, s, n);
        lua_pop(L, 1);
        return;
    }
    if (depth >= 3) {
        line_str(line, "{...}");
        return;
    }
    luaL_checkstack(L, 4, "print: too deep");
    index = lua_absindex(L, index);
    lua_Integer n = (lua_Integer)lua_rawlen(L, index);
    int shown = 0;
    line_str(line, "{");
    for (lua_Integer i = 1; i <= n && shown < 40; i++, shown++) {
        if (shown) line_str(line, ", ");
        lua_rawgeti(L, index, i);
        line_value(L, line, -1, depth + 1);
        lua_pop(L, 1);
    }
    if (n > shown) {
        line_str(line, ", ...}");
        return;
    }
    lua_pushnil(L);
    while (lua_next(L, index)) {
        int listed = lua_isinteger(L, -2) && lua_tointeger(L, -2) >= 1 && lua_tointeger(L, -2) <= n;
        if (!listed) {
            if (shown >= 40) {
                lua_pop(L, 2);
                line_str(line, ", ...");
                break;
            }
            if (shown++) line_str(line, ", ");
            size_t len;
            const char *key = lua_type(L, -2) == LUA_TSTRING ? lua_tolstring(L, -2, &len) : NULL;
            if (key && plain_name(key, len)) line_add(line, key, len);
            else {
                line_str(line, "[");
                line_value(L, line, -2, depth + 1);
                line_str(line, "]");
            }
            line_str(line, " = ");
            line_value(L, line, -1, depth + 1);
        }
        lua_pop(L, 1);
    }
    line_str(line, "}");
}

static int api_print(lua_State *L) {
    int n = lua_gettop(L);
    line_t line = {.len = 0};
    for (int i = 1; i <= n; i++) {
        if (i > 1) line_str(&line, " ");
        if (lua_type(L, i) == LUA_TTABLE) line_value(L, &line, i, 0);
        else {
            size_t len;
            const char *s = luaL_tolstring(L, i, &len);
            line_add(&line, s, len);
            lua_pop(L, 1);
        }
    }
    ot_log(ctx_of(L), line.text, line.len);
    return 0;
}

/* strftime of local seconds with a checked format: unknown conversions are not
 * portable. Pushes the text. */
static int push_time(lua_State *L, time_t t, const char *format) {
    for (const char *p = format; *p; p++) {
        if (*p != '%') continue;
        ++p;
        if (!*p || !strchr("aAbBdeHIjmMpSyY%", *p)) return luaL_error(L, "unsupported time format");
    }
    struct tm parts;
    if (!gmtime_r(&t, &parts)) return luaL_error(L, "time out of range"); /* already local time */
    char out[96];
    size_t len = strftime(out, sizeof out, format, &parts);
    lua_pushlstring(L, out, len);
    return 1;
}

static int ctx_time(lua_State *L) {
    const char *format = luaL_optstring(L, 1, "%H:%M");
    for (const char *p = format; *p; p++) {
        if (*p == '%' && p[1] && strchr("HIMpS", p[1])) {
            ot_read_clock(ctx_of(L));
            break;
        }
        if (*p == '%' && p[1]) p++;
    }
    time_t t = (time_t)run_of(L)->context->local_time;
    if (t == 0) {
        lua_pushnil(L);
        return 1;
    }
    return push_time(L, t, format);
}

static int ctx_battery(lua_State *L) {
    const ot_script_context *context = run_of(L)->context;
    if (context->battery_percent < 0) {
        lua_pushnil(L);
        return 1;
    }
    lua_pushinteger(L, context->battery_percent);
    lua_pushnumber(L, context->battery_volts);
    return 2;
}

/* ------------------------------------------------------------ modules */

/* time/1: dates as "YYYY-MM-DD" text, times as seconds since 1970 in local
 * time. Text that is not a date gives nil, so data with a bad date does not
 * stop a widget; a wrong type is an error. */

static const char *const WEEKDAYS[7][2] = {{"Sun", "Sunday"},   {"Mon", "Monday"}, {"Tue", "Tuesday"},
                                           {"Wed", "Wednesday"}, {"Thu", "Thursday"}, {"Fri", "Friday"},
                                           {"Sat", "Saturday"}};

static int date_arg(lua_State *L, int arg, int64_t *days) {
    size_t len;
    const char *s = luaL_checklstring(L, arg, &len);
    return ot_date_parse(s, len, days) == 0;
}

static int push_date(lua_State *L, int64_t days) {
    char out[11];
    if (ot_date_format(days, out) != 0) lua_pushnil(L);
    else lua_pushstring(L, out);
    return 1;
}

static int64_t floor_div(int64_t a, int64_t b) { return a / b - (a % b != 0 && (a < 0) != (b < 0)); }

static int time_now(lua_State *L) {
    int64_t t = run_of(L)->context->local_time;
    if (t == 0) lua_pushnil(L);
    else lua_pushinteger(L, t);
    return 1;
}

static int time_today(lua_State *L) {
    int64_t t = run_of(L)->context->local_time;
    if (t == 0) {
        lua_pushnil(L);
        return 1;
    }
    return push_date(L, floor_div(t, 86400));
}

static int time_date(lua_State *L) { return push_date(L, floor_div(luaL_checkinteger(L, 1), 86400)); }

static int time_parse(lua_State *L) {
    size_t len;
    const char *s = luaL_checklstring(L, 1, &len);
    int64_t seconds;
    if (ot_date_time_parse(s, len, &seconds) != 0) lua_pushnil(L);
    else lua_pushinteger(L, seconds);
    return 1;
}

static int time_weekday(lua_State *L) {
    int64_t days;
    int ok = date_arg(L, 1, &days);
    const char *form = luaL_optstring(L, 2, "short");
    int long_form = strcmp(form, "long") == 0;
    if (!long_form && strcmp(form, "short") != 0) return luaL_argerror(L, 2, "use \"short\" or \"long\"");
    if (!ok) {
        lua_pushnil(L);
        return 1;
    }
    lua_pushstring(L, WEEKDAYS[(days % 7 + 11) % 7][long_form]); /* 1970-01-01 was a Thursday */
    return 1;
}

static int time_add_days(lua_State *L) {
    int64_t days;
    int ok = date_arg(L, 1, &days);
    lua_Integer n = luaL_checkinteger(L, 2);
    if (!ok || n < -4000000 || n > 4000000) {
        lua_pushnil(L);
        return 1;
    }
    return push_date(L, days + n);
}

static int time_days_between(lua_State *L) {
    int64_t a, b;
    int ok = date_arg(L, 1, &a) & date_arg(L, 2, &b);
    if (!ok) lua_pushnil(L);
    else lua_pushinteger(L, b - a);
    return 1;
}

static int time_format(lua_State *L) {
    lua_Integer t = luaL_checkinteger(L, 1);
    luaL_argcheck(L, t >= -62135596800LL && t <= 253402300799LL, 1, "outside years 1 to 9999");
    return push_time(L, (time_t)t, luaL_checkstring(L, 2));
}

static const luaL_Reg TIME_API[] = {
    {"now", time_now},       {"today", time_today},         {"date", time_date},
    {"parse", time_parse},   {"weekday", time_weekday},     {"add_days", time_add_days},
    {"days_between", time_days_between}, {"format", time_format}, {NULL, NULL},
};

/* text/1: fitting text, measured with the device's fonts. */

static const char *font_arg(lua_State *L, int arg) {
    const char *font = luaL_optstring(L, arg, "sans18");
    if (ot_font_height(font) < 0) luaL_argerror(L, arg, "unknown font");
    return font;
}

static int text_wrap(lua_State *L) {
    size_t len;
    const char *s = luaL_checklstring(L, 1, &len);
    luaL_argcheck(L, len <= WRAP_LIMIT, 1, "text too long");
    int max_w = coord(L, 2);
    const char *font = option_string(L, 3, "font", "sans18");
    int lines = option_int(L, 3, "lines", 0);
    const unsigned char *data;
    size_t data_len;
    if (ot_text_wrap(ctx_of(L), s, len, font, max_w, lines < 0 ? 0 : lines, &data, &data_len) != 0)
        return luaL_error(L, "unknown font");
    reader_t r = {data, data + data_len};
    push_value(L, &r);
    return 1;
}

static int text_shorten(lua_State *L) {
    size_t len;
    const char *s = luaL_checklstring(L, 1, &len);
    luaL_argcheck(L, len <= WRAP_LIMIT, 1, "text too long");
    int max_w = coord(L, 2);
    const char *font = font_arg(L, 3);
    const unsigned char *data;
    size_t data_len;
    if (ot_text_shorten(ctx_of(L), s, len, font, max_w, &data, &data_len) != 0) return luaL_error(L, "unknown font");
    lua_pushlstring(L, (const char *)data, data_len);
    return 1;
}

/* The first font, largest first, in which the text fits; nil if none. */
static int text_fit(lua_State *L) {
    size_t len;
    const char *s = luaL_checklstring(L, 1, &len);
    luaL_argcheck(L, len <= TEXT_LIMIT, 1, "text too long");
    int max_w = coord(L, 2);
    static const char *const DEFAULT_FONTS[] = {"bold48", "bold32", "bold24", "sans24", "sans18", NULL};
    if (lua_isnoneornil(L, 3)) {
        for (const char *const *f = DEFAULT_FONTS; *f; f++) {
            if (ot_text_width(ctx_of(L), s, len, *f) <= max_w) {
                lua_pushstring(L, *f);
                return 1;
            }
        }
    } else {
        luaL_checktype(L, 3, LUA_TTABLE);
        lua_Integer n = (lua_Integer)lua_rawlen(L, 3);
        for (lua_Integer i = 1; i <= n && i <= 16; i++) {
            lua_rawgeti(L, 3, i);
            const char *font = lua_tostring(L, -1);
            int width = font ? ot_text_width(ctx_of(L), s, len, font) : -1;
            if (width < 0) return luaL_error(L, "unknown font in list");
            if (width <= max_w) return 1; /* the font name is on the stack */
            lua_pop(L, 1);
        }
    }
    lua_pushnil(L);
    return 1;
}

static int text_height(lua_State *L) {
    lua_pushinteger(L, ot_font_height(font_arg(L, 1)));
    return 1;
}

static const luaL_Reg TEXT_API[] = {
    {"wrap", text_wrap}, {"shorten", text_shorten}, {"fit", text_fit}, {"height", text_height}, {NULL, NULL},
};

/* json/1: JSON text to Lua values and back. null becomes nil (so it leaves a
 * hole in a list); an empty table becomes {}. Object keys are written sorted, so
 * the same table always gives the same text. */

static int json_decode(lua_State *L) {
    size_t len;
    const char *s = luaL_checklstring(L, 1, &len);
    luaL_argcheck(L, len <= JSON_LIMIT, 1, "text too long");
    const unsigned char *data;
    size_t data_len;
    if (ot_json_decode(ctx_of(L), s, len, &data, &data_len) != 0) {
        lua_pushnil(L);
        lua_pushliteral(L, "not valid JSON");
        return 2;
    }
    reader_t r = {data, data + data_len};
    push_value(L, &r);
    return 1;
}

/* The text being written lives in a userdata at a fixed stack slot, so Lua owns
 * the memory: an error part way leaks nothing, and the run's limits count it. */
typedef struct {
    lua_State *L;
    int slot;
    char *data;
    size_t len, cap;
} jbuf_t;

static void jb_add(jbuf_t *b, const char *s, size_t n) {
    if (n > JSON_LIMIT - b->len) luaL_error(b->L, "JSON text too long");
    if (b->len + n > b->cap) {
        size_t cap = b->cap * 2;
        while (cap < b->len + n) cap *= 2;
        if (cap > JSON_LIMIT) cap = JSON_LIMIT;
        char *bigger = lua_newuserdatauv(b->L, cap, 0);
        memcpy(bigger, b->data, b->len);
        lua_replace(b->L, b->slot);
        b->data = bigger;
        b->cap = cap;
    }
    memcpy(b->data + b->len, s, n);
    b->len += n;
}

static void jb_string(jbuf_t *b, const char *s, size_t len) {
    jb_add(b, "\"", 1);
    for (size_t i = 0; i < len; i++) {
        unsigned char c = (unsigned char)s[i];
        char esc[8];
        const char *out = NULL;
        switch (c) {
        case '"': out = "\\\""; break;
        case '\\': out = "\\\\"; break;
        case '\n': out = "\\n"; break;
        case '\r': out = "\\r"; break;
        case '\t': out = "\\t"; break;
        case '\b': out = "\\b"; break;
        case '\f': out = "\\f"; break;
        default:
            if (c < 0x20) {
                snprintf(esc, sizeof esc, "\\u%04x", c);
                out = esc;
            }
        }
        if (out) jb_add(b, out, strlen(out));
        else jb_add(b, (const char *)&s[i], 1);
    }
    jb_add(b, "\"", 1);
}

typedef struct {
    const char *s;
    size_t len;
} jkey_t;

static int jkey_cmp(const void *a, const void *b) {
    const jkey_t *x = a, *y = b;
    int c = memcmp(x->s, y->s, x->len < y->len ? x->len : y->len);
    return c ? c : (x->len > y->len) - (x->len < y->len);
}

static void jb_value(jbuf_t *b, int index, int depth) {
    lua_State *L = b->L;
    luaL_checkstack(L, 6, "JSON too deep");
    char num[40];
    switch (lua_type(L, index)) {
    case LUA_TNIL: jb_add(b, "null", 4); return;
    case LUA_TBOOLEAN: lua_toboolean(L, index) ? jb_add(b, "true", 4) : jb_add(b, "false", 5); return;
    case LUA_TNUMBER:
        if (lua_isinteger(L, index)) {
            snprintf(num, sizeof num, "%lld", (long long)lua_tointeger(L, index));
        } else {
            double d = lua_tonumber(L, index);
            if (!isfinite(d)) luaL_error(L, "JSON cannot hold inf or nan");
            snprintf(num, sizeof num, "%.15g", d); /* the shortest form that reads back the same */
            if (strtod(num, NULL) != d) snprintf(num, sizeof num, "%.17g", d);
        }
        jb_add(b, num, strlen(num));
        return;
    case LUA_TSTRING: {
        size_t len;
        const char *s = lua_tolstring(L, index, &len);
        jb_string(b, s, len);
        return;
    }
    case LUA_TTABLE: break;
    default: luaL_error(L, "JSON cannot hold a %s", luaL_typename(L, index)); return;
    }
    if (depth >= JSON_DEPTH) luaL_error(L, "JSON nested too deep (or a table inside itself)");
    /* A list if its keys are exactly 1..n; otherwise an object with string keys. */
    lua_Unsigned n = lua_rawlen(L, index);
    size_t keys = 0;
    int strings_only = 1;
    lua_pushnil(L);
    while (lua_next(L, index)) {
        keys++;
        if (lua_type(L, -2) != LUA_TSTRING) strings_only = 0;
        lua_pop(L, 1);
    }
    if (n > 0 && keys == n) {
        jb_add(b, "[", 1);
        for (lua_Unsigned i = 1; i <= n; i++) {
            if (i > 1) jb_add(b, ",", 1);
            lua_rawgeti(L, index, (lua_Integer)i);
            jb_value(b, lua_gettop(L), depth + 1);
            lua_pop(L, 1);
        }
        jb_add(b, "]", 1);
        return;
    }
    if (!strings_only) luaL_error(L, "JSON objects need string keys (lists need keys 1 to n)");
    jkey_t *sorted = lua_newuserdatauv(L, keys ? keys * sizeof *sorted : 1, 0); /* keeps them for the sort */
    size_t k = 0;
    lua_pushnil(L);
    while (lua_next(L, index)) {
        sorted[k].s = lua_tolstring(L, -2, &sorted[k].len); /* anchored by the table */
        k++;
        lua_pop(L, 1);
    }
    qsort(sorted, keys, sizeof *sorted, jkey_cmp);
    jb_add(b, "{", 1);
    for (size_t i = 0; i < keys; i++) {
        if (i) jb_add(b, ",", 1);
        jb_string(b, sorted[i].s, sorted[i].len);
        jb_add(b, ":", 1);
        lua_pushlstring(L, sorted[i].s, sorted[i].len);
        lua_rawget(L, index);
        jb_value(b, lua_gettop(L), depth + 1);
        lua_pop(L, 1);
    }
    jb_add(b, "}", 1);
    lua_pop(L, 1); /* the key list */
}

static int json_encode(lua_State *L) {
    luaL_checkany(L, 1);
    lua_settop(L, 1);
    jbuf_t b = {L, 2, NULL, 0, 256};
    b.data = lua_newuserdatauv(L, b.cap, 0); /* slot 2 */
    jb_value(&b, 1, 0);
    lua_pushlstring(L, b.data, b.len);
    return 1;
}

static const luaL_Reg JSON_API[] = {{"decode", json_decode}, {"encode", json_encode}, {NULL, NULL}};

/* ------------------------------------------------------------ qr/1 */

#define QR_TEXT_LIMIT 2953 /* the most bytes any QR code holds */

static char qr_level(lua_State *L, const char *level) {
    if (strlen(level) != 1 || !strchr("LMQH", level[0])) luaL_error(L, "level must be \"L\", \"M\", \"Q\" or \"H\"");
    return level[0];
}

/* The bytes of the text as modules, or NULL if it does not fit. */
static const unsigned char *qr_modules(lua_State *L, int text_arg, const char *level, int *size) {
    size_t len;
    const char *s = luaL_checklstring(L, text_arg, &len);
    luaL_argcheck(L, len <= QR_TEXT_LIMIT, text_arg, "text too long for a QR code");
    const unsigned char *modules;
    if (ot_qr_encode(ctx_of(L), s, len, qr_level(L, level), &modules, size) != 0) return NULL;
    return modules;
}

/* qr.encode(text [, level]): size and the modules as a string of "1" and
 * "0", row by row; nil if the text does not fit at that level. */
static int qr_encode(lua_State *L) {
    const char *level = luaL_optstring(L, 2, "M");
    int n;
    const unsigned char *modules = qr_modules(L, 1, level, &n);
    if (!modules) {
        lua_pushnil(L);
        return 1;
    }
    luaL_Buffer b;
    luaL_buffinit(L, &b);
    for (int i = 0; i < n * n; i++) luaL_addchar(&b, modules[i] ? '1' : '0');
    luaL_pushresult(&b); /* nothing else may be pushed while the buffer is open */
    lua_pushinteger(L, n);
    lua_insert(L, -2);
    return 2;
}

/* qr.draw(text, x, y [, {size =, scale =, border =, level =}]): draws the code
 * with its top left corner at x, y, black modules on a white quiet zone of
 * `border` modules (default 2). `scale` is pixels per module; `size` instead
 * picks the largest scale that fits in that many pixels. Returns the width
 * drawn, or nil if the text does not fit or the code would be too small. */
static int qr_draw(lua_State *L) {
    int x = coord(L, 2), y = coord(L, 3);
    const char *level = option_string(L, 4, "level", "M");
    int border = option_int(L, 4, "border", 2);
    int size = option_int(L, 4, "size", 0);
    int scale = option_int(L, 4, "scale", 0);
    luaL_argcheck(L, border >= 0 && border <= 8, 4, "border must be 0 to 8");
    int n;
    const unsigned char *modules = qr_modules(L, 1, level, &n);
    int side = n + 2 * border;
    if (modules && scale <= 0) scale = size > 0 ? size / side : 2;
    if (!modules || scale < 1) {
        lua_pushnil(L);
        return 1;
    }
    void *ctx = ctx_of(L);
    ot_draw_rect(ctx, x, y, side * scale, side * scale, WHITE, 1);
    int left = x + border * scale, top = y + border * scale;
    for (int row = 0; row < n; row++) {
        /* One rectangle per run of dark modules. */
        for (int col = 0; col < n;) {
            if (!modules[row * n + col]) {
                col++;
                continue;
            }
            int start = col;
            while (col < n && modules[row * n + col]) col++;
            ot_draw_rect(ctx, left + start * scale, top + row * scale, (col - start) * scale, scale, BLACK, 1);
        }
    }
    lua_pushinteger(L, side * scale);
    return 1;
}

static const luaL_Reg QR_API[] = {{"encode", qr_encode}, {"draw", qr_draw}, {NULL, NULL}};

/* xml/1: events(text) returns an iterator: `for kind, value, attributes in xml.events(text)`
 * gives "start", the tag's name and a table of its attributes; "end" and the name; "text" and
 * the text. A document that is not well formed is an error at the point it is found. */

static int xml_step(lua_State *L) {
    size_t len;
    const char *s = lua_tolstring(L, lua_upvalueindex(1), &len);
    size_t pos = (size_t)lua_tointeger(L, lua_upvalueindex(2));
    size_t depth = (size_t)lua_tointeger(L, lua_upvalueindex(3));
    char pending[65] = "";
    if (lua_isstring(L, lua_upvalueindex(4))) snprintf(pending, sizeof pending, "%s", lua_tostring(L, lua_upvalueindex(4)));
    const unsigned char *data = NULL;
    size_t data_len = 0;
    char err[128] = "";
    int rc = ot_xml_next(ctx_of(L), s, len, &pos, &depth, pending, &data, &data_len, err);
    if (rc == 2) return luaL_error(L, "xml: %s", err);
    lua_pushinteger(L, (lua_Integer)pos);
    lua_replace(L, lua_upvalueindex(2));
    lua_pushinteger(L, (lua_Integer)depth);
    lua_replace(L, lua_upvalueindex(3));
    if (pending[0]) lua_pushstring(L, pending);
    else lua_pushboolean(L, 0);
    lua_replace(L, lua_upvalueindex(4));
    if (rc == 1) {
        lua_pushnil(L);
        return 1;
    }
    luaL_checkstack(L, 6, "xml event");
    reader_t r = {data, data + data_len};
    push_value(L, &r); /* {kind, value, attributes} */
    lua_geti(L, -1, 1);
    lua_geti(L, -2, 2);
    lua_geti(L, -3, 3);
    return 3;
}

static int xml_events(lua_State *L) {
    size_t len;
    const char *s = luaL_checklstring(L, 1, &len);
    luaL_argcheck(L, len <= XML_LIMIT, 1, "text too long");
    if (ot_xml_valid(s, len) != 0) return luaL_error(L, "xml: the text is not valid UTF-8");
    lua_settop(L, 1);
    lua_pushinteger(L, 0); /* position */
    lua_pushinteger(L, 0); /* tags open */
    lua_pushboolean(L, 0); /* the end of a tag that closed itself, if one is due */
    lua_pushcclosure(L, xml_step, 4);
    return 1;
}

static const luaL_Reg XML_API[] = {{"events", xml_events}, {NULL, NULL}};

/* ical/1: parse(text [, days]) reads a whole iCalendar text in the
 * device's time zone and gives what the calendar slot holds: today, tomorrow, events (date,
 * title, all_day, start, end, until), more, skipped, incomplete. `days` (1 to 31, default 8) is
 * how far ahead events are kept. nil and a sentence when the text is not one whole calendar;
 * an error when the clock is not set. */

static int ical_parse(lua_State *L) {
    size_t len;
    const char *s = luaL_checklstring(L, 1, &len);
    luaL_argcheck(L, len <= ICAL_LIMIT, 1, "text too long");
    lua_Integer days = luaL_optinteger(L, 2, 8);
    luaL_argcheck(L, days >= 1 && days <= 31, 2, "days is 1 to 31");
    const unsigned char *data = NULL;
    size_t data_len = 0;
    char err[128] = "";
    if (ot_ical_parse(ctx_of(L), s, len, (int)days, &data, &data_len, err) != 0) {
        if (strcmp(err, "the clock is not set") == 0) return luaL_error(L, "ical: %s", err);
        lua_pushnil(L);
        lua_pushstring(L, err);
        return 2;
    }
    reader_t r = {data, data + data_len};
    push_value(L, &r);
    return 1;
}

static const luaL_Reg ICAL_API[] = {{"parse", ical_parse}, {NULL, NULL}};

/* ------------------------------------------------------------ fetch runs */

/* A data name: 1 to 32 of a-z, 0-9 and _, with an optional leading _ for values
 * widgets never get. */
static const char *data_name_arg(lua_State *L, int arg) {
    size_t len;
    const char *s = luaL_checklstring(L, arg, &len);
    size_t i = (len > 0 && s[0] == '_') ? 1 : 0;
    int valid = len > i && len - i <= 32;
    for (size_t k = i; valid && k < len; k++)
        valid = (s[k] >= 'a' && s[k] <= 'z') || (s[k] >= '0' && s[k] <= '9') || s[k] == '_';
    if (!valid) luaL_argerror(L, arg, "a data name is 1 to 32 of a-z, 0-9 and _, with an optional leading _");
    return s;
}

static int data_get(lua_State *L) {
    const char *name = data_name_arg(L, 1);
    const unsigned char *data;
    size_t len;
    if (ot_data_get(ctx_of(L), name, &data, &len) != 0) {
        lua_pushnil(L);
        return 1;
    }
    reader_t r = {data, data + len};
    push_value(L, &r);
    return 1;
}

static int data_set(lua_State *L) {
    const char *name = data_name_arg(L, 1);
    luaL_checkany(L, 2);
    lua_settop(L, 2);
    lua_pushcfunction(L, json_encode); /* the value as JSON, with json.encode's rules */
    lua_pushvalue(L, 2);
    lua_call(L, 1, 1);
    size_t len;
    const char *json = lua_tolstring(L, -1, &len);
    char err[128] = "";
    if (ot_data_set(ctx_of(L), name, json, len, err) != 0) return luaL_error(L, "%s", err);
    return 0;
}

static int data_keys(lua_State *L) {
    const unsigned char *data;
    size_t len;
    if (ot_data_keys(ctx_of(L), &data, &len) != 0) return luaL_error(L, "no data set");
    reader_t r = {data, data + len};
    push_value(L, &r);
    return 1;
}

static const luaL_Reg DATA_API[] = {{"get", data_get}, {"set", data_set}, {"keys", data_keys}, {NULL, NULL}};

/* http.get(url [, headers]) -> status, body, headers; or nil and a message when the request
 * failed. `headers` is a table of the few response headers a script may see (etag,
 * last-modified, content-type, retry-after), names in lower case. A URL the host refuses (a host that is not approved, too many requests)
 * is an error. */
static int http_get(lua_State *L) {
    size_t url_len;
    const char *url = luaL_checklstring(L, 1, &url_len);
    luaL_argcheck(L, url_len <= URL_LIMIT, 1, "URL too long");
    const char *headers = "{}";
    size_t headers_len = 2;
    if (!lua_isnoneornil(L, 2)) {
        luaL_checktype(L, 2, LUA_TTABLE);
        lua_settop(L, 2);
        lua_pushcfunction(L, json_encode);
        lua_pushvalue(L, 2);
        lua_call(L, 1, 1);
        headers = lua_tolstring(L, -1, &headers_len);
        luaL_argcheck(L, headers_len <= HEADERS_LIMIT, 2, "headers too long");
    }
    int status = 0;
    const unsigned char *body = NULL, *response = NULL;
    size_t body_len = 0, response_len = 0;
    char err[128] = "";
    int rc = ot_http_get(ctx_of(L), url, url_len, headers, headers_len, &status, &body, &body_len, &response,
                         &response_len, err);
    if (rc == 2) return luaL_error(L, "%s", err);
    if (rc != 0) {
        lua_pushnil(L);
        lua_pushstring(L, err);
        return 2;
    }
    lua_pushinteger(L, status);
    lua_pushlstring(L, (const char *)body, body_len);
    luaL_checkstack(L, 4, "http headers");
    reader_t r = {response, response + response_len};
    push_value(L, &r);
    return 3;
}

static const luaL_Reg HTTP_API[] = {{"get", http_get}, {NULL, NULL}};

/* Built-in modules, loaded with require("name/version"). */
static const struct {
    const char *name;
    const luaL_Reg *functions;
} MODULES[] = {{"time/1", TIME_API}, {"text/1", TEXT_API}, {"json/1", JSON_API}, {"qr/1", QR_API}, {"xml/1", XML_API},
  {"ical/1", ICAL_API}};

static int open_module(lua_State *L, const char *name) {
    for (size_t i = 0; i < sizeof MODULES / sizeof MODULES[0]; i++) {
        if (strcmp(MODULES[i].name, name) != 0) continue;
        lua_newtable(L);
        luaL_setfuncs(L, MODULES[i].functions, 0);
        return 1;
    }
    return 0;
}

/* require(name): a built-in module such as "time/1", or a library from the
 * host, run once per run and cached. Library names are lower case letters,
 * digits and _, so they cannot name a path. */
static int api_require(lua_State *L) {
    size_t len;
    const char *name = luaL_checklstring(L, 1, &len);
    lua_getfield(L, LUA_REGISTRYINDEX, LIBRARIES_KEY);
    int loaded = lua_gettop(L);
    if (memchr(name, '/', len)) {
        /* name/version: letters, one slash, digits. */
        size_t i = 0;
        while (i < len && name[i] >= 'a' && name[i] <= 'z') i++;
        int valid = i > 0 && i < len && name[i] == '/' && len <= LIBRARY_NAME_LIMIT;
        for (i++; valid && i < len; i++) valid = name[i] >= '0' && name[i] <= '9';
        if (!valid || name[len - 1] == '/') return luaL_error(L, "bad module name (use name/version, as in time/1)");
        if (lua_getfield(L, loaded, name) != LUA_TNIL) return 1;
        lua_pop(L, 1);
        if (!open_module(L, name)) return luaL_error(L, "no module '%s'", name);
        lua_pushvalue(L, -1);
        lua_setfield(L, loaded, name);
        return 1;
    }
    int valid = len > 0 && len <= LIBRARY_NAME_LIMIT;
    for (size_t i = 0; valid && i < len; i++)
        valid = (name[i] >= 'a' && name[i] <= 'z') || (name[i] >= '0' && name[i] <= '9') || name[i] == '_';
    if (!valid) return luaL_error(L, "bad library name (use a-z, 0-9 and _)");
    if (!run_of(L)->libraries) return luaL_error(L, "no library '%s'", name);
    int type = lua_getfield(L, loaded, name);
    if (type == LUA_TBOOLEAN && !lua_toboolean(L, -1)) return luaL_error(L, "library '%s' requires itself", name);
    if (type != LUA_TNIL) return 1;
    lua_pop(L, 1);
    const char *source;
    size_t source_len;
    if (ot_library(ctx_of(L), name, &source, &source_len) != 0) return luaL_error(L, "no library '%s'", name);
    char chunk[LIBRARY_NAME_LIMIT + 8];
    snprintf(chunk, sizeof chunk, "=%s.lua", name);
    if (luaL_loadbufferx(L, source, source_len, chunk, "t") != LUA_OK) return lua_error(L);
    lua_pushboolean(L, 0); /* loading */
    lua_setfield(L, loaded, name);
    if (lua_pcall(L, 0, 1, 0) != LUA_OK) { /* forget the mark, then pass the error on */
        lua_pushnil(L);
        lua_setfield(L, loaded, name);
        return lua_error(L);
    }
    if (lua_isnil(L, -1)) {
        lua_pop(L, 1);
        lua_pushboolean(L, 1);
    }
    lua_pushvalue(L, -1);
    lua_setfield(L, loaded, name);
    return 1;
}

/* setmetatable without __gc: finalisers run with the limits switched off. */
static int safe_setmetatable(lua_State *L) {
    if (lua_istable(L, 2)) {
        lua_pushliteral(L, "__gc");
        if (lua_rawget(L, 2) != LUA_TNIL) return luaL_error(L, "__gc is not allowed");
        lua_pop(L, 1);
    }
    int n = lua_gettop(L);
    lua_pushvalue(L, lua_upvalueindex(1));
    lua_insert(L, 1);
    lua_call(L, n, 1);
    return 1;
}

static const luaL_Reg DRAW_API[] = {
    {"clear", api_clear},   {"rect", api_rect},
    {"line", api_line},     {"circle", api_circle},
    {"polygon", api_polygon}, {"text", api_text},
    {"text_width", api_text_width}, {"slot", api_slot},
    {"print", api_print},   {NULL, NULL},
};

static void open_sandbox(lua_State *L) {
    const luaL_Reg libs[] = {{LUA_GNAME, luaopen_base},
                             {LUA_TABLIBNAME, luaopen_table},
                             {LUA_STRLIBNAME, luaopen_string},
                             {LUA_MATHLIBNAME, luaopen_math},
                             {LUA_UTF8LIBNAME, luaopen_utf8},
                             {NULL, NULL}};
    for (const luaL_Reg *lib = libs; lib->name; lib++) {
        luaL_requiref(L, lib->name, lib->func, 1);
        lua_pop(L, 1);
    }
    const char *removed[] = {"dofile", "loadfile", "load", "collectgarbage", "warn", NULL};
    for (const char **name = removed; *name; name++) {
        lua_pushnil(L);
        lua_setglobal(L, *name);
    }
    lua_getglobal(L, "setmetatable");
    lua_pushcclosure(L, safe_setmetatable, 1);
    lua_setglobal(L, "setmetatable");

    lua_newtable(L);
    lua_setfield(L, LUA_REGISTRYINDEX, LIBRARIES_KEY);
    lua_register(L, "require", api_require);
    if (run_of(L)->mode != OT_RUN_DRAW) {
        /* A fetch or request run cannot draw or read slots: it has its own data set. A fetch run
         * also has HTTP; a request run, which answers someone on the network, has none. */
        lua_register(L, "print", api_print);
        luaL_newlib(L, DATA_API);
        lua_setglobal(L, "data");
        if (run_of(L)->mode == OT_RUN_FETCH) {
            luaL_newlib(L, HTTP_API);
            lua_setglobal(L, "http");
        }
        return;
    }
    for (const luaL_Reg *e = DRAW_API; e->name; e++) lua_register(L, e->name, e->func);
    const struct {
        const char *name;
        int value;
    } constants[] = {{"WIDTH", run_of(L)->context->width},
                     {"HEIGHT", run_of(L)->context->height},
                     {"BLACK", BLACK},
                     {"WHITE", WHITE},
                     {"LIGHT", LIGHT},
                     {"DARK", DARK}};
    for (size_t i = 0; i < sizeof constants / sizeof constants[0]; i++) {
        lua_pushinteger(L, constants[i].value);
        lua_setglobal(L, constants[i].name);
    }
}

/* Strict globals: once the script's top level has run, reading or setting a
   global that does not exist is an error, so a typo fails at once instead of
   reading nil. The metatable is protected so scripts cannot swap it out. */
static int strict_index(lua_State *L) {
    return luaL_error(L, "unknown global '%s'", lua_type(L, 2) == LUA_TSTRING ? lua_tostring(L, 2) : "?");
}

static int strict_newindex(lua_State *L) {
    return luaL_error(L, "cannot create global '%s' after loading (use local)",
                      lua_type(L, 2) == LUA_TSTRING ? lua_tostring(L, 2) : "?");
}

static void lock_globals(lua_State *L) {
    lua_pushglobaltable(L);
    lua_createtable(L, 0, 3);
    lua_pushcfunction(L, strict_index);
    lua_setfield(L, -2, "__index");
    lua_pushcfunction(L, strict_newindex);
    lua_setfield(L, -2, "__newindex");
    lua_pushliteral(L, "locked");
    lua_setfield(L, -2, "__metatable");
    lua_setmetatable(L, -2);
    lua_pop(L, 1);
}

/* Everything that can raise runs in here, under lua_pcall. */
static int protected_run(lua_State *L) {
    run_t *run = run_of(L);
    open_sandbox(L);
    lua_sethook(L, hook, LUA_MASKCOUNT, HOOK_STEP);
    if (luaL_loadbufferx(L, run->source, run->source_len, run->name, "t") != LUA_OK) return lua_error(L);
    lua_call(L, 0, 0);
    const char *entry = run->mode == OT_RUN_FETCH ? "fetch" : run->mode == OT_RUN_REQUEST ? "handle" : "render";
    const char *shape = run->mode == OT_RUN_REQUEST ? "(req, ctx)" : "(ctx)";
    if (lua_getglobal(L, entry) != LUA_TFUNCTION) return luaL_error(L, "script has no %s%s function", entry, shape);
    lock_globals(L);
    if (run->mode == OT_RUN_REQUEST) {
        const unsigned char *request;
        size_t request_len;
        if (ot_request(run->ctx, &request, &request_len) == 0) {
            reader_t r = {request, request + request_len};
            push_value(L, &r);
        } else {
            lua_newtable(L);
        }
    }
    lua_createtable(L, 0, 3);
    lua_pushcfunction(L, ctx_time);
    lua_setfield(L, -2, "time");
    lua_pushcfunction(L, ctx_battery);
    lua_setfield(L, -2, "battery");
    const unsigned char *settings;
    size_t settings_len;
    if (ot_settings(run->ctx, &settings, &settings_len) == 0) {
        reader_t r = {settings, settings + settings_len};
        push_value(L, &r);
    } else {
        lua_newtable(L);
    }
    lua_setfield(L, -2, "settings");
    if (run->mode != OT_RUN_REQUEST) {
        lua_call(L, 1, 0);
        return 0;
    }
    lua_call(L, 2, 1);
    if (!lua_istable(L, -1)) return luaL_error(L, "handle(req, ctx) must return a table");
    lua_pushcfunction(L, json_encode); /* the answer as JSON, with json.encode's rules */
    lua_insert(L, -2);
    lua_call(L, 1, 1);
    size_t json_len;
    const char *json = lua_tolstring(L, -1, &json_len);
    ot_response(run->ctx, json, json_len);
    return 0;
}

int ot_script_run(const char *source, size_t len, const char *name, void *ctx, const ot_script_context *context,
                  const ot_script_limits *limits, int libraries, int mode, ot_script_result *result) {
    memset(result, 0, sizeof *result);
    run_t run = {0};
    run.ctx = ctx;
    run.context = context;
    run.limits = limits;
    run.source = source;
    run.source_len = len;
    run.name = name;
    run.libraries = libraries;
    run.mode = mode;
    run.started = ot_millis(ctx);

    lua_State *L = lua_newstate(allocate, &run);
    if (!L) {
        snprintf(result->error, sizeof result->error, "not enough memory to start Lua");
        return 0;
    }
    *(run_t **)lua_getextraspace(L) = &run;
    if (mode == OT_RUN_DRAW) ot_draw_clear(ctx, WHITE);
    lua_pushcfunction(L, protected_run);
    int ok = lua_pcall(L, 0, 0, 0) == LUA_OK;
    if (!ok) {
        const char *message = lua_tostring(L, -1);
        snprintf(result->error, sizeof result->error, "%s", message ? message : "error without a message");
    } else if (run.exhausted) { /* the script swallowed the limit error */
        ok = 0;
        snprintf(result->error, sizeof result->error, "limit exceeded");
    }
    lua_sethook(L, NULL, 0, 0);
    lua_close(L);
    result->peak_memory = run.peak_memory;
    result->milliseconds = ot_millis(ctx) - run.started;
    result->ok = ok;
    return ok;
}
