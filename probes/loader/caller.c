/* Independent C caller for the lab-owned Rust ABI, targeting glibc. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

extern uint32_t agentos_lab_loader_value(uint32_t input);

int main(void) {
    Dl_info provider;
    if (!dladdr((void *)agentos_lab_loader_value, &provider) || !provider.dli_fname)
        return 1;

    const uint32_t inputs[] = {2, 4, 7};
    const uint32_t expected[] = {7, 13, 22};
    for (size_t i = 0; i < 3; ++i) {
        if (agentos_lab_loader_value(inputs[i]) != expected[i])
            return 2;
    }

    const char *slash = strrchr(provider.dli_fname, '/');
    printf("provider=%s calls=3 verified=3\n", slash ? slash + 1 : provider.dli_fname);
    return 0;
}
