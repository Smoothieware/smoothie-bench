// Avoid colliding with FatFs's unrelated DIR type while using libc directory I/O.
#define DIR HostDirectory
#include <dirent.h>
#undef DIR
#include "v2_fatfs_internal.h"
#include "v2_sd_volume.h"
extern "C" {
#include "FreeRTOS.h"
#include "semphr.h"
}
#include <cerrno>
#include <cstring>
#include <fcntl.h>
#include <unistd.h>

namespace {
constexpr unsigned capacity = 16;
struct Entry { DIR *owner; HostDirectory *directory; };
Entry entries[capacity]{};
SemaphoreHandle_t directory_mutex = nullptr;
struct Lock {
    bool held;
    Lock() : held(directory_mutex && xSemaphoreTake(directory_mutex, portMAX_DELAY) == pdTRUE) {}
    ~Lock() { if (held) xSemaphoreGive(directory_mutex); }
};
Entry *find_entry(DIR *owner) {
    for (auto& entry : entries) if (entry.owner == owner) return &entry;
    return nullptr;
}
}

int v2_fatfs_enumeration_initialize()
{
    if (directory_mutex) return EALREADY;
    directory_mutex = xSemaphoreCreateMutex();
    return directory_mutex ? 0 : ENOMEM;
}
int v2_fatfs_enumeration_busy()
{
    Lock lock;
    if (!lock.held) return ENODEV;
    for (const auto& entry : entries) if (entry.owner) return EBUSY;
    return 0;
}
int v2_fatfs_enumeration_shutdown()
{
    if (!directory_mutex) return ENODEV;
    SemaphoreHandle_t mutex = directory_mutex;
    if (xSemaphoreTake(mutex, portMAX_DELAY) != pdTRUE) return EIO;
    for (const auto& entry : entries) {
        if (entry.owner) { xSemaphoreGive(mutex); return EBUSY; }
    }
    xSemaphoreGive(mutex);
    directory_mutex = nullptr;
    vSemaphoreDelete(mutex);
    return 0;
}

extern "C" FRESULT f_opendir(DIR *dir, const TCHAR *path)
{
    if (!dir || !path) return FR_INVALID_PARAMETER;
    int fd = -1;
    int error = v2_sd_volume_open_directory(path, &fd);
    if (error) return v2_fatfs_result(error);
    HostDirectory *host = fdopendir(fd);
    if (!host) { error = errno; close(fd); return v2_fatfs_result(error); }
    Lock lock;
    if (!lock.held) { closedir(host); return FR_NOT_READY; }
    if (find_entry(dir)) { closedir(host); return FR_LOCKED; }
    for (auto& entry : entries) {
        if (!entry.owner) { entry = {dir, host}; return FR_OK; }
    }
    closedir(host);
    return FR_TOO_MANY_OPEN_FILES;
}

extern "C" FRESULT f_closedir(DIR *dir)
{
    if (!dir) return FR_INVALID_OBJECT;
    Lock lock;
    if (!lock.held) return FR_NOT_READY;
    Entry *entry = find_entry(dir);
    if (!entry) return FR_INVALID_OBJECT;
    int result = closedir(entry->directory);
    int error = result == 0 ? 0 : errno;
    *entry = {};
    return v2_fatfs_result(error);
}

extern "C" FRESULT f_readdir(DIR *dir, FILINFO *info)
{
    if (!dir) return FR_INVALID_OBJECT;
    Lock lock;
    if (!lock.held) return FR_NOT_READY;
    Entry *entry = find_entry(dir);
    if (!entry) return FR_INVALID_OBJECT;
    if (!info) { rewinddir(entry->directory); return FR_OK; }
    for (;;) {
        errno = 0;
        struct dirent *item = readdir(entry->directory);
        if (!item) { if (errno) return v2_fatfs_result(errno); std::memset(info, 0, sizeof(*info)); return FR_OK; }
        if (!std::strcmp(item->d_name, ".") || !std::strcmp(item->d_name, "..")) continue;
        struct stat metadata{};
        if (fstatat(dirfd(entry->directory), item->d_name, &metadata, AT_SYMLINK_NOFOLLOW) != 0) {
            if (errno == ENOENT) continue;
            return v2_fatfs_result(errno);
        }
        if ((!S_ISDIR(metadata.st_mode) && !S_ISREG(metadata.st_mode)) ||
            (S_ISREG(metadata.st_mode) && metadata.st_nlink != 1)) return FR_DENIED;
        return v2_fatfs_fill_info(item->d_name, metadata, info);
    }
}
