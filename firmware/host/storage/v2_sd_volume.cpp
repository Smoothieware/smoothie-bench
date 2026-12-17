#include "v2_sd_volume.h"
#include "sd_open.h"
#include "v2_fatfs_paths.h"
extern "C" {
#include "FreeRTOS.h"
#include "semphr.h"
}
#include <cerrno>
#include <fcntl.h>
#include <new>
#include <string>
#include <charconv>
#include <cstring>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/time.h>
#include <limits>
#include <unistd.h>

extern "C" {
int v2_host_extra_option_count(void);
const char *v2_host_extra_option(int index);
}

namespace {
SemaphoreHandle_t volume_mutex = nullptr;
int volume_root = -1;
// The read-only /demo volume: a cache folder shared by all boards plus a datagram socket to the bench, which makes
// a requested path exist (listing entries or generated G-code) before the firmware reads it. Absent when the bench
// did not grant them: /demo then names nothing.
int demo_root = -1;
int demo_socket = -1;

bool parse_descriptor_option(const std::string& option, const char *name, int& value)
{
    const std::string prefix = std::string("--bench-demo-") + name + "=";
    if (option.compare(0, prefix.size(), prefix) != 0) return false;
    const char *begin = option.data() + prefix.size();
    const char *end = option.data() + option.size();
    auto parsed = std::from_chars(begin, end, value);
    if (parsed.ec != std::errc{} || parsed.ptr != end || value < 3) value = -1;
    return true;
}

void demo_open_from_options()
{
    int root = -1, socket_fd = -1;
    for (int i = 0; i < v2_host_extra_option_count(); ++i) {
        const std::string option = v2_host_extra_option(i);
        if (!parse_descriptor_option(option, "root", root)) parse_descriptor_option(option, "fd", socket_fd);
    }
    if (root < 0 || socket_fd < 0) return;
    struct stat info{};
    int type = 0;
    socklen_t length = sizeof(type);
    if (fstat(root, &info) != 0 || !S_ISDIR(info.st_mode) ||
        getsockopt(socket_fd, SOL_SOCKET, SO_TYPE, &type, &length) != 0 || type != SOCK_DGRAM) return;
    struct timeval timeout{30, 0};
    setsockopt(socket_fd, SOL_SOCKET, SO_RCVTIMEO, &timeout, sizeof(timeout));
    const int duplicate = fcntl(root, F_DUPFD_CLOEXEC, 3);
    if (duplicate < 0) return;
    demo_root = duplicate;
    demo_socket = socket_fd;
}

bool is_demo_path(const std::string& path) { return path == "demo" || path.compare(0, 5, "demo/") == 0; }

// Asks the bench to make `path` (a resolved volume path starting with "demo") exist: errno or zero.
int demo_ensure(const std::string& path)
{
    if (demo_root < 0 || demo_socket < 0) return ENOENT;
    const std::string relative = path == "demo" ? std::string() : path.substr(5);
    // Drop replies that arrived too late for an earlier, abandoned request.
    uint32_t code = 0;
    while (recv(demo_socket, &code, sizeof(code), MSG_DONTWAIT) >= 0) {}
    ssize_t sent;
    do { sent = send(demo_socket, relative.data(), relative.size(), MSG_NOSIGNAL); } while (sent < 0 && errno == EINTR);
    if (sent < 0) return errno;
    // The host scheduler's timer signals interrupt blocking calls: retry until the bench answers or the timeout hits.
    ssize_t received;
    do { received = recv(demo_socket, &code, sizeof(code), 0); } while (received < 0 && errno == EINTR);
    if (received != static_cast<ssize_t>(sizeof(code))) return received < 0 ? errno : EIO;
    return static_cast<int>(code);
}

// Chooses the descriptor and path for a resolved volume path. Demo paths are read-only and made to exist first.
int locate(const std::string& resolved, bool write, int& root, std::string& relative)
{
    if (!is_demo_path(resolved)) { root = volume_root; relative = resolved; return 0; }
    if (write) return EROFS;
    const int error = demo_ensure(resolved);
    if (error) return error;
    root = demo_root;
    relative = resolved == "demo" ? "." : resolved.substr(5);
    return 0;
}

std::string working_directory = ".";
struct Lock {
    bool held;
    Lock() : held(volume_mutex && xSemaphoreTake(volume_mutex, portMAX_DELAY) == pdTRUE) {}
    ~Lock() { if (held) xSemaphoreGive(volume_mutex); }
};
}

