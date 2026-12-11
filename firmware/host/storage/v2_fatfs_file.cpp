#include "v2_fatfs_internal.h"
#include "v2_sd_volume.h"
extern "C" {
#include "FreeRTOS.h"
#include "semphr.h"
}
#include <cerrno>
#include <cstring>
#include <limits>
#include <unistd.h>

namespace {
constexpr unsigned capacity = 16;
struct Entry { FIL *owner; int fd; BYTE mode; dev_t device; ino_t inode; };
Entry entries[capacity]{};
SemaphoreHandle_t file_mutex = nullptr;
struct Lock {
    bool held;
    Lock() : held(file_mutex && xSemaphoreTake(file_mutex, portMAX_DELAY) == pdTRUE) {}
    ~Lock() { if (held) xSemaphoreGive(file_mutex); }
};
Entry *find_entry(FIL *owner) {
    for (auto& entry : entries) if (entry.owner == owner) return &entry;
    return nullptr;
}
}

int v2_fatfs_files_initialize()
{
    if (file_mutex) return EALREADY;
    file_mutex = xSemaphoreCreateMutex();
    return file_mutex ? 0 : ENOMEM;
}
int v2_fatfs_files_busy()
{
    Lock lock;
    if (!lock.held) return ENODEV;
    for (const auto& entry : entries) if (entry.owner) return EBUSY;
    return 0;
}
int v2_fatfs_files_shutdown()
{
    if (!file_mutex) return ENODEV;
    SemaphoreHandle_t mutex = file_mutex;
    if (xSemaphoreTake(mutex, portMAX_DELAY) != pdTRUE) return EIO;
    for (const auto& entry : entries) if (entry.owner) { xSemaphoreGive(mutex); return EBUSY; }
    xSemaphoreGive(mutex);
    file_mutex = nullptr;
    vSemaphoreDelete(mutex);
    return 0;
}

// Serialize mutations with opens. Device/inode identity catches alternate
// paths to the same file; external host processes remain outside this lock.
static int check_not_open(const struct stat *info)
{
    for (const auto& entry : entries)
        if (entry.owner && entry.device == info->st_dev && entry.inode == info->st_ino) return EBUSY;
    return 0;
}
int v2_fatfs_guarded_remove(const char *path)
{
    Lock lock;
    if (!lock.held) return ENODEV;
    return v2_sd_volume_remove_checked(path, check_not_open);
}
static int check_unlink_file(const struct stat *info)
{
    if (S_ISDIR(info->st_mode)) return EISDIR;
    return check_not_open(info);
}
extern "C" int v2_sd_unlink(const char *path)
{
    Lock lock;
    if (!lock.held) { errno = ENODEV; return -1; }
    int error = v2_sd_volume_remove_checked(path, check_unlink_file);
    if (error) { errno = error; return -1; }
    return 0;
}
int v2_fatfs_guarded_rename(const char *from, const char *to)
{
    Lock lock;
    if (!lock.held) return ENODEV;
    return v2_sd_volume_rename_checked(from, to, check_not_open);
}

extern "C" int v2_sd_remove(const char *path)
{
    int error = v2_fatfs_guarded_remove(path);
    if (error) { errno = error; return -1; }
    return 0;
}
extern "C" int v2_sd_rename(const char *from, const char *to)
{
    int error = v2_fatfs_guarded_rename(from, to);
    if (error) { errno = error; return -1; }
    return 0;
}

extern "C" FRESULT f_open(FIL *file, const TCHAR *path, BYTE mode)
{
    if (!file || !path) return FR_INVALID_PARAMETER;
    const unsigned creation = mode & (FA_CREATE_NEW | FA_CREATE_ALWAYS | FA_OPEN_ALWAYS | 0x20);
    if (!(mode & (FA_READ | FA_WRITE)) || (mode & ~(FA_READ | FA_WRITE | FA_CREATE_NEW | FA_CREATE_ALWAYS | FA_OPEN_ALWAYS | 0x20)) ||
        (creation && !(mode & FA_WRITE)) ||
        (creation && creation != FA_CREATE_NEW && creation != FA_CREATE_ALWAYS && creation != FA_OPEN_ALWAYS && creation != FA_OPEN_APPEND)) return FR_INVALID_PARAMETER;
    Lock lock;
    if (!lock.held) return FR_NOT_READY;
    if (find_entry(file)) return FR_LOCKED;
    Entry *slot = nullptr;
    for (auto& entry : entries) if (!entry.owner) { slot = &entry; break; }
    if (!slot) return FR_TOO_MANY_OPEN_FILES;
    v2_sd_file_mode host_mode = V2_SD_READ;
    if (creation == FA_CREATE_NEW) host_mode = V2_SD_CREATE_NEW;
    else if (creation) host_mode = V2_SD_OPEN_OR_CREATE;
    else if (mode & FA_WRITE) host_mode = V2_SD_READ_WRITE;
    int fd = -1;
    int error = v2_sd_volume_open_file(path, host_mode, &fd);
    if (error) return error == ENOENT ? FR_NO_FILE : v2_fatfs_result(error);
    struct stat metadata{};
    if (fstat(fd, &metadata) != 0) { error = errno; close(fd); return v2_fatfs_result(error); }
    if (metadata.st_size < 0 || static_cast<unsigned long long>(metadata.st_size) > std::numeric_limits<FSIZE_t>::max()) { close(fd); return FR_DENIED; }
    for (const auto& existing : entries) {
        if (existing.owner && existing.device == metadata.st_dev && existing.inode == metadata.st_ino &&
            ((existing.mode | mode) & FA_WRITE)) { close(fd); return FR_LOCKED; }
    }
    if (creation == FA_CREATE_ALWAYS && ftruncate(fd, 0) != 0) { error = errno; close(fd); return v2_fatfs_result(error); }
    FSIZE_t size = creation == FA_CREATE_ALWAYS ? 0 : static_cast<FSIZE_t>(metadata.st_size);
    FSIZE_t position = creation == FA_OPEN_APPEND ? size : 0;
    if (position && lseek(fd, position, SEEK_SET) < 0) { error = errno; close(fd); return v2_fatfs_result(error); }
    std::memset(file, 0, sizeof(*file));
    file->flag = mode;
    file->fptr = position;
    file->obj.objsize = size;
    *slot = {file, fd, mode, metadata.st_dev, metadata.st_ino};
    return FR_OK;
}

