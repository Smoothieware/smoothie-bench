#include "sd_open.h"

#include <cerrno>
#include <fcntl.h>
#include <linux/openat2.h>
#include <linux/fs.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

namespace smoothie::server {

namespace {
int sd_relative_path(const std::string& path, bool allow_root, std::string& relative)
{
    if (path.empty() || path.find('\0') != std::string::npos) return EINVAL;
    relative = path;
    if (allow_root && (path == "/sd" || path == "/sd/")) relative = ".";
    else if (relative.front() == '/') {
        if (relative.compare(0, 4, "/sd/") != 0) return EACCES;
        relative.erase(0, 4);
    }
    return relative.empty() ? EINVAL : 0;
}
}

SdOpenResult open_sd_file(int root_fd, const std::string& path, SdOpenMode mode)
{
    std::string relative;
    int error = sd_relative_path(path, false, relative);
    if (error) return {-1, error};

    struct open_how how{};
    how.flags = O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK;
    if (mode == SdOpenMode::Read) {
        how.flags |= O_RDONLY;
    } else if (mode == SdOpenMode::ReadWrite || mode == SdOpenMode::TruncateExisting) {
        how.flags |= O_RDWR;
    } else if (mode == SdOpenMode::OpenOrCreate || mode == SdOpenMode::CreateOrTruncate) {
        how.flags |= O_RDWR | O_CREAT;
        how.mode = 0600;
    } else if (mode == SdOpenMode::CreateNew) {
        how.flags |= O_RDWR | O_CREAT | O_EXCL;
        how.mode = 0600;
    } else {
        return {-1, EINVAL};
    }
    how.resolve = RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_XDEV;
    int fd = static_cast<int>(::syscall(SYS_openat2, root_fd, relative.c_str(), &how, sizeof(how)));
    if (fd < 0) return {-1, errno};

    struct stat info{};
    if (::fstat(fd, &info) != 0) {
        int error = errno;
        ::close(fd);
        return {-1, error};
    }
    if (!S_ISREG(info.st_mode) || info.st_nlink != 1) {
        ::close(fd);
        return {-1, EACCES};
    }
    // Truncation must occur only after the hard-link and regular-file checks.
    if ((mode == SdOpenMode::TruncateExisting || mode == SdOpenMode::CreateOrTruncate) && ::ftruncate(fd, 0) != 0) {
        int error = errno;
        ::close(fd);
        return {-1, error};
    }
    return {fd, 0};
}

SdOpenResult open_sd_directory(int root_fd, const std::string& path)
{
    std::string relative;
    int error = sd_relative_path(path, true, relative);
    if (error) return {-1, error};
    struct open_how how{};
    how.flags = O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK;
    how.resolve = RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_XDEV;
    int fd = static_cast<int>(::syscall(SYS_openat2, root_fd, relative.c_str(), &how, sizeof(how)));
    return fd < 0 ? SdOpenResult{-1, errno} : SdOpenResult{fd, 0};
}

int stat_sd_entry(int root_fd, const std::string& path, struct stat& info)
{
    std::string relative;
    int error = sd_relative_path(path, true, relative);
    if (error) return error;
    struct open_how how{};
    how.flags = O_PATH | O_CLOEXEC | O_NOFOLLOW;
    how.resolve = RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_XDEV;
    int fd = static_cast<int>(::syscall(SYS_openat2, root_fd, relative.c_str(), &how, sizeof(how)));
    if (fd < 0) return errno;
    int result = ::fstat(fd, &info);
    error = result == 0 ? 0 : errno;
    ::close(fd);
    if (error) return error;
    if ((!S_ISREG(info.st_mode) && !S_ISDIR(info.st_mode)) ||
        (S_ISREG(info.st_mode) && info.st_nlink != 1)) return EACCES;
    return 0;
}

namespace {
struct ParentDirectory {
    int fd = -1;
    std::string name;
    ~ParentDirectory() { if (fd >= 0) ::close(fd); }
};

int open_parent(int root_fd, const std::string& path, ParentDirectory& result)
{
    std::string relative;
    int error = sd_relative_path(path, false, relative);
    if (error) return error;
    const auto slash = relative.find_last_of('/');
    result.name = slash == std::string::npos ? relative : relative.substr(slash + 1);
    if (result.name.empty() || result.name == "." || result.name == "..") return EINVAL;
    const std::string parent = slash == std::string::npos ? "." : relative.substr(0, slash);
    auto directory = open_sd_directory(root_fd, parent);
    if (directory.fd < 0) return directory.error;
    result.fd = directory.fd;
    return 0;
}
}

int create_sd_directory(int root_fd, const std::string& path)
{
    ParentDirectory parent;
    int error = open_parent(root_fd, path, parent);
    if (error) return error;
    return ::mkdirat(parent.fd, parent.name.c_str(), 0700) == 0 ? 0 : errno;
}

int rename_sd_entry(int root_fd, const std::string& from, const std::string& to)
{
    ParentDirectory source, destination;
    int error = open_parent(root_fd, from, source);
    if (error) return error;
    error = open_parent(root_fd, to, destination);
    if (error) return error;
    struct stat info{};
    if (::fstatat(source.fd, source.name.c_str(), &info, AT_SYMLINK_NOFOLLOW) != 0) return errno;
    if ((!S_ISREG(info.st_mode) && !S_ISDIR(info.st_mode)) ||
        (S_ISREG(info.st_mode) && info.st_nlink != 1)) return EACCES;
    const long result = ::syscall(SYS_renameat2, source.fd, source.name.c_str(),
                                  destination.fd, destination.name.c_str(), RENAME_NOREPLACE);
    return result == 0 ? 0 : errno;
}

int remove_sd_entry(int root_fd, const std::string& path)
{
    ParentDirectory parent;
    int error = open_parent(root_fd, path, parent);
    if (error) return error;
    struct stat info{};
    if (::fstatat(parent.fd, parent.name.c_str(), &info, AT_SYMLINK_NOFOLLOW) != 0) return errno;
    if ((!S_ISREG(info.st_mode) && !S_ISDIR(info.st_mode)) ||
        (S_ISREG(info.st_mode) && info.st_nlink != 1) || !(info.st_mode & S_IWUSR)) return EACCES;
    return ::unlinkat(parent.fd, parent.name.c_str(), S_ISDIR(info.st_mode) ? AT_REMOVEDIR : 0) == 0 ? 0 : errno;
}

}
