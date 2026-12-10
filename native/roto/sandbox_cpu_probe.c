#define _DARWIN_C_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <ftw.h>
#include <limits.h>
#include <mach-o/dyld.h>
#include <netinet/in.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

static int remove_entry(const char *path, const struct stat *metadata, int type,
                        struct FTW *state) {
    (void)metadata;
    (void)type;
    (void)state;
    return remove(path);
}

static int contents_path(char *output, size_t output_size) {
    uint32_t path_size = PATH_MAX;
    char dyld_path[PATH_MAX];
    char executable[PATH_MAX];
    if (_NSGetExecutablePath(dyld_path, &path_size) != 0 ||
        realpath(dyld_path, executable) == NULL) {
        return -1;
    }
    char *slash = strrchr(executable, '/');
    if (slash == NULL) return -1;
    *slash = '\0';
    slash = strrchr(executable, '/');
    if (slash == NULL) return -1;
    *slash = '\0';
    return snprintf(output, output_size, "%s", executable) >= (int)output_size ? -1 : 0;
}

static void check_file_denials(void) {
    errno = 0;
    int file = open("/private/tmp/afs-roto-host-sentinel", O_RDONLY);
    int read_errno = errno;
    if (file >= 0) close(file);
    printf("DENY_OUTSIDE_READ=%s\n",
           file < 0 && (read_errno == EPERM || read_errno == EACCES) ? "PASS" : "FAIL");

    errno = 0;
    file = open("/private/tmp/afs-roto-host-write-probe",
                O_CREAT | O_EXCL | O_WRONLY, 0600);
    int write_errno = errno;
    if (file >= 0) {
        close(file);
        unlink("/private/tmp/afs-roto-host-write-probe");
    }
    printf("DENY_OUTSIDE_WRITE=%s\n",
           file < 0 && (write_errno == EPERM || write_errno == EACCES) ? "PASS" : "FAIL");
}

static void check_network_denials(void) {
    int socket_fd = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in remote = {.sin_family = AF_INET, .sin_port = htons(9)};
    inet_pton(AF_INET, "1.1.1.1", &remote.sin_addr);
    int result = connect(socket_fd, (struct sockaddr *)&remote, sizeof(remote));
    int connect_errno = errno;
    if (socket_fd >= 0) close(socket_fd);
    printf("DENY_OUTBOUND_NETWORK=%s\n",
           result < 0 && (connect_errno == EPERM || connect_errno == EACCES) ? "PASS" : "FAIL");

    socket_fd = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in local = {.sin_family = AF_INET, .sin_port = 0};
    local.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    result = bind(socket_fd, (struct sockaddr *)&local, sizeof(local));
    int bind_errno = errno;
    if (result == 0) result = listen(socket_fd, 1);
    int listen_errno = errno;
    if (socket_fd >= 0) close(socket_fd);
    int denial_errno = result < 0 ? (bind_errno == EPERM || bind_errno == EACCES
                                      ? bind_errno : listen_errno) : 0;
    printf("DENY_INBOUND_SOCKET=%s\n",
           result < 0 && (denial_errno == EPERM || denial_errno == EACCES) ? "PASS" : "FAIL");
}