extern "C" FRESULT f_close(FIL *file)
{
    Lock lock;
    if (!lock.held) return FR_NOT_READY;
    Entry *entry = file ? find_entry(file) : nullptr;
    if (!entry) return FR_INVALID_OBJECT;
    int error = 0;
    if ((entry->mode & FA_WRITE) && fsync(entry->fd) != 0) error = errno;
    if (close(entry->fd) != 0 && !error) error = errno;
    *entry = {};
    return v2_fatfs_result(error);
}

extern "C" FRESULT f_read(FIL *file, void *buffer, UINT count, UINT *read_count)
{
    if (!read_count || (!buffer && count)) return FR_INVALID_PARAMETER;
    *read_count = 0;
    Lock lock;
    if (!lock.held) return FR_NOT_READY;
    Entry *entry = file ? find_entry(file) : nullptr;
    if (!entry) return FR_INVALID_OBJECT;
    if (!(entry->mode & FA_READ)) return FR_DENIED;
    ssize_t result;
    do { result = read(entry->fd, buffer, count); } while (result < 0 && errno == EINTR);
    if (result < 0) return v2_fatfs_result(errno);
    *read_count = static_cast<UINT>(result);
    file->fptr += *read_count;
    return FR_OK;
}
extern "C" FRESULT f_write(FIL *file, const void *buffer, UINT count, UINT *written)
{
    if (!written || (!buffer && count)) return FR_INVALID_PARAMETER;
    *written = 0;
    Lock lock;
    if (!lock.held) return FR_NOT_READY;
    Entry *entry = file ? find_entry(file) : nullptr;
    if (!entry) return FR_INVALID_OBJECT;
    if (!(entry->mode & FA_WRITE)) return FR_DENIED;
    if (count > std::numeric_limits<FSIZE_t>::max() - file->fptr) return FR_DENIED;
    ssize_t result;
    do { result = write(entry->fd, buffer, count); } while (result < 0 && errno == EINTR);
    if (result < 0) return v2_fatfs_result(errno);
    *written = static_cast<UINT>(result);
    file->fptr += *written;
    if (file->fptr > file->obj.objsize) file->obj.objsize = file->fptr;
    return FR_OK;
}
extern "C" FRESULT f_lseek(FIL *file, FSIZE_t offset)
{
    Lock lock;
    if (!lock.held) return FR_NOT_READY;
    Entry *entry = file ? find_entry(file) : nullptr;
    if (!entry) return FR_INVALID_OBJECT;
    if (offset > file->obj.objsize && !(entry->mode & FA_WRITE)) offset = file->obj.objsize;
    if (offset > file->obj.objsize) {
        if (ftruncate(entry->fd, offset) != 0) return v2_fatfs_result(errno);
        file->obj.objsize = offset;
    }
    if (lseek(entry->fd, offset, SEEK_SET) < 0) return v2_fatfs_result(errno);
    file->fptr = offset;
    return FR_OK;
}
extern "C" FRESULT f_truncate(FIL *file)
{
    Lock lock;
    if (!lock.held) return FR_NOT_READY;
    Entry *entry = file ? find_entry(file) : nullptr;
    if (!entry) return FR_INVALID_OBJECT;
    if (!(entry->mode & FA_WRITE)) return FR_DENIED;
    if (ftruncate(entry->fd, file->fptr) != 0) return v2_fatfs_result(errno);
    file->obj.objsize = file->fptr;
    return FR_OK;
}
