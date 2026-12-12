// Fixed launcher for the notarizable caption runtime; never consult PATH/Python.
#include <mach-o/dyld.h>
#include <errno.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    char executable[PATH_MAX], resolved[PATH_MAX], worker[PATH_MAX];
    uint32_t capacity = sizeof(executable);
    if (_NSGetExecutablePath(executable, &capacity) != 0 || !realpath(executable, resolved)) {
        fputs("Caption runtime executable path is unavailable\n", stderr);
        return 72;
    }
    char *slash = strrchr(resolved, '/');
    if (!slash) return 72;
    *slash = '\0';
    slash = strrchr(resolved, '/');
    if (!slash) return 72;
    *slash = '\0';
    int length = snprintf(worker, sizeof(worker), "%s/Resources/runtime/afs-language", resolved);
    if (length < 0 || (size_t)length >= sizeof(worker)) return 72;
    char **arguments = calloc((size_t)argc + 1, sizeof(char *));
    if (!arguments) return 71;
    arguments[0] = worker;
    for (int i = 1; i < argc; i++) arguments[i] = argv[i];
    execv(worker, arguments);
    fprintf(stderr, "Could not launch bundled caption worker: %s\n", strerror(errno));
    free(arguments);
    return 71;
}
