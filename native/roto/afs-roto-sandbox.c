#define _DARWIN_C_SOURCE
#include <limits.h>
#include <mach-o/dyld.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "../sandbox/close_fds.h"

/* Separate App Sandbox root for the fixed MPS-only Roto broker runtime. */
static int helper_contents(char *output, size_t output_size) {
    uint32_t path_size = PATH_MAX;
    char dyld_path[PATH_MAX];
    char executable[PATH_MAX];
    if (_NSGetExecutablePath(dyld_path, &path_size) != 0 ||
        realpath(dyld_path, executable) == NULL) {
        return -1;
    }
    char *slash = strrchr(executable, '/');
    if (slash == NULL) return -1;
    *slash = '\0'; /* Contents/MacOS */
    slash = strrchr(executable, '/');
    if (slash == NULL) return -1;
    *slash = '\0'; /* helper app Contents */
    return snprintf(output, output_size, "%s", executable) >= (int)output_size ? -1 : 0;
}

int main(int argc, char **argv) {
    fputs("ROTO_SANDBOX_STAGE=entry\n", stderr);
    fflush(stderr);
    int mps_probe = argc == 2 && strcmp(argv[1], "--mps-probe") == 0;
    int external_model = argc == 2 && strcmp(argv[1], "--external-model") == 0;
    if (argc > 2 || (argc == 2 && !mps_probe && !external_model)) {
        fputs("Roto sandbox helper accepts only its fixed GPU probe or checkpoint transport mode\n", stderr);
        return 64;
    }
    char contents[PATH_MAX];
    char worker[PATH_MAX];
    char model[PATH_MAX];
    char temporary[PATH_MAX];
    if (helper_contents(contents, sizeof(contents)) != 0 ||
        snprintf(worker, sizeof(worker), "%s/Resources/afs-roto/afs-roto", contents) >= (int)sizeof(worker) ||
        snprintf(model, sizeof(model), "%s/Resources/roto-model/sam2.1_hiera_small.pt", contents) >= (int)sizeof(model)) {
        fputs("Roto sandbox bundle paths are invalid\n", stderr);
        return 65;
    }
    fputs("ROTO_SANDBOX_STAGE=paths\n", stderr);
    size_t temp_length = confstr(_CS_DARWIN_USER_TEMP_DIR, temporary, sizeof(temporary));
    if (temp_length == 0 || temp_length > sizeof(temporary) || temporary[0] != '/') {
        fputs("Roto sandbox temporary directory is unavailable\n", stderr);
        return 66;
    }
    fputs("ROTO_SANDBOX_STAGE=tempdir\n", stderr);
    if (access(worker, X_OK) != 0 || (!mps_probe && !external_model && access(model, R_OK) != 0)) {
        fputs("Roto sandbox runtime resources are unavailable\n", stderr);
        return 67;
    }

    /* Snapshot and close inherited descriptors before exec, including those
       above a lowered soft RLIMIT_NOFILE. */
    if (afs_close_inherited_descriptors() != 0) {
        fputs("Roto helper could not close inherited descriptors\n", stderr);
        return 69;
    }
    fputs("ROTO_SANDBOX_STAGE=exec\n", stderr);
    fflush(stderr);
    char *const arguments[] = {
        worker, mps_probe ? "--mps-probe" : (external_model ? "--stdio-broker-v3-external" : "--stdio-broker-v3"), NULL
    };
    char model_env[PATH_MAX + 32];
    char temp_env[PATH_MAX + 16];
    if (snprintf(model_env, sizeof(model_env), "AFS_ROTO_MODEL_RESOURCE=%s", model) >= (int)sizeof(model_env) ||
        snprintf(temp_env, sizeof(temp_env), "TMPDIR=%s", temporary) >= (int)sizeof(temp_env)) {
        return 68;
    }
    char *const environment[] = {
        model_env,
        temp_env,
        "OMP_NUM_THREADS=1",
        "KMP_BLOCKTIME=0",
        "PYTORCH_ENABLE_MPS_FALLBACK=0",
        "NUMBA_DISABLE_JIT=1",
        NULL,
    };
    execve(worker, arguments, environment);
    perror("start fixed Roto runtime");
    return 127;
}
