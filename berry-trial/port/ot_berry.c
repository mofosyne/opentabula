/* Trial: the OpenTabula drawing API for Berry, with every run's memory capped
 * and the whole run stoppable from outside the script. Not the firmware.
 *
 * A stop (instruction limit, or Berry giving up) jumps straight back here,
 * past any `try` in the script, and the run's memory is dropped as a whole:
 * every block Berry allocates is on one list. */
#include "ot_berry.h"

#include <math.h>
#include <setjmp.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "be_vm.h"
#include "berry.h"

#ifdef ESP_PLATFORM
#include <esp_heap_caps.h>
#define SYS_MALLOC(n) heap_caps_malloc((n), MALLOC_CAP_SPIRAM)
#define SYS_FREE(p) heap_caps_free(p)
#else
#define SYS_MALLOC(n) malloc(n)
#define SYS_FREE(p) free(p)
#endif

/* Implemented by the host (Rust). */
void ot_clear(void *ctx, int color);
void ot_rect(void *ctx, int x, int y, int w, int h, int color, int fill);
void ot_line(void *ctx, int x0, int y0, int x1, int y1, int width, int color);
void ot_circle(void *ctx, int x, int y, int r, int color, int fill);
void ot_polygon(void *ctx, const int *xs, const int *ys, int n, int color);
int ot_text(void *ctx, int x, int y, const char *s, int len, const char *font, int align, int max_w, int color);
int ot_text_width(void *ctx, const char *s, int len, const char *font);
int ot_slot(void *ctx, const char *name, const char **json, int *len);
long long ot_local_time(void *ctx);
int ot_battery_percent(void *ctx);

enum { COORD_LIMIT = 4000, TEXT_LIMIT = 1024 };

/* ------------------------------------------------------------ one run's state */

typedef struct block {
    struct block *prev, *next;
    size_t size;
    size_t pad; /* keeps the payload 16-byte aligned on 64-bit */
} block;

static struct {
    void *ctx;
    block *blocks;
    size_t used, peak, memory_limit;
    uint32_t instruction_limit;
    jmp_buf escape;
    char reason[96];
} run;

static void stop(const char *reason) {
    snprintf(run.reason, sizeof run.reason, "%s", reason);
    longjmp(run.escape, 1);
}

void *ot_berry_malloc(size_t size) {
    if (size > run.memory_limit - run.used) return NULL; /* Berry collects garbage, then raises */
    block *b = SYS_MALLOC(sizeof(block) + size);
    if (!b) return NULL;
    b->size = size;
    b->prev = NULL;
    b->next = run.blocks;
    if (run.blocks) run.blocks->prev = b;
    run.blocks = b;
    run.used += size;
    if (run.used > run.peak) run.peak = run.used;
    return b + 1;
}

void ot_berry_free(void *ptr) {
    if (!ptr) return;
    block *b = (block *)ptr - 1;
    if (b->prev) b->prev->next = b->next; else run.blocks = b->next;
    if (b->next) b->next->prev = b->prev;
    run.used -= b->size;
    SYS_FREE(b);
}

void *ot_berry_realloc(void *ptr, size_t size) {
    if (!ptr) return ot_berry_malloc(size);
    if (size == 0) {
        ot_berry_free(ptr);
        return NULL;
    }
    size_t old = ((block *)ptr - 1)->size;
    if (size <= old) return ptr; /* keep it; shrinking is rare and small */
    void *bigger = ot_berry_malloc(size);
    if (!bigger) return NULL;
    memcpy(bigger, ptr, old);
    ot_berry_free(ptr);
    return bigger;
}

/* print() goes to the run's log, capped. */
void ot_log(void *ctx, const char *s, int len);
void ot_berry_print(const char *buffer, size_t length) {
    if (run.ctx) ot_log(run.ctx, buffer, (int)(length > 512 ? 512 : length));
}

void ot_berry_abort(void) { stop("berry aborted"); }
void ot_berry_exit(int status) { (void)status; stop("berry exited"); }

static void drop_all(void) {
    while (run.blocks) ot_berry_free(run.blocks + 1);
}

static void observe(bvm *vm, int event, ...) {
    if (event == BE_OBS_VM_HEARTBEAT && vm->counter_ins >= run.instruction_limit) stop("instruction limit");
}

/* ------------------------------------------------------------ arguments */

static int to_coord(double v) {
    if (!(v > -COORD_LIMIT)) return -COORD_LIMIT; /* also NaN */
    if (v > COORD_LIMIT) return COORD_LIMIT;
    return (int)floor(v + 0.5);
}

static int coord(bvm *vm, int arg) {
    if (be_top(vm) < arg || !be_isnumber(vm, arg)) be_raise(vm, "type_error", "number expected");
    return to_coord(be_toreal(vm, arg));
}

/* Pushes the option's value (nil if absent); the caller pops 3. */
static void option(bvm *vm, int opts, const char *key) {
    if (be_top(vm) < opts || be_isnil(vm, opts)) {
        be_pushnil(vm);
        be_pushnil(vm);
        be_pushnil(vm);
        return;
    }
    if (!be_ismapinstance(vm, opts)) be_raise(vm, "type_error", "options must be a map");
    be_getmember(vm, opts, ".p");
    be_pushstring(vm, key);
    be_getindex(vm, -2);
}

