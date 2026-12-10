#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/resource.h>
#include <unistd.h>

#include "close_fds.h"

int main(void) {
    struct rlimit original;
    if (getrlimit(RLIMIT_NOFILE, &original) != 0 ||
        (original.rlim_max != RLIM_INFINITY && original.rlim_max <= 4096)) {
        fputs("FD_CLOSE_CANARY=UNSUPPORTED_LIMIT\n", stderr);
        return 77;
    }

    rlim_t raised_soft = original.rlim_cur;
    if (raised_soft <= 4096) raised_soft = 8192;
    if (original.rlim_max != RLIM_INFINITY && raised_soft > original.rlim_max) {
        fputs("FD_CLOSE_CANARY=UNSUPPORTED_LIMIT\n", stderr);
        return 77;
    }
    struct rlimit raised = {.rlim_cur = raised_soft, .rlim_max = original.rlim_max};
    if (setrlimit(RLIMIT_NOFILE, &raised) != 0) return 1;

    int source = open("/dev/null", O_RDONLY);
    if (source < 0) return 2;
    int high_fd = fcntl(source, F_DUPFD, 4096);
    close(source);
    if (high_fd < 4096) return 3;
    if (fcntl(high_fd, F_SETFD, 0) != 0) return 4;

    struct rlimit lowered = {.rlim_cur = 256, .rlim_max = original.rlim_max};
    if (setrlimit(RLIMIT_NOFILE, &lowered) != 0) return 5;
    if (fcntl(high_fd, F_GETFD) < 0) return 6;

    afs_close_inherited_descriptors();
    errno = 0;
    int closed = fcntl(high_fd, F_GETFD) == -1 && errno == EBADF;
    if (setrlimit(RLIMIT_NOFILE, &original) != 0) return 7;
    if (!closed) {
        fputs("FD_CLOSE_CANARY=FAIL\n", stderr);
        return 8;
    }
    puts("FD_CLOSE_CANARY=PASS high_fd=4096 soft_limit=256");
    return 0;
}