extern "C" int v2_sd_volume_initialize(int root_fd)
{
    // Owner serializes initialization and shutdown with every user.
    if (volume_mutex) return EALREADY;
    int fd = fcntl(root_fd, F_DUPFD_CLOEXEC, 3);
    if (fd < 0) return errno;
    struct stat info{};
    if (fstat(fd, &info) != 0) { int error = errno; close(fd); return error; }
    if (!S_ISDIR(info.st_mode)) { close(fd); return ENOTDIR; }
    SemaphoreHandle_t mutex = xSemaphoreCreateMutex();
    if (!mutex) { close(fd); return ENOMEM; }
    volume_root = fd;
    working_directory = ".";
    demo_open_from_options();
    volume_mutex = mutex;
    return 0;
}

extern "C" int v2_sd_volume_chdir(const char *path)
{
    if (!path) return EINVAL;
    Lock lock;
    if (!lock.held) return ENODEV;
    try {
        auto result = smoothie::server::resolve_fatfs_path(working_directory, path);
        if (result.error) return result.error;
        int root = -1;
        std::string relative;
        if (const int error = locate(result.path, false, root, relative)) return error;
        auto directory = smoothie::server::open_sd_directory(root, relative);
        if (directory.fd < 0) return directory.error;
        close(directory.fd);
        working_directory = std::move(result.path);
        return 0;
    } catch (const std::bad_alloc&) { return ENOMEM; }
}

extern "C" int v2_sd_volume_mkdir(const char *path)
{
    if (!path) return EINVAL;
    Lock lock;
    if (!lock.held) return ENODEV;
    try {
        auto result = smoothie::server::resolve_fatfs_path(working_directory, path);
        if (result.error) return result.error;
        if (is_demo_path(result.path)) return EROFS;
        return smoothie::server::create_sd_directory(volume_root, result.path);
    } catch (const std::bad_alloc&) { return ENOMEM; }
}

extern "C" int v2_sd_volume_rename_checked(const char *from, const char *to, v2_sd_check_entry check)
{
    if (!from || !to) return EINVAL;
    Lock lock;
    if (!lock.held) return ENODEV;
    try {
        auto source = smoothie::server::resolve_fatfs_path(working_directory, from);
        if (source.error) return source.error;
        auto destination = smoothie::server::resolve_fatfs_path(working_directory, to);
        if (destination.error) return destination.error;
        if (is_demo_path(source.path) || is_demo_path(destination.path)) return EROFS;
        if (check) {
            struct stat metadata{};
            int error = smoothie::server::stat_sd_entry(volume_root, source.path, metadata);
            if (error) return error;
            error = check(&metadata);
            if (error) return error;
        }
        bool moves_cwd = working_directory == source.path ||
            (working_directory.size() > source.path.size() &&
             working_directory.compare(0, source.path.size(), source.path) == 0 &&
             working_directory[source.path.size()] == '/');
        // Allocate before moving anything so allocation failure leaves both the
        // directory and the stored working directory unchanged.
        std::string new_cwd;
        if (moves_cwd) new_cwd = destination.path + working_directory.substr(source.path.size());
        int error = smoothie::server::rename_sd_entry(volume_root, source.path, destination.path);
        if (!error && moves_cwd) working_directory = std::move(new_cwd);
        return error;
    } catch (const std::bad_alloc&) { return ENOMEM; }
}

extern "C" int v2_sd_volume_rename(const char *from, const char *to)
{
    return v2_sd_volume_rename_checked(from, to, nullptr);
}

extern "C" int v2_sd_volume_free_sectors(const char *path, uint32_t *sectors)
{
    if (!path || !sectors) return EINVAL;
    Lock lock;
    if (!lock.held) return ENODEV;
    try {
        auto result = smoothie::server::resolve_fatfs_path(working_directory, path);
        if (result.error) return result.error;
        struct statvfs info{};
        if (fstatvfs(volume_root, &info) != 0) return errno;
        // FatFs exposes a 32-bit cluster count. Report available host space,
        // rounded down to 512-byte sectors and capped at the representable size.
        unsigned __int128 bytes = static_cast<unsigned __int128>(info.f_bavail) * info.f_frsize;
        unsigned __int128 available = bytes / 512;
        *sectors = available > std::numeric_limits<uint32_t>::max() ?
            std::numeric_limits<uint32_t>::max() : static_cast<uint32_t>(available);
        return 0;
    } catch (const std::bad_alloc&) { return ENOMEM; }
}

