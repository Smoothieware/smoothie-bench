#include "sd_sandbox.h"

#include <cassert>
#include <cerrno>
#include <cstdlib>
#include <fcntl.h>
#include <string>
#include <sys/wait.h>
#include <unistd.h>

using smoothie::server::restrict_to_sd_directory;
using smoothie::server::restrict_filesystem;

int main(int argc, char **argv)
{
    if (argc == 3 && std::string(argv[1]) == "--confined-child") {
        int sd = std::atoi(argv[2]);
        if (::open("/etc/passwd", O_RDONLY) >= 0 || errno != EACCES) return 9;
        int created = ::openat(sd, "exec-ok", O_CREAT | O_EXCL | O_WRONLY, 0600);
        if (created < 0) return 10;
        ::close(created);
        return 0;
    }
    char directory[] = "output/sd-sandbox-XXXXXX";
    assert(::mkdtemp(directory));
    int root = ::open(directory, O_PATH | O_DIRECTORY | O_CLOEXEC);
    assert(root >= 0);
    assert(restrict_to_sd_directory(-1) == EBADF);
    std::string outside = std::string(directory) + "-outside";
    int file = ::open(outside.c_str(), O_CREAT | O_EXCL | O_WRONLY | O_CLOEXEC, 0600);
    assert(file >= 0);
    assert(restrict_to_sd_directory(file) == ENOTDIR);
    ::close(file);
    std::string runtime = std::string(directory) + "-runtime";
    file = ::open(runtime.c_str(), O_CREAT | O_EXCL | O_WRONLY | O_CLOEXEC, 0600);
    assert(file >= 0 && ::write(file, "runtime", 7) == 7);
    ::close(file);
    int runtime_fd = ::open(runtime.c_str(), O_PATH | O_CLOEXEC);
    assert(runtime_fd >= 0);
    int program_fd = ::open("/proc/self/exe", O_PATH | O_CLOEXEC);
    int libraries_fd = ::open("/usr/lib", O_PATH | O_DIRECTORY | O_CLOEXEC);
    assert(program_fd >= 0 && libraries_fd >= 0);
    int runtime_fds[] = {runtime_fd, program_fd, libraries_fd};
    std::string root_argument = std::to_string(root);
    assert(::symlinkat("/etc/passwd", root, "existing-escape") == 0);
    int result_pipe[2];
    assert(::pipe2(result_pipe, O_CLOEXEC) == 0);
    pid_t child = ::fork();
    assert(child >= 0);
    if (child == 0) {
        ::close(result_pipe[0]);
        int error = restrict_filesystem(root, runtime_fds, 3);
        if (error) { (void)::write(result_pipe[1], &error, sizeof(error)); _exit(1); }
        int inside = ::openat(root, "config.ini", O_CREAT | O_EXCL | O_RDWR, 0600);
        if (inside < 0 || ::write(inside, "ok", 2) != 2) _exit(2);
        ::close(inside);
        if (::open(outside.c_str(), O_RDONLY) >= 0 || errno != EACCES) _exit(3);
        int runtime_read = ::open(runtime.c_str(), O_RDONLY);
        if (runtime_read < 0) _exit(7);
        ::close(runtime_read);
        if (::open(runtime.c_str(), O_WRONLY) >= 0 || errno != EACCES) _exit(8);
        if (::openat(root, "existing-escape", O_RDONLY) >= 0 || errno != EACCES) _exit(6);
        if (::symlinkat("/etc/passwd", root, "escape") == 0 || errno != EACCES) _exit(4);
        if (::linkat(AT_FDCWD, outside.c_str(), root, "linked", 0) == 0) _exit(5);
        if (::fcntl(root, F_SETFD, 0) < 0) _exit(11);
        ::execl("/proc/self/exe", "sd-sandbox-test", "--confined-child", root_argument.c_str(), nullptr);
        _exit(12);
    }
    ::close(result_pipe[1]);
    int status = 0;
    assert(::waitpid(child, &status, 0) == child);
    int error = 0;
    if (::read(result_pipe[0], &error, sizeof(error)) > 0) errno = error;
    assert(WIFEXITED(status) && WEXITSTATUS(status) == 0);
    file = ::open(outside.c_str(), O_RDONLY);
    assert(file >= 0); // The parent's filesystem access was not restricted.
    ::close(file);
    ::close(result_pipe[0]);
    ::close(runtime_fd);
    ::close(program_fd);
    ::close(libraries_fd);
    assert(::unlinkat(root, "config.ini", 0) == 0);
    assert(::unlinkat(root, "exec-ok", 0) == 0);
    assert(::unlinkat(root, "existing-escape", 0) == 0);
    ::close(root);
    assert(::unlink(outside.c_str()) == 0);
    assert(::unlink(runtime.c_str()) == 0);
    assert(::rmdir(directory) == 0);
}
