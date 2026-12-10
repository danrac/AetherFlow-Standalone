#ifndef AETHERFLOW_CLOSE_FDS_H
#define AETHERFLOW_CLOSE_FDS_H

#include <dirent.h>
#include <errno.h>
#include <limits.h>
#include <stdlib.h>
#include <unistd.h>

/* Snapshot /dev/fd before closing so its own directory handle cannot perturb
   enumeration. Called at the start of a single-threaded helper process. */
static inline int afs_close_inherited_descriptors(void) {
    enum { MAX_INHERITED_DESCRIPTORS = 65536 };
    DIR *directory = opendir("/dev/fd");
    if (directory == NULL) return -1;
    int directory_fd = dirfd(directory);
    size_t count = 0;
    size_t capacity = 64;
    int *descriptors = malloc(capacity * sizeof(*descriptors));
    if (descriptors == NULL) {
        closedir(directory);
        return -1;
    }
    int result = 0;
    for (;;) {
        errno = 0;
        struct dirent *entry = readdir(directory);
        if (entry == NULL) {
            if (errno != 0) result = -1;
            break;
        }
        char *end = NULL;
        errno = 0;
        long descriptor = strtol(entry->d_name, &end, 10);
        if (errno == ERANGE) {
            result = -1;
            break;
        }
        if (end == entry->d_name || *end != '\0' || descriptor < 3 ||
            descriptor == directory_fd) {
            continue;
        }
        if (descriptor > INT_MAX || count == MAX_INHERITED_DESCRIPTORS) {
            result = -1;
            break;
        }
        if (count == capacity) {
            size_t next_capacity = capacity * 2;
            if (next_capacity > MAX_INHERITED_DESCRIPTORS) {
                next_capacity = MAX_INHERITED_DESCRIPTORS;
            }
            int *next = realloc(descriptors, next_capacity * sizeof(*descriptors));
            if (next == NULL) {
                result = -1;
                break;
            }
            descriptors = next;
            capacity = next_capacity;
        }
        descriptors[count++] = (int)descriptor;
    }
    if (closedir(directory) != 0) result = -1;
    for (size_t index = 0; index < count; ++index) {
        if (close(descriptors[index]) != 0) result = -1;
    }
    free(descriptors);
    return result;
}

#endif
