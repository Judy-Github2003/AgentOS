#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>

static pthread_once_t resolve_once = PTHREAD_ONCE_INIT;
static int (*original_transform)(int);
static atomic_uint wrappers;

static void resolve_owned_symbol(void) {
    original_transform = (int (*)(int))dlsym(RTLD_NEXT, "agentos_owned_transform");
    if (!original_transform)
        abort();
}

unsigned agentos_preload_count(void) {
    return atomic_load_explicit(&wrappers, memory_order_relaxed);
}

int agentos_owned_transform(int value) {
    int incoming = errno;
    if (pthread_once(&resolve_once, resolve_owned_symbol) != 0)
        abort();
    errno = incoming;
    int result = original_transform(value);
    int returned = errno;
    atomic_fetch_add_explicit(&wrappers, 1, memory_order_relaxed);
    errno = returned;
    return result;
}
