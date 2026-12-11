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
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <limits>
#include <unistd.h>

namespace {
SemaphoreHandle_t volume_mutex = nullptr;
int volume_root = -1;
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
        auto directory = smoothie::server::open_sd_directory(volume_root, result.path);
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
        return result.error ? result.error : smoothie::server::create_sd_directory(volume_root, result.path);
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
        auto file = smoothie::server::open_sd_file(volume_root, result.path, open_mode);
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
        auto directory = smoothie::server::open_sd_directory(volume_root, result.path);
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
        return result.error ? result.error : smoothie::server::stat_sd_entry(volume_root, result.path, *info);
    } catch (const std::bad_alloc&) { return ENOMEM; }
}

extern "C" int v2_sd_volume_shutdown(void)
{
    if (!volume_mutex) return ENODEV;
    SemaphoreHandle_t mutex = volume_mutex;
    if (xSemaphoreTake(mutex, portMAX_DELAY) != pdTRUE) return EIO;
    const int result = close(volume_root) == 0 ? 0 : errno;
    volume_root = -1;
    working_directory = ".";
    xSemaphoreGive(mutex);
    volume_mutex = nullptr;
    vSemaphoreDelete(mutex);
    return result;
}
