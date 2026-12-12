#define _DARWIN_C_SOURCE
#include <limits.h>
#include <mach-o/dyld.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
/* Only launch the adjacent private frozen runtime; never resolve PATH/Python. */
int main(int argc, char **argv) {
    (void)argc;
    char executable[PATH_MAX], resolved[PATH_MAX], target[PATH_MAX];
    uint32_t length = sizeof(executable);
    if (_NSGetExecutablePath(executable, &length) || !realpath(executable, resolved)) return 65;
    char *slash = strrchr(resolved, '/'); if (!slash) return 65; *slash = 0;
    slash = strrchr(resolved, '/'); if (!slash) return 65; *slash = 0;
    if (snprintf(target, sizeof(target), "%s/Resources/runtime/afs-flux-runtime", resolved) >= (int)sizeof(target)) return 65;
    argv[0] = target;
    execv(target, argv);
    perror("Start private FLUX runtime");
    return 127;
}
