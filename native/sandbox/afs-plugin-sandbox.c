#define _DARWIN_C_SOURCE
#include <limits.h>
#include <mach-o/dyld.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "close_fds.h"

/*
 * Signed macOS App Sandbox worker supervisor. This binary is an independent
 * sandbox root; the fixed bundled CPython executable inherits its static
 * entitlements. It accepts only enrolled, first-party frame worker IDs.
 */
#define PYTHON_VERSION "3.14"

typedef struct {
    const char *plugin_id;
    const char *package_dir;
    const char *script;
    const char *worker_argument;
} WorkerSpec;

#include "workers_generated.h"

static const WorkerSpec WORKERS[] = AETHERFLOW_SANDBOX_WORKERS;

static int contents_directory(char *out, size_t out_size) {
    uint32_t executable_size = PATH_MAX;
    char dyld_path[PATH_MAX];
    if (_NSGetExecutablePath(dyld_path, &executable_size) != 0) return -1;
    char executable[PATH_MAX];
    if (realpath(dyld_path, executable) == NULL) return -1;
    char *slash = strrchr(executable, '/');
    if (slash == NULL) return -1;
    *slash = '\0'; /* Contents/MacOS */
    slash = strrchr(executable, '/');
    if (slash == NULL) return -1;
    *slash = '\0'; /* helper app Contents */
    if (snprintf(out, out_size, "%s", executable) >= (int)out_size) return -1;
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fputs("sandbox worker requires one enrolled plugin ID\n", stderr);
        return 64;
    }

    const WorkerSpec *worker = NULL;
    for (size_t i = 0; i < AETHERFLOW_SANDBOX_WORKER_COUNT; ++i) {
        if (strcmp(argv[1], WORKERS[i].plugin_id) == 0) {
            worker = &WORKERS[i];
            break;
        }
    }
    if (worker == NULL) {
        fputs("plugin is not enrolled for App Sandbox execution\n", stderr);
        return 65;
    }

    char contents[PATH_MAX];
    char python[PATH_MAX];
    char stdlib[PATH_MAX];
    char dynload[PATH_MAX];
    char script[PATH_MAX];
    if (contents_directory(contents, sizeof(contents)) != 0 ||
        snprintf(python, sizeof(python),
                 "%s/Frameworks/Python.framework/Versions/%s/Resources/Python.app/Contents/MacOS/Python",
                 contents, PYTHON_VERSION) >= (int)sizeof(python) ||
        snprintf(stdlib, sizeof(stdlib),
                 "%s/Frameworks/Python.framework/Versions/%s/lib/python%s",
                 contents, PYTHON_VERSION, PYTHON_VERSION) >= (int)sizeof(stdlib) ||
        snprintf(dynload, sizeof(dynload), "%s/lib-dynload", stdlib) >= (int)sizeof(dynload) ||
        snprintf(script, sizeof(script), "%s/Resources/Effects/%s/%s",
                 contents, worker->package_dir, worker->script) >= (int)sizeof(script)) {
        fputs("sandbox worker bundle paths are invalid\n", stderr);
        return 66;
    }

    /* Snapshot and close inherited descriptors before exec, including those
       above a lowered soft RLIMIT_NOFILE. */
    if (afs_close_inherited_descriptors() != 0) {
        fputs("cannot close inherited file descriptors\n", stderr);
        return 67;
    }

    /* -I ignores ambient Python variables; -S disables site and user packages.
       Only this copied stdlib, its extension modules, and enrolled script are
       added to the isolated interpreter path. */
    const char *bootstrap =
        "import sys; stdlib,dynload,script=sys.argv[1:4]; "
        "args=sys.argv[4:]; sys.path[:]=[stdlib,dynload]; "
        "sys.argv=[script,*args]; import runpy; "
        "runpy.run_path(script,run_name='__main__')";
    char *python_argv[] = {
        python, "-I", "-S", "-c", (char *)bootstrap,
        stdlib, dynload, script, NULL, NULL
    };
    if (worker->worker_argument[0] != '\0') {
        python_argv[8] = (char *)worker->worker_argument;
    }
    char *empty_environment[] = {NULL};
    execve(python, python_argv, empty_environment);
    perror("start bundled sandboxed Python");
    return 127;
}
