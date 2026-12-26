/* Dedicated synthetic fixed-record writer, linked to the caller's libc.
 * No variables from the test record enter the eBPF program. */
extern long write(int, const void *, unsigned long);
__attribute__((visibility("default"), noinline))
int aos_append(int fd) {
    static const char row[] = "AOS054!\n";
    return write(fd, row, sizeof(row) - 1) == sizeof(row) - 1;
}
