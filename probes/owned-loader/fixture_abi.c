/* This object is linked into the owned executable. Ordinary libc callers
 * and each deliberately versioned fixture call use separate ELF imports. */
#define _POSIX_C_SOURCE 200809L
#include <fcntl.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>

extern int lab_openat(int, const char *, int, ...);
extern ssize_t lab_read(int, void *, size_t);
extern ssize_t lab_write(int, const void *, size_t);
extern int lab_connect(int, const struct sockaddr *, socklen_t);
__asm__(".symver lab_openat,openat@AGENTOS_OWNED_P0");
__asm__(".symver lab_read,read@AGENTOS_OWNED_P0");
__asm__(".symver lab_write,write@AGENTOS_OWNED_P0");
__asm__(".symver lab_connect,connect@AGENTOS_OWNED_P0");

int agentos_owned_real_open(int dir, const char *path, int flags, int with_mode, mode_t mode) {
    if (with_mode) return openat(dir, path, flags, mode);
    return openat(dir, path, flags);
}
ssize_t agentos_owned_real_read(int fd, void *p, size_t n) { return read(fd, p, n); }
ssize_t agentos_owned_real_write(int fd, const void *p, size_t n) { return write(fd, p, n); }
int agentos_owned_real_connect(int fd, const struct sockaddr *p, socklen_t n) { return connect(fd, p, n); }

int owned_create(const char *p) { return lab_openat(AT_FDCWD, p, O_CREAT|O_EXCL|O_WRONLY|O_CLOEXEC, (mode_t)0600); }
int owned_reopen(const char *p) { return lab_openat(AT_FDCWD, p, O_RDONLY|O_CLOEXEC); }
ssize_t owned_read(int fd, void *p, size_t n) { return lab_read(fd, p, n); }
ssize_t owned_write(int fd, const void *p, size_t n) { return lab_write(fd, p, n); }
int owned_socket(void) { return socket(AF_INET, SOCK_STREAM|SOCK_CLOEXEC, 0); }
int owned_connect_loopback(int fd, unsigned short port) {
    struct sockaddr_in local = {.sin_family = AF_INET, .sin_port = htons(port), .sin_addr = {.s_addr = htonl(INADDR_LOOPBACK)}};
    return lab_connect(fd, (const struct sockaddr *)&local, sizeof local);
}
