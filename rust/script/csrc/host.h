#pragma once
#include <stddef.h>
#include <stdint.h>

typedef struct {
    int64_t local_time; /* seconds since 1970 in local time; 0 = clock not set */
    float battery_volts;
    int battery_percent; /* -1 = unknown */
    int width, height;   /* the drawing area: 800 x 480, or a widget's box */
} ot_script_context;

typedef struct {
    size_t memory_bytes;
    long instructions;
    uint32_t milliseconds;
} ot_script_limits;

typedef struct {
    int ok;
    char error[256];
    size_t peak_memory;
    uint32_t milliseconds;
} ot_script_result;

enum { OT_RUN_DRAW = 0, OT_RUN_FETCH = 1, OT_RUN_REQUEST = 2 };

/* Runs `render(ctx)` (OT_RUN_DRAW), `fetch(ctx)` (OT_RUN_FETCH) or `handle(req, ctx)`
 * (OT_RUN_REQUEST) from the script; returns result->ok. A draw run has the draw API and
 * the slots; a fetch run has `data` and `http` instead and cannot draw; a request run (a
 * page app answering a request) has `data` and no network, and returns its answer, a table. With `libraries` nonzero the script
 * gets require(name), served by ot_library. */
int ot_script_run(const char *source, size_t len, const char *name, void *ctx, const ot_script_context *context,
                  const ot_script_limits *limits, int libraries, int mode, ot_script_result *result);
