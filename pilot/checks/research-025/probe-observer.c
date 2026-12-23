#define _GNU_SOURCE
#include "probe-target.h"

#include <asm/perf_regs.h>
#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <linux/perf_event.h>
#include <signal.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define EVENT_CAP (AGENTOS_CALLS_PER_THREAD * 2)
#define FIXTURE_NAME "./agentos-probe-fixture"

struct perf_ring {
    int fd;
    size_t bytes;
    struct perf_event_mmap_page *meta;
    bool return_probe;
};

struct event {
    uint64_t timestamp;
    uint64_t value;
    bool returned;
};

static bool kernel_integer(const char *path, unsigned *result) {
    FILE *file = fopen(path, "r");
    if (!file)
        return false;
    bool ok = fscanf(file, "%u", result) == 1;
    fclose(file);
    return ok;
}

static int open_ring(struct perf_ring *ring, unsigned pmu, unsigned return_bit,
                     int tid, const char *path, uint64_t offset) {
    long page = sysconf(_SC_PAGESIZE);
    if (page <= 0)
        return -1;
    struct perf_event_attr attr = {
        .size = sizeof attr,
        .type = pmu,
        .config = ring->return_probe ? UINT64_C(1) << return_bit : 0,
        .config1 = (uintptr_t)path,
        .config2 = offset,
        .sample_period = 1,
        .sample_type = PERF_SAMPLE_TID | PERF_SAMPLE_TIME,
        .disabled = 1,
        .wakeup_events = 1,
        .use_clockid = 1,
        .clockid = CLOCK_MONOTONIC,
    };
    if (ring->return_probe) {
        attr.sample_type |= PERF_SAMPLE_REGS_USER;
        attr.sample_regs_user = UINT64_C(1) << PERF_REG_X86_AX;
    }
    ring->fd = syscall(SYS_perf_event_open, &attr, tid, -1, -1, PERF_FLAG_FD_CLOEXEC);
    if (ring->fd < 0)
        return -1;
    ring->bytes = (size_t)page * 9;
    void *mapping = mmap(NULL, ring->bytes, PROT_READ | PROT_WRITE, MAP_SHARED, ring->fd, 0);
    if (mapping == MAP_FAILED)
        return -1;
    ring->meta = mapping;
    return ioctl(ring->fd, PERF_EVENT_IOC_ENABLE, 0);
}

static void close_ring(struct perf_ring *ring) {
    if (ring->meta)
        munmap(ring->meta, ring->bytes);
    if (ring->fd >= 0)
        close(ring->fd);
}

static void read_circular(const char *ring, size_t bytes, uint64_t position,
                          void *destination, size_t count) {
    size_t start = position % bytes;
    size_t first = count < bytes - start ? count : bytes - start;
    memcpy(destination, ring + start, first);
    memcpy((char *)destination + first, ring, count - first);
}

static bool drain(struct perf_ring *ring, unsigned pid, unsigned tid,
                  struct event *events, unsigned *count, uint64_t *lost) {
    if (ioctl(ring->fd, PERF_EVENT_IOC_DISABLE, 0) != 0)
        return false;
    struct perf_event_mmap_page *meta = ring->meta;
    uint64_t head = __atomic_load_n(&meta->data_head, __ATOMIC_ACQUIRE);
    uint64_t tail = meta->data_tail;
    size_t bytes = meta->data_size;
    if (!bytes || meta->data_offset > ring->bytes || bytes > ring->bytes - meta->data_offset ||
        head < tail || head - tail > bytes)
        return false;
    const char *data = (const char *)meta + meta->data_offset;
    while (tail < head) {
        struct perf_event_header header;
        read_circular(data, bytes, tail, &header, sizeof header);
        if (header.size < sizeof header || header.size > head - tail)
            return false;
        uint64_t body = tail + sizeof header;
        if (header.type == PERF_RECORD_SAMPLE) {
            uint32_t task[2];
            uint64_t sample[3] = {0};
            unsigned fields = ring->return_probe ? 3 : 1;
            if (header.size != sizeof header + sizeof task + fields * sizeof sample[0] ||
                *count == EVENT_CAP)
                return false;
            read_circular(data, bytes, body, task, sizeof task);
            read_circular(data, bytes, body + sizeof task, sample, fields * sizeof sample[0]);
            if (task[0] != pid || task[1] != tid ||
                (ring->return_probe && sample[1] != PERF_SAMPLE_REGS_ABI_64))
                return false;
            events[(*count)++] = (struct event){sample[0], sample[2], ring->return_probe};
        } else if (header.type == PERF_RECORD_LOST || header.type == PERF_RECORD_LOST_SAMPLES) {
            uint64_t amount;
            size_t field = header.type == PERF_RECORD_LOST ? sizeof amount : 0;
            if (header.size < sizeof header + field + sizeof amount)
                return false;
            read_circular(data, bytes, body + field, &amount, sizeof amount);
            *lost += amount;
        }
        tail += header.size;
    }
    __atomic_store_n(&meta->data_tail, tail, __ATOMIC_RELEASE);
    return true;
}

