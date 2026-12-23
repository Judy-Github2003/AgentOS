#include "probe-target.h"

__attribute__((noinline, visibility("default")))
uint64_t agentos_probe_target(uint64_t input) {
    return agentos_expected_value(input);
}
