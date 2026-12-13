// This temporary array has no pins or program attachments. Closing its only
// descriptor destroys the map even if this process exits on an error path.
#define _GNU_SOURCE
#include <errno.h>
#include <linux/bpf.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <unistd.h>

static int fail(const char *stage) {
    int saved_errno = errno;
    perror(stage);
    if (saved_errno == EPERM || saved_errno == EACCES) return 77;
    if (saved_errno == ENOSYS || saved_errno == EOPNOTSUPP) return 78;
    return 1;
}

int main(void) {
    uint32_t key = 0;
    uint32_t value = 2601;
    union bpf_attr create = {
        .map_type = BPF_MAP_TYPE_ARRAY,
        .max_entries = 1,
        .key_size = sizeof(key),
        .value_size = sizeof(value),
    };
    int fd = syscall(SYS_bpf, BPF_MAP_CREATE, &create, sizeof(create));
    if (fd < 0) return fail("create");

    union bpf_attr entry = {
        .map_fd = fd,
        .key = (uintptr_t)&key,
        .value = (uintptr_t)&value,
    };
    if (syscall(SYS_bpf, BPF_MAP_UPDATE_ELEM, &entry, sizeof(entry)) < 0)
        return fail("write");
    value = 0;
    if (syscall(SYS_bpf, BPF_MAP_LOOKUP_ELEM, &entry, sizeof(entry)) < 0)
        return fail("read");
    if (close(fd) != 0) return fail("close");
    return value == 2601 ? 0 : 1;
}
