#include <dlfcn.h>
#include <errno.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>

extern int agentos_owned_transform(int value);

struct outcome {
    unsigned errors;
};

static void *run(void *opaque) {
    struct outcome *outcome = opaque;
    for (int i = 0; i < 16; ++i) {
        errno = EAGAIN;
        int good = agentos_owned_transform(i);
        if (good != 2 * i + 3 || errno != EAGAIN)
            ++outcome->errors;
        errno = EAGAIN;
        int bad = agentos_owned_transform(-i - 1);
        if (bad != -1 || errno != ERANGE)
            ++outcome->errors;
    }
    return NULL;
}

int main(int argc, char **argv) {
    if (argc != 2 || (strcmp(argv[1], "wrapped") != 0 && strcmp(argv[1], "baseline") != 0))
        return 2;
    bool wrapped = strcmp(argv[1], "wrapped") == 0;
    pthread_t workers[4];
    struct outcome outcomes[4] = {0};
    for (unsigned i = 0; i < 4; ++i) {
        if (pthread_create(&workers[i], NULL, run, &outcomes[i]) != 0)
            return 3;
    }
    unsigned errors = 0;
    for (unsigned i = 0; i < 4; ++i) {
        if (pthread_join(workers[i], NULL) != 0)
            return 4;
        errors += outcomes[i].errors;
    }
    unsigned (*count)(void) = (unsigned (*)(void))dlsym(RTLD_DEFAULT, "agentos_preload_count");
    unsigned observed = count ? count() : 0;
    printf("threads=4 calls=128 observed=%u return_or_errno_errors=%u wrapped=%d\n",
           observed, errors, wrapped);
    return errors || (wrapped ? count == NULL || observed != 128 : count != NULL);
}
