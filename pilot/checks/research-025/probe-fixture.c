#define _GNU_SOURCE
#include "probe-target.h"

#include <inttypes.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

static pthread_barrier_t start;

struct worker {
    unsigned slot;
    unsigned mismatches;
};

static void *work(void *argument) {
    struct worker *worker = argument;
    printf("ready %u %ld\n", worker->slot, syscall(SYS_gettid));
    pthread_barrier_wait(&start);
    for (uint64_t step = 0; step < AGENTOS_CALLS_PER_THREAD; ++step) {
        uint64_t input = 100u * worker->slot + step;
        uint64_t actual = agentos_probe_target(input);
        printf("result %u %" PRIu64 " %" PRIu64 "\n", worker->slot, input, actual);
        worker->mismatches += actual != agentos_expected_value(input);
    }
    return NULL;
}

int main(int argc, char **argv) {
    unsigned thread_count;
    if (argc == 2 && strcmp(argv[1], "serial") == 0)
        thread_count = 1;
    else if (argc == 2 && strcmp(argv[1], "parallel") == 0)
        thread_count = AGENTOS_MAX_THREADS;
    else
        return 2;

    setvbuf(stdout, NULL, _IOLBF, 0);
    pthread_t threads[AGENTOS_MAX_THREADS];
    struct worker workers[AGENTOS_MAX_THREADS] = {0};
    if (pthread_barrier_init(&start, NULL, thread_count + 1) != 0)
        return 3;

    for (unsigned slot = 0; slot < thread_count; ++slot) {
        workers[slot].slot = slot;
        if (pthread_create(&threads[slot], NULL, work, &workers[slot]) != 0)
            return 4;
    }
    if (getchar() != 'G') {
        fprintf(stderr, "owned fixture gate closed\n");
        return 5;
    }
    pthread_barrier_wait(&start);
    unsigned mismatches = 0;
    for (unsigned slot = 0; slot < thread_count; ++slot) {
        if (pthread_join(threads[slot], NULL) != 0)
            return 6;
        mismatches += workers[slot].mismatches;
    }
    pthread_barrier_destroy(&start);
    return mismatches ? 7 : 0;
}
