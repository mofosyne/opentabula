#pragma once
#include <stddef.h>
#include <stdint.h>

typedef struct {
    char error[160];
    size_t peak_memory;
    size_t leaked; /* left after the VM was deleted; dropped anyway */
    uint32_t instructions;
} ot_berry_report;

/* Runs `render(ctx)` from `script` in a fresh VM. 0: drawn; 1: the script failed
 * (report->error says why); 2: stopped by a limit. */
int ot_berry_run(const char *script, int len, void *ctx, size_t memory_limit, uint32_t instruction_limit,
                 ot_berry_report *report);