static int opt_int(bvm *vm, int opts, const char *key, int fallback) {
    option(vm, opts, key);
    if (!be_isnil(vm, -1)) {
        if (!be_isnumber(vm, -1)) be_raise(vm, "type_error", "option must be a number");
        fallback = to_coord(be_toreal(vm, -1));
    }
    be_pop(vm, 3);
    return fallback;
}

static int opt_bool(bvm *vm, int opts, const char *key) {
    option(vm, opts, key);
    int v = be_tobool(vm, -1);
    be_pop(vm, 3);
    return v;
}

/* The string stays valid: the options map holds it. */
static const char *opt_str(bvm *vm, int opts, const char *key, const char *fallback) {
    option(vm, opts, key);
    if (!be_isnil(vm, -1)) {
        if (!be_isstring(vm, -1)) be_raise(vm, "type_error", "option must be a string");
        fallback = be_tostring(vm, -1);
    }
    be_pop(vm, 3);
    return fallback;
}

static int opt_color(bvm *vm, int opts) { return opt_int(vm, opts, "color", 0) ? 1 : 0; }

/* ------------------------------------------------------------ the API */

static int api_clear(bvm *vm) {
    int c = be_top(vm) >= 1 && be_isint(vm, 1) ? (int)be_toint(vm, 1) : 1;
    ot_clear(run.ctx, c ? 1 : 0);
    be_return_nil(vm);
}

static int api_rect(bvm *vm) {
    int x = coord(vm, 1), y = coord(vm, 2), w = coord(vm, 3), h = coord(vm, 4);
    int c = opt_color(vm, 5);
    ot_rect(run.ctx, x, y, w, h, c, opt_bool(vm, 5, "fill"));
    be_return_nil(vm);
}

static int api_line(bvm *vm) {
    int x0 = coord(vm, 1), y0 = coord(vm, 2), x1 = coord(vm, 3), y1 = coord(vm, 4);
    int width = opt_int(vm, 5, "width", 1);
    ot_line(run.ctx, x0, y0, x1, y1, width, opt_color(vm, 5));
    be_return_nil(vm);
}

static int api_circle(bvm *vm) {
    int x = coord(vm, 1), y = coord(vm, 2), r = coord(vm, 3);
    int c = opt_color(vm, 4);
    ot_circle(run.ctx, x, y, r, c, opt_bool(vm, 4, "fill"));
    be_return_nil(vm);
}

static int api_polygon(bvm *vm) {
    if (be_top(vm) < 1 || !be_islistinstance(vm, 1)) be_raise(vm, "type_error", "points must be a list");
    be_getmember(vm, 1, ".p");
    int n = be_data_size(vm, -1);
    if (n < 6 || n > 64 || n % 2) be_raise(vm, "value_error", "need 3 to 32 x,y pairs");
    int xs[32], ys[32];
    for (int i = 0; i < n; i++) {
        be_pushint(vm, i);
        be_getindex(vm, -2);
        if (!be_isnumber(vm, -1)) be_raise(vm, "type_error", "points must be numbers");
        int v = to_coord(be_toreal(vm, -1));
        if (i % 2) ys[i / 2] = v; else xs[i / 2] = v;
        be_pop(vm, 2);
    }
    be_pop(vm, 1);
    ot_polygon(run.ctx, xs, ys, n / 2, opt_color(vm, 2));
    be_return_nil(vm);
}

static int api_text(bvm *vm) {
    int x = coord(vm, 1), y = coord(vm, 2);
    if (be_top(vm) < 3) be_raise(vm, "type_error", "text expected");
    const char *s = be_tostring(vm, 3);
    int len = be_strlen(vm, 3);
    if (len > TEXT_LIMIT) len = TEXT_LIMIT;
    const char *font = opt_str(vm, 4, "font", "sans24");
    const char *align_name = opt_str(vm, 4, "align", "left");
    int align = 0;
    if (strcmp(align_name, "center") == 0) align = 1;
    else if (strcmp(align_name, "right") == 0) align = 2;
    else if (strcmp(align_name, "left") != 0) be_raise(vm, "value_error", "align must be left, center or right");
    int max_w = opt_int(vm, 4, "max_w", 0);
    int width = ot_text(run.ctx, x, y, s, len, font, align, max_w, opt_color(vm, 4));
    if (width < 0) be_raise(vm, "value_error", "unknown font");
    be_pushint(vm, width);
    be_return(vm);
}

static int api_text_width(bvm *vm) {
    if (be_top(vm) < 1 || !be_isstring(vm, 1)) be_raise(vm, "type_error", "string expected");
    int len = be_strlen(vm, 1);
    if (len > TEXT_LIMIT) len = TEXT_LIMIT;
    const char *font = be_top(vm) >= 2 && be_isstring(vm, 2) ? be_tostring(vm, 2) : "sans24";
    int width = ot_text_width(run.ctx, be_tostring(vm, 1), len, font);
    if (width < 0) be_raise(vm, "value_error", "unknown font");
    be_pushint(vm, width);
    be_return(vm);
}