extern "C" int v2_sd_volume_open_file(const char *path, enum v2_sd_file_mode mode, int *fd)
{
    if (!path || !fd) return EINVAL;
    smoothie::server::SdOpenMode open_mode;
    switch (mode) {
    case V2_SD_READ: open_mode = smoothie::server::SdOpenMode::Read; break;
    case V2_SD_CREATE_NEW: open_mode = smoothie::server::SdOpenMode::CreateNew; break;
    case V2_SD_READ_WRITE: open_mode = smoothie::server::SdOpenMode::ReadWrite; break;
    case V2_SD_OPEN_OR_CREATE: open_mode = smoothie::server::SdOpenMode::OpenOrCreate; break;
    case V2_SD_CREATE_OR_TRUNCATE: open_mode = smoothie::server::SdOpenMode::CreateOrTruncate; break;
    default: return EINVAL;
    }
    Lock lock;
    if (!lock.held) return ENODEV;
    try {
        auto result = smoothie::server::resolve_fatfs_path(working_directory, path);
        if (result.error) return result.error;
        int root = -1;
        std::string relative;
        if (const int error = locate(result.path, mode != V2_SD_READ, root, relative)) return error;
        auto file = smoothie::server::open_sd_file(root, relative, open_mode);
        if (file.fd < 0) return file.error;
        *fd = file.fd;
        return 0;
    } catch (const std::bad_alloc&) { return ENOMEM; }
}

extern "C" int v2_sd_volume_open_directory(const char *path, int *fd)
{
    if (!path || !fd) return EINVAL;
    Lock lock;
    if (!lock.held) return ENODEV;
    try {
        auto result = smoothie::server::resolve_fatfs_path(working_directory, path);
        if (result.error) return result.error;
        int root = -1;
        std::string relative;
        if (const int error = locate(result.path, false, root, relative)) return error;
        auto directory = smoothie::server::open_sd_directory(root, relative);
        if (directory.fd < 0) return directory.error;
        *fd = directory.fd;
        return 0;
    } catch (const std::bad_alloc&) { return ENOMEM; }
}

extern "C" int v2_sd_volume_remove_checked(const char *path, v2_sd_check_entry check)
{
    if (!path) return EINVAL;
    Lock lock;
    if (!lock.held) return ENODEV;
    try {
        auto result = smoothie::server::resolve_fatfs_path(working_directory, path);
        if (result.error) return result.error;
        if (result.path == working_directory) return EACCES;
        if (is_demo_path(result.path)) return EROFS;
        if (check) {
            struct stat metadata{};
            int error = smoothie::server::stat_sd_entry(volume_root, result.path, metadata);
            if (error) return error;
            error = check(&metadata);
            if (error) return error;
        }
        return smoothie::server::remove_sd_entry(volume_root, result.path);
    } catch (const std::bad_alloc&) { return ENOMEM; }
}

extern "C" int v2_sd_volume_remove(const char *path)
{
    return v2_sd_volume_remove_checked(path, nullptr);
}

extern "C" int v2_sd_volume_stat(const char *path, struct stat *info)
{
    if (!path || !info) return EINVAL;
    Lock lock;
    if (!lock.held) return ENODEV;
    try {
        auto result = smoothie::server::resolve_fatfs_path(working_directory, path);
        if (result.error) return result.error;
        int root = -1;
        std::string relative;
        if (const int error = locate(result.path, false, root, relative)) return error;
        return smoothie::server::stat_sd_entry(root, relative, *info);
    } catch (const std::bad_alloc&) { return ENOMEM; }
}

extern "C" int v2_sd_volume_shutdown(void)
{
    if (!volume_mutex) return ENODEV;
    SemaphoreHandle_t mutex = volume_mutex;
    if (xSemaphoreTake(mutex, portMAX_DELAY) != pdTRUE) return EIO;
    const int result = close(volume_root) == 0 ? 0 : errno;
    if (demo_root >= 0) close(demo_root);
    demo_root = -1;
    demo_socket = -1;
    volume_root = -1;
    working_directory = ".";
    xSemaphoreGive(mutex);
    volume_mutex = nullptr;
    vSemaphoreDelete(mutex);
    return result;
}