static int event_order(const void *left, const void *right) {
    const struct event *a = left;
    const struct event *b = right;
    if (a->timestamp == b->timestamp)
        return (int)a->returned - (int)b->returned;
    return a->timestamp < b->timestamp ? -1 : 1;
}

static uint64_t start_ticks(int pid) {
    char proc_path[64], text[4096], *state, *cursor;
    snprintf(proc_path, sizeof proc_path, "/proc/%d/stat", pid);
    FILE *file = fopen(proc_path, "r");
    if (!file)
        return 0;
    bool read = fgets(text, sizeof text, file) != NULL;
    fclose(file);
    if (!read || !(state = strrchr(text, ')')))
        return 0;

    char *word = strtok_r(state + 1, " ", &cursor);
    for (unsigned field = 3; field < 22 && word; ++field)
        word = strtok_r(NULL, " ", &cursor);
    return word ? strtoull(word, NULL, 10) : 0;
}

static bool same_executable(const char *path, int pid) {
    char live[64];
    struct stat expected, actual;
    snprintf(live, sizeof live, "/proc/%d/exe", pid);
    return stat(path, &expected) == 0 && stat(live, &actual) == 0 &&
           expected.st_dev == actual.st_dev && expected.st_ino == actual.st_ino;
}

int main(int argc, char **argv) {
    if (argc != 3 || (strcmp(argv[1], "serial") != 0 && strcmp(argv[1], "parallel") != 0))
        return 2;
    unsigned threads = strcmp(argv[1], "serial") == 0 ? 1 : AGENTOS_MAX_THREADS;
    char *end;
    errno = 0;
    uint64_t offset = strtoull(argv[2], &end, 0);
    if (errno || *end || !offset)
        return 2;
    char *fixture = realpath(FIXTURE_NAME, NULL);
    if (!fixture)
        return 2;

    unsigned pmu, return_bit;
    FILE *format = fopen("/sys/bus/event_source/devices/uprobe/format/retprobe", "r");
    if (!format || fscanf(format, "config:%u", &return_bit) != 1 || return_bit >= 64 ||
        !kernel_integer("/sys/bus/event_source/devices/uprobe/type", &pmu)) {
        fprintf(stderr, "dynamic Uprobe PMU unavailable\n");
        if (format)
            fclose(format);
        free(fixture);
        return 77;
    }
    fclose(format);

    int request[2], response[2];
    if (pipe2(request, O_CLOEXEC) != 0 || pipe2(response, O_CLOEXEC) != 0)
        return 2;
    pid_t pid = fork();
    if (pid == 0) {
        if (dup2(request[0], STDIN_FILENO) < 0 || dup2(response[1], STDOUT_FILENO) < 0)
            _exit(126);
        execl(fixture, fixture, argv[1], (char *)NULL);
        _exit(127);
    }
    if (pid < 0)
        return 2;
    close(request[0]);
    close(response[1]);

    struct perf_ring rings[AGENTOS_MAX_THREADS][2] = {0};
    int tids[AGENTOS_MAX_THREADS] = {0};
    bool assigned[AGENTOS_MAX_THREADS] = {0};
    for (unsigned slot = 0; slot < threads; ++slot) {
        rings[slot][0].fd = -1;
        rings[slot][1].fd = -1;
        rings[slot][1].return_probe = true;
    }

    FILE *output = fdopen(response[0], "r");
    bool child_waited = false;
    int exit_code = 1;
    unsigned slot, records = 0;
    char line[256];
    if (!output)
        goto cleanup;
    for (unsigned i = 0; i < threads; ++i) {
        int tid;
        if (!fgets(line, sizeof line, output) ||
            sscanf(line, "ready %u %d", &slot, &tid) != 2 ||
            slot >= threads || assigned[slot] || tid <= 0)
            goto cleanup;
        assigned[slot] = true;
        tids[slot] = tid;
    }
    uint64_t ticks = start_ticks(pid);
    if (!ticks || !same_executable(fixture, pid))
        goto cleanup;
    printf("identity pid=%d start_ticks=%" PRIu64 " path=%s symbol=agentos_probe_target offset=%#" PRIx64
           " pmu=%u retprobe_bit=%u\n", pid, ticks, fixture, offset, pmu, return_bit);
    for (slot = 0; slot < threads; ++slot) {
        char worker[64];
        snprintf(worker, sizeof worker, "/proc/%d/task/%d", pid, tids[slot]);
        if (access(worker, F_OK) != 0)
            goto cleanup;
        for (unsigned probe = 0; probe < 2; ++probe) {
            if (open_ring(&rings[slot][probe], pmu, return_bit, tids[slot], fixture, offset) != 0) {
                fprintf(stderr, "%s event open/map failed for owned tid %d: %s\n",
                        probe ? "return" : "entry", tids[slot], strerror(errno));
                exit_code = 77;
                goto cleanup;
            }
        }
    }

    if (write(request[1], "G", 1) != 1)
        goto cleanup;
    while (fgets(line, sizeof line, output)) {
        fputs(line, stdout);
        ++records;
    }
    int status;
    if (waitpid(pid, &status, 0) != pid)
        goto cleanup;
    child_waited = true;
    if (!WIFEXITED(status) || WEXITSTATUS(status) != 0 ||
        records != threads * AGENTOS_CALLS_PER_THREAD)
        goto cleanup;

    uint64_t lost = 0;
    for (slot = 0; slot < threads; ++slot) {
        struct event events[EVENT_CAP];
        unsigned count = 0;
        if (!drain(&rings[slot][0], (unsigned)pid, (unsigned)tids[slot], events, &count, &lost) ||
            !drain(&rings[slot][1], (unsigned)pid, (unsigned)tids[slot], events, &count, &lost) ||
            count != EVENT_CAP)
            goto cleanup;
        qsort(events, count, sizeof *events, event_order);
        for (unsigned i = 0; i < count; ++i) {
            const struct event *e = &events[i];
            printf("event tid=%d seq=%u monotonic_ns=%" PRIu64 " %s",
                   tids[slot], i + 1, e->timestamp, e->returned ? "return" : "entry");
            if (e->returned)
                printf(" ax=%" PRIu64, e->value);
            putchar('\n');
            if ((i > 0 && e->timestamp <= events[i - 1].timestamp) ||
                e->returned != ((i % 2) == 1) ||
                (e->returned && e->value != agentos_expected_value(100u * slot + i / 2u)))
                goto cleanup;
        }
        printf("worker slot=%u tid=%d expected=%u entry=%u return=%u\n",
               slot, tids[slot], AGENTOS_CALLS_PER_THREAD, count / 2, count / 2);
    }
    printf("summary threads=%u entry=%u return=%u lost=%" PRIu64 " fixture_exit=0\n",
           threads, records, records, lost);
    exit_code = lost ? 1 : 0;

cleanup:
    close(request[1]);
    if (!child_waited) {
        kill(pid, SIGTERM);
        waitpid(pid, NULL, 0);
    }
    if (output)
        fclose(output);
    else
        close(response[0]);
    for (slot = 0; slot < threads; ++slot) {
        close_ring(&rings[slot][0]);
        close_ring(&rings[slot][1]);
    }
    free(fixture);
    printf("cleanup inherited_children=0 perf_fds=closed fixture_reaped=1\n");
    return exit_code;
}
