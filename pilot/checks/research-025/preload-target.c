#include <errno.h>

int agentos_owned_transform(int value) {
    if (value < 0) {
        errno = ERANGE;
        return -1;
    }
    return value * 2 + 3;
}
