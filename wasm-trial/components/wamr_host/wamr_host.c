#include "trial_host.h"

#include <stdio.h>

#include "wasm_export.h"

// The runtime's operand stack: deeply nested Lua needs more than 64 KB of it.
#define STACK_BYTES (256 * 1024)

static const HostCalls *host(wasm_exec_env_t env) {
    return (const HostCalls *)wasm_runtime_get_custom_data(wasm_runtime_get_module_inst(env));
}

static void n_clear(wasm_exec_env_t e, int32_t c) { host(e)->clear(host(e)->ctx, c); }
static void n_rect(wasm_exec_env_t e, int32_t x, int32_t y, int32_t w, int32_t h, int32_t c, int32_t fill) {
    host(e)->rect(host(e)->ctx, x, y, w, h, c, fill);
}
static void n_line(wasm_exec_env_t e, int32_t x0, int32_t y0, int32_t x1, int32_t y1, int32_t width, int32_t c) {
    host(e)->line(host(e)->ctx, x0, y0, x1, y1, width, c);
}
static void n_circle(wasm_exec_env_t e, int32_t x, int32_t y, int32_t r, int32_t c, int32_t fill) {
    host(e)->circle(host(e)->ctx, x, y, r, c, fill);
}
// The runtime has checked that each (pointer, length) lies inside the module.
static void n_polygon(wasm_exec_env_t e, const int32_t *points, uint32_t bytes, int32_t c) {
    host(e)->polygon(host(e)->ctx, points, (int32_t)(bytes / 8), c);
}
static int32_t n_text(wasm_exec_env_t e, int32_t x, int32_t y, const uint8_t *s, uint32_t len, int32_t font,
                      int32_t align, int32_t max_w, int32_t c) {
    return host(e)->text(host(e)->ctx, x, y, s, (int32_t)len, font, align, max_w, c);
}
static int32_t n_text_width(wasm_exec_env_t e, const uint8_t *s, uint32_t len, int32_t font) {
    return host(e)->text_width(host(e)->ctx, s, (int32_t)len, font);
}
static int32_t n_file(wasm_exec_env_t e, const uint8_t *name, uint32_t n, uint8_t *buf, uint32_t cap) {
    return host(e)->file(host(e)->ctx, name, (int32_t)n, buf, (int32_t)cap);
}
static int32_t n_slot(wasm_exec_env_t e, const uint8_t *name, uint32_t n, uint8_t *buf, uint32_t cap) {
    return host(e)->slot(host(e)->ctx, name, (int32_t)n, buf, (int32_t)cap);
}
static void n_log(wasm_exec_env_t e, const uint8_t *s, uint32_t len) { host(e)->log(host(e)->ctx, s, (int32_t)len); }
static int64_t n_local_time(wasm_exec_env_t e) { return host(e)->local_time(host(e)->ctx); }
static int32_t n_battery_percent(wasm_exec_env_t e) { return host(e)->battery_percent(host(e)->ctx); }
static int32_t n_battery_mv(wasm_exec_env_t e) { return host(e)->battery_mv(host(e)->ctx); }

// The runtime sorts this table in place.
static NativeSymbol symbols[] = {
    {"clear", n_clear, "(i)", NULL},
    {"rect", n_rect, "(iiiiii)", NULL},
    {"line", n_line, "(iiiiii)", NULL},
    {"circle", n_circle, "(iiiii)", NULL},
    {"polygon", n_polygon, "(*~i)", NULL},
    {"text", n_text, "(ii*~iiii)i", NULL},
    {"text_width", n_text_width, "(*~i)i", NULL},
    {"file", n_file, "(*~*~)i", NULL},
    {"slot", n_slot, "(*~*~)i", NULL},
    {"log", n_log, "(*~)", NULL},
    {"local_time", n_local_time, "()I", NULL},
    {"battery_percent", n_battery_percent, "()i", NULL},
    {"battery_mv", n_battery_mv, "()i", NULL},
};

int trial_init(void) {
    if (!wasm_runtime_init()) return -1;
    return wasm_runtime_register_natives("ot", symbols, sizeof symbols / sizeof *symbols) ? 0 : -1;
}

void *trial_load(uint8_t *wasm, uint32_t len, char *error, uint32_t error_len) {
    return wasm_runtime_load(wasm, len, error, error_len);
}

void *trial_instantiate(void *module, const HostCalls *calls, char *error, uint32_t error_len) {
    wasm_module_inst_t instance = wasm_runtime_instantiate(module, STACK_BYTES, 0, error, error_len);
    if (instance) wasm_runtime_set_custom_data(instance, (void *)calls);
    return instance;
}

int trial_call(void *instance, int32_t instruction_limit, int32_t *result, uint32_t *memory_bytes, char *error,
               uint32_t error_len) {
    wasm_exec_env_t env = wasm_runtime_create_exec_env(instance, STACK_BYTES);
    if (!env) {
        snprintf(error, error_len, "cannot create an execution environment");
        return -1;
    }
    wasm_runtime_set_instruction_count_limit(env, instruction_limit);
    int status = -1;
    wasm_function_inst_t draw = wasm_runtime_lookup_function(instance, "ot_draw");
    uint32_t argv[1] = {0};
    if (!draw) {
        snprintf(error, error_len, "no ot_draw export");
    } else if (wasm_runtime_call_wasm(env, draw, 0, argv)) {
        *result = (int32_t)argv[0];
        status = 0;
    } else {
        const char *reason = wasm_runtime_get_exception(instance);
        snprintf(error, error_len, "%s", reason ? reason : "unknown");
    }
    wasm_memory_inst_t memory = wasm_runtime_get_default_memory(instance);
    *memory_bytes = memory ? (uint32_t)(wasm_memory_get_cur_page_count(memory) * 65536) : 0;
    wasm_runtime_destroy_exec_env(env);
    return status;
}

void trial_destroy(void *instance) { wasm_runtime_deinstantiate(instance); }

void trial_unload(void *module) { wasm_runtime_unload(module); }
