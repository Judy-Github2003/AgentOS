/* This test DSO needs the executable's four forwarding functions and counter.
 * Only non-default, fixture-private ELF symbol versions are exported. */
#define _POSIX_C_SOURCE 200809L
#include <fcntl.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <sys/types.h>

extern uint32_t agentos_owned_loader_cookie(void);
extern void agentos_owned_loader_count(unsigned);
extern int agentos_owned_real_open(int, const char *, int, int, mode_t);
extern ssize_t agentos_owned_real_read(int, void *, size_t);
extern ssize_t agentos_owned_real_write(int, const void *, size_t);
extern int agentos_owned_real_connect(int, const struct sockaddr *, socklen_t);

__attribute__((constructor)) static void require_fixture(void) {
    if (agentos_owned_loader_cookie() != UINT32_C(0xa65050f1)) abort();
}

static inline void count(unsigned slot) {
#ifdef OWNED_COUNT
    agentos_owned_loader_count(slot);
#else
    (void)slot;
#endif
}

int fixture_openat(int dir, const char *path, int flags, ...) {
    const int with_mode = __OPEN_NEEDS_MODE(flags); /* glibc's openat ABI rule */
    mode_t mode = 0;
    if (with_mode) {
        va_list args;
        va_start(args, flags);
        mode = va_arg(args, mode_t);
        va_end(args);
    }
    count(0);
    return agentos_owned_real_open(dir, path, flags, with_mode, mode);
}

ssize_t fixture_read(int fd, void *buf, size_t len) {
    count(1);
    return agentos_owned_real_read(fd, buf, len);
}

ssize_t fixture_write(int fd, const void *buf, size_t len) {
    count(2);
    return agentos_owned_real_write(fd, buf, len);
}

int fixture_connect(int fd, const struct sockaddr *addr, socklen_t len) {
    count(3);
    return agentos_owned_real_connect(fd, addr, len);
}

__asm__(".symver fixture_openat,openat@AGENTOS_OWNED_P0");
__asm__(".symver fixture_read,read@AGENTOS_OWNED_P0");
__asm__(".symver fixture_write,write@AGENTOS_OWNED_P0");
__asm__(".symver fixture_connect,connect@AGENTOS_OWNED_P0");
