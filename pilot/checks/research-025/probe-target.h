#ifndef AGENTOS_OWNED_PROBE_TARGET_H
#define AGENTOS_OWNED_PROBE_TARGET_H

#include <stdint.h>

#define AGENTOS_CALLS_PER_THREAD 12
#define AGENTOS_MAX_THREADS 4

static inline uint64_t agentos_expected_value(uint64_t input) {
    return (input * 17u) ^ 0xA05u;
}

uint64_t agentos_probe_target(uint64_t input);

#endif
