#include "frida-gum.h"
#include "probe-target.h"

#include <inttypes.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct module_test {
    unsigned count;
    bool contains_fixture;
};

struct hook_test {
    uint64_t input;
    unsigned entry;
    unsigned leave;
    unsigned mismatches;
};

static gboolean visit_module(GumModule *module, gpointer opaque) {
    struct module_test *test = opaque;
    const gchar *name = gum_module_get_name(module);
    ++test->count;
    if (g_strcmp0(name, "agentos-gum-fixture") == 0)
        test->contains_fixture = true;
    return TRUE;
}

static void on_enter(GumInvocationContext *context, gpointer opaque) {
    struct hook_test *test = opaque;
    test->input = (uintptr_t)gum_invocation_context_get_nth_argument(context, 0);
    ++test->entry;
}

static void on_leave(GumInvocationContext *context, gpointer opaque) {
    struct hook_test *test = opaque;
    uint64_t actual = (uintptr_t)gum_invocation_context_get_return_value(context);
    test->mismatches += actual != agentos_expected_value(test->input);
    ++test->leave;
}

int main(int argc, char **argv) {
    bool active_exit = argc == 2 && strcmp(argv[1], "exit-with-hook") == 0;
    if (!active_exit && argc != 1)
        return 2;
    gum_init_embedded();
    struct module_test modules = {0};
    gum_process_enumerate_modules(visit_module, &modules);
    printf("own_modules=%u includes_fixture=%d\n", modules.count, modules.contains_fixture);
    if (!modules.contains_fixture)
        return 3;

    GumInterceptor *interceptor = gum_interceptor_obtain();
    struct hook_test hook = {0};
    GumInvocationListener *listener = gum_make_call_listener(on_enter, on_leave, &hook, NULL);
    for (unsigned round = 0; round < 3; ++round) {
        unsigned entry = hook.entry, leave = hook.leave;
        if (gum_interceptor_attach(interceptor, (gpointer)agentos_probe_target, listener,
                                   NULL, GUM_ATTACH_FLAGS_NONE) != GUM_ATTACH_OK)
            return 4;
        for (uint64_t i = 0; i < 8; ++i) {
            uint64_t input = 100u * round + i;
            if (agentos_probe_target(input) != agentos_expected_value(input))
                return 5;
        }
        if (hook.entry != entry + 8 || hook.leave != leave + 8 || hook.mismatches)
            return 6;
        printf("round=%u hooked=%u entry=%u leave=%u mismatches=%u\n",
               round + 1, 8u, hook.entry - entry, hook.leave - leave, hook.mismatches);
        if (active_exit) {
            // Test owned target exit with its local Interceptor still armed.
            puts("owned_target_exit_with_hook expected_exit=0");
            fflush(stdout);
            _Exit(0);
        }
        gum_interceptor_detach(interceptor, listener);
        if (!gum_interceptor_flush(interceptor))
            return 7;
        uint64_t unhooked = UINT64_C(1000) + round;
        if (agentos_probe_target(unhooked) != agentos_expected_value(unhooked) ||
            hook.entry != entry + 8 || hook.leave != leave + 8)
            return 8;
        printf("round=%u detached=1 continued=1 late_callbacks=0\n", round + 1);
    }
    g_object_unref(listener);
    g_object_unref(interceptor);
    gum_deinit_embedded();
    printf("summary rounds=3 entry=%u leave=%u target_exit=0\n", hook.entry, hook.leave);
    return 0;
}
