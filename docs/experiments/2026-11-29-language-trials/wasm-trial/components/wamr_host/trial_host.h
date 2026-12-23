// A small C interface over WAMR, so the Rust side is the same on the PC and the
// board. The module's imports ("ot") end in the HostCalls functions.
#pragma once

#include <stdint.h>

typedef struct HostCalls {
    void *ctx;
    void (*clear)(void *, int32_t color);
    void (*rect)(void *, int32_t x, int32_t y, int32_t w, int32_t h, int32_t color, int32_t fill);
    void (*line)(void *, int32_t x0, int32_t y0, int32_t x1, int32_t y1, int32_t width, int32_t color);
    void (*circle)(void *, int32_t x, int32_t y, int32_t r, int32_t color, int32_t fill);
    void (*polygon)(void *, const int32_t *points, int32_t pairs, int32_t color);
    int32_t (*text)(void *, int32_t x, int32_t y, const uint8_t *s, int32_t len, int32_t font, int32_t align,
                    int32_t max_w, int32_t color);
    int32_t (*text_width)(void *, const uint8_t *s, int32_t len, int32_t font);
    int32_t (*file)(void *, const uint8_t *name, int32_t name_len, uint8_t *buf, int32_t cap);
    int32_t (*slot)(void *, const uint8_t *name, int32_t name_len, uint8_t *buf, int32_t cap);
    void (*log)(void *, const uint8_t *s, int32_t len);
    int64_t (*local_time)(void *);
    int32_t (*battery_percent)(void *);
    int32_t (*battery_mv)(void *);
} HostCalls;

int trial_init(void);  // once, from the thread that will run modules
// `wasm` is changed by the runtime and must outlive the module.
void *trial_load(uint8_t *wasm, uint32_t len, char *error, uint32_t error_len);
// A fresh instance, as every run gets. `calls` must outlive it.
void *trial_instantiate(void *module, const HostCalls *calls, char *error, uint32_t error_len);
// Calls ot_draw. Returns 0 with its result, or -1 with the runtime's reason.
int trial_call(void *instance, int32_t instruction_limit, int32_t *result, uint32_t *memory_bytes, char *error,
               uint32_t error_len);
void trial_destroy(void *instance);
void trial_unload(void *module);
