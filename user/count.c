// Freestanding C program linked against libmew, with no host CRT or libc.
#include "mew.h"

void _start(void) {
    char buf[128];
    int fd = open("disk/CHAIN.TXT", O_RDONLY);
    if (fd < 0) {
        write(2, "count: open failed\n", 19);
        _exit(1);
    }
    unsigned size = 0;
    ssize_t n;
    while ((n = read(fd, buf, sizeof buf)) > 0)
        size += n;
    if (close(fd) || n < 0)
        _exit(1);
    char digits[12];
    int i = sizeof digits;
    do {
        digits[--i] = '0' + size % 10;
        size /= 10;
    } while (size);
    write(1, digits + i, sizeof digits - i);
    write(1, " bytes in CHAIN.TXT\n", 20);
    _exit(0);
}