/* The slot's JSON text; `slot()` in the prelude decodes it. */
static int api_slot_json(bvm *vm) {
    if (be_top(vm) < 1 || !be_isstring(vm, 1)) be_raise(vm, "type_error", "slot name expected");
    const char *json;
    int len;
    if (ot_slot(run.ctx, be_tostring(vm, 1), &json, &len) != 0) be_return_nil(vm);
    be_pushnstring(vm, json, len);
    be_return(vm);
}

static int ctx_time(bvm *vm) {
    const char *format = be_top(vm) >= 1 && be_isstring(vm, 1) ? be_tostring(vm, 1) : "%H:%M";
    for (const char *p = format; *p; p++) {
        if (*p != '%') continue;
        ++p;
        if (!*p || !strchr("aAbBdeHIjmMpSyY%", *p)) be_raise(vm, "value_error", "unsupported time format");
    }
    time_t t = (time_t)ot_local_time(run.ctx);
    if (t == 0) be_return_nil(vm);
    struct tm parts;
    gmtime_r(&t, &parts); /* already shifted to local time */
    char out[96];
    size_t len = strftime(out, sizeof out, format, &parts);
    be_pushnstring(vm, out, len);
    be_return(vm);
}

static int ctx_battery(bvm *vm) {
    int percent = ot_battery_percent(run.ctx);
    if (percent < 0) be_return_nil(vm);
    be_pushint(vm, percent);
    be_return(vm);
}

static const char PRELUDE[] =
    "import json\n"
    "def slot(name) var s = _slot_json(name) return s == nil ? nil : json.load(s) end\n";

static void constant(bvm *vm, const char *name, int value) {
    be_pushint(vm, value);
    be_setglobal(vm, name);
    be_pop(vm, 1);
}

static void member(bvm *vm, const char *name, bntvfunc f) {
    be_pushntvfunction(vm, f);
    be_setmember(vm, -2, name);
    be_pop(vm, 1);
}

/* Why a call failed, as "type: message". Only an exception leaves values. */
static void exception(bvm *vm, int code, char *error, int error_len) {
    if (code == BE_EXCEPTION)
        snprintf(error, error_len, "%s: %s", be_tostring(vm, -2), be_tostring(vm, -1));
    else if (code == BE_MALLOC_FAIL)
        snprintf(error, error_len, "memory_error: out of memory");
    else
        snprintf(error, error_len, "error %d", code);
}

static int load_and_call(bvm *vm, const char *name, const char *source, int len, char *error, int error_len) {
    if (be_loadbuffer(vm, name, source, len) != 0) {
        snprintf(error, error_len, "%s", be_tostring(vm, -1));
        return 1;
    }
    int code = be_pcall(vm, 0);
    if (code != 0) {
        exception(vm, code, error, error_len);
        return 1;
    }
    be_pop(vm, 1);
    return 0;
}

int ot_berry_run(const char *script, int len, void *ctx, size_t memory_limit, uint32_t instruction_limit,
                 ot_berry_report *report) {
    memset(report, 0, sizeof *report);
    memset(&run, 0, sizeof run);
    run.ctx = ctx;
    run.memory_limit = memory_limit;
    run.instruction_limit = instruction_limit;
    static volatile int status; /* survives the jump */
    status = 0;
    if (setjmp(run.escape)) {
        snprintf(report->error, sizeof report->error, "%s", run.reason);
        status = 2;
    } else {
        bvm *vm = be_vm_new();
        if (!vm) {
            snprintf(report->error, sizeof report->error, "no memory for the VM");
            status = 2;
        } else {
            be_set_obs_hook(vm, observe);
            be_regfunc(vm, "clear", api_clear);
            be_regfunc(vm, "rect", api_rect);
            be_regfunc(vm, "line", api_line);
            be_regfunc(vm, "circle", api_circle);
            be_regfunc(vm, "polygon", api_polygon);
            be_regfunc(vm, "text", api_text);
            be_regfunc(vm, "text_width", api_text_width);
            be_regfunc(vm, "_slot_json", api_slot_json);
            constant(vm, "WIDTH", 800);
            constant(vm, "HEIGHT", 480);
            constant(vm, "BLACK", 0);
            constant(vm, "WHITE", 1);
            if (load_and_call(vm, "prelude", PRELUDE, (int)strlen(PRELUDE), report->error, sizeof report->error) ||
                load_and_call(vm, "script", script, len, report->error, sizeof report->error)) {
                status = 1;
            } else if (!be_getglobal(vm, "render")) {
                snprintf(report->error, sizeof report->error, "no render function");
                status = 1;
            } else {
                be_newmodule(vm);
                member(vm, "time", ctx_time);
                member(vm, "battery", ctx_battery);
                int code = be_pcall(vm, 1);
                if (code != 0) {
                    exception(vm, code, report->error, sizeof report->error);
                    status = 1;
                }
            }
            report->instructions = vm->counter_ins;
            be_vm_delete(vm);
        }
    }
    report->peak_memory = run.peak;
    report->leaked = run.used;
    drop_all();
    return status;
}