#ifndef CANCEL_PROBE
static int valid_matte(const char *path) {
    unsigned char header[24];
    int file = open(path, O_RDONLY | O_NOFOLLOW);
    struct stat metadata;
    if (file < 0 || fstat(file, &metadata) != 0 || !S_ISREG(metadata.st_mode) ||
        metadata.st_size <= 24 || read(file, header, sizeof(header)) != sizeof(header)) {
        if (file >= 0) close(file);
        return 0;
    }
    close(file);
    static const unsigned char signature[] = {137, 80, 78, 71, 13, 10, 26, 10};
    uint32_t width = ((uint32_t)header[16] << 24) | ((uint32_t)header[17] << 16) |
                     ((uint32_t)header[18] << 8) | (uint32_t)header[19];
    uint32_t height = ((uint32_t)header[20] << 24) | ((uint32_t)header[21] << 16) |
                      ((uint32_t)header[22] << 8) | (uint32_t)header[23];
    return memcmp(header, signature, sizeof(signature)) == 0 && width == 256 && height == 256;
}
#endif

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    char contents[PATH_MAX], runtime[PATH_MAX], model[PATH_MAX], fixture[PATH_MAX];
    char scratch[PATH_MAX], input[PATH_MAX], cancel[PATH_MAX];
    if (contents_path(contents, sizeof(contents)) != 0) return 80;
    if (snprintf(runtime, sizeof(runtime), "%s/Resources/afs-roto/afs-roto", contents) >= (int)sizeof(runtime) ||
        snprintf(model, sizeof(model), "%s/Resources/model.pt", contents) >= (int)sizeof(model) ||
        snprintf(fixture, sizeof(fixture), "%s/Resources/input.png", contents) >= (int)sizeof(fixture)) return 81;

    check_file_denials();
    check_network_denials();

    const char *temporary_root = getenv("TMPDIR");
    if (temporary_root == NULL ||
        snprintf(scratch, sizeof(scratch), "%safs-roto-probe.XXXXXX", temporary_root) >= (int)sizeof(scratch) ||
        mkdtemp(scratch) == NULL) return 82;
    chmod(scratch, 0700);
    if (snprintf(input, sizeof(input), "%s/input-0.png", scratch) >= (int)sizeof(input) ||
        snprintf(cancel, sizeof(cancel), "%s/cancel", scratch) >= (int)sizeof(cancel)) return 83;

    int source_fd = open(fixture, O_RDONLY);
    int input_fd = open(input, O_CREAT | O_EXCL | O_WRONLY, 0600);
    if (source_fd < 0 || input_fd < 0) return 84;
    char buffer[32768];
    ssize_t count;
    while ((count = read(source_fd, buffer, sizeof(buffer))) > 0) {
        if (write(input_fd, buffer, (size_t)count) != count) return 85;
    }
    close(source_fd);
    close(input_fd);

    char request[8192];
    int request_size = snprintf(
        request, sizeof(request),
        "{\"version\":1,\"id\":\"sandbox-cpu-probe\",\"op\":\"analyze\","
        "\"directory\":\"%s\",\"model\":\"%s\",\"device\":\"cpu\","
        "\"source_size\":[256,256],\"seed\":0,\"reverse\":false,\"band\":3,"
        "\"frames\":[{\"frame\":0,\"path\":\"input-0.png\"}],\"strokes\":["
        "{\"id\":\"fg\",\"frame\":0,\"mode\":\"foreground\",\"radius\":12,\"points\":[[128,100],[128,150]]},"
        "{\"id\":\"bg\",\"frame\":0,\"mode\":\"background\",\"radius\":10,\"points\":[[18,18],[230,230]]}]}\n",
        scratch, model);
    if (request_size < 0 || request_size >= (int)sizeof(request)) return 86;

    int pipe_fds[2];
    if (pipe(pipe_fds) != 0) return 87;
    pid_t child = fork();
    if (child < 0) return 88;
    if (child == 0) {
        close(pipe_fds[1]);
        if (dup2(pipe_fds[0], STDIN_FILENO) < 0) _exit(89);
        close(pipe_fds[0]);
        char *arguments[] = {runtime, NULL};
        char *environment[] = {
            "OMP_NUM_THREADS=1", "KMP_BLOCKTIME=0", "PYTORCH_ENABLE_MPS_FALLBACK=0",
            "NUMBA_DISABLE_JIT=1", "DYLD_PRINT_LIBRARIES=1", NULL
        };
        execve(runtime, arguments, environment);
        _exit(127);
    }
    close(pipe_fds[0]);
    if (write(pipe_fds[1], request, (size_t)request_size) != request_size) return 90;
    close(pipe_fds[1]);

#ifdef CANCEL_PROBE
    sleep(1);
    int cancel_fd = open(cancel, O_CREAT | O_WRONLY, 0600);
    if (cancel_fd >= 0) close(cancel_fd);
    printf("CANCEL_MARKER_WRITTEN=%s\n", cancel_fd >= 0 ? "yes" : "no");
#endif

    int status = 0;
    for (int second = 0; second < 900; ++second) {
        pid_t waited = waitpid(child, &status, WNOHANG);
        if (waited == child) goto finished;
        sleep(1);
    }
    kill(child, SIGKILL);
    waitpid(child, &status, 0);

finished:
#ifndef CANCEL_PROBE
    if (WIFEXITED(status) && WEXITSTATUS(status) == 0) {
        char alpha[PATH_MAX], segmentation[PATH_MAX];
        snprintf(alpha, sizeof(alpha), "%s/alpha-0.png", scratch);
        snprintf(segmentation, sizeof(segmentation), "%s/seg-0.png", scratch);
        printf("MATTE_ALPHA=%s\n", valid_matte(alpha) ? "PASS" : "FAIL");
        printf("MATTE_SEGMENTATION=%s\n", valid_matte(segmentation) ? "PASS" : "FAIL");
    }
#endif
    nftw(scratch, remove_entry, 16, FTW_DEPTH | FTW_PHYS);
    printf("SCRATCH_CLEANUP=%s\n", access(scratch, F_OK) != 0 ? "PASS" : "FAIL");
    printf("WORKER_EXIT=%d\n", WIFEXITED(status) ? WEXITSTATUS(status) : 128);
    if (WIFSIGNALED(status)) printf("WORKER_SIGNAL=%d\n", WTERMSIG(status));
    return WIFEXITED(status) ? WEXITSTATUS(status) : 128;
}
