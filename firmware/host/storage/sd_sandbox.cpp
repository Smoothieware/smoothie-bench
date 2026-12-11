#include "sd_sandbox.h"

#include <cerrno>
#include <cstdint>
#include <linux/landlock.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

namespace smoothie::server {

int restrict_filesystem(int root_fd, const int *runtime_fds, std::size_t count)
{
    if (count && !runtime_fds) return EINVAL;
    struct stat info{};
    if (::fstat(root_fd, &info) < 0) return errno;
    if (!S_ISDIR(info.st_mode)) return ENOTDIR;
    int abi = static_cast<int>(::syscall(SYS_landlock_create_ruleset, nullptr, 0,
                                          LANDLOCK_CREATE_RULESET_VERSION));
    if (abi < 0) return errno;
    if (abi < 3) return EOPNOTSUPP;
    constexpr std::uint64_t handled = LANDLOCK_ACCESS_FS_EXECUTE | LANDLOCK_ACCESS_FS_WRITE_FILE |
        LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR | LANDLOCK_ACCESS_FS_REMOVE_DIR |
        LANDLOCK_ACCESS_FS_REMOVE_FILE | LANDLOCK_ACCESS_FS_MAKE_CHAR | LANDLOCK_ACCESS_FS_MAKE_DIR |
        LANDLOCK_ACCESS_FS_MAKE_REG | LANDLOCK_ACCESS_FS_MAKE_SOCK | LANDLOCK_ACCESS_FS_MAKE_FIFO |
        LANDLOCK_ACCESS_FS_MAKE_BLOCK | LANDLOCK_ACCESS_FS_MAKE_SYM | LANDLOCK_ACCESS_FS_REFER |
        LANDLOCK_ACCESS_FS_TRUNCATE;
    constexpr std::uint64_t allowed = LANDLOCK_ACCESS_FS_WRITE_FILE | LANDLOCK_ACCESS_FS_READ_FILE |
        LANDLOCK_ACCESS_FS_READ_DIR | LANDLOCK_ACCESS_FS_REMOVE_DIR | LANDLOCK_ACCESS_FS_REMOVE_FILE |
        LANDLOCK_ACCESS_FS_MAKE_DIR | LANDLOCK_ACCESS_FS_MAKE_REG | LANDLOCK_ACCESS_FS_REFER |
        LANDLOCK_ACCESS_FS_TRUNCATE;
    landlock_ruleset_attr rules{};
    rules.handled_access_fs = handled;
    int fd = static_cast<int>(::syscall(SYS_landlock_create_ruleset, &rules, sizeof(rules.handled_access_fs), 0));
    if (fd < 0) return errno;
    landlock_path_beneath_attr path{};
    path.allowed_access = allowed;
    path.parent_fd = root_fd;
    int error = 0;
    if (::syscall(SYS_landlock_add_rule, fd, LANDLOCK_RULE_PATH_BENEATH, &path, 0) < 0) error = errno;
    for (std::size_t i = 0; !error && i < count; ++i) {
        if (::fstat(runtime_fds[i], &info) < 0) { error = errno; break; }
        if (!S_ISREG(info.st_mode) && !S_ISDIR(info.st_mode)) { error = EINVAL; break; }
        path.parent_fd = runtime_fds[i];
        path.allowed_access = LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_EXECUTE;
        if (S_ISDIR(info.st_mode)) path.allowed_access |= LANDLOCK_ACCESS_FS_READ_DIR;
        if (::syscall(SYS_landlock_add_rule, fd, LANDLOCK_RULE_PATH_BENEATH, &path, 0) < 0) error = errno;
    }
    if (!error && ::prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0) error = errno;
    if (!error && ::syscall(SYS_landlock_restrict_self, fd, 0) < 0) error = errno;
    ::close(fd);
    return error;
}

int restrict_to_sd_directory(int root_fd)
{
    return restrict_filesystem(root_fd, nullptr, 0);
}

}
