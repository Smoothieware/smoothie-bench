#include "v2_fatfs_internal.h"
#include "v2_sd_volume.h"
#include <cerrno>
#include <cstring>
#include <ctime>
#include <limits>

extern "C" int v2_host_sd_root(void);
namespace { FATFS *mounted_volume = nullptr; }
FRESULT v2_fatfs_result(int error)
{
    switch (error) {
    case 0: return FR_OK;
    case EEXIST: return FR_EXIST;
    case ENOENT: case ENOTDIR: return FR_NO_PATH;
    case EINVAL: return FR_INVALID_NAME;
    case EACCES: case EPERM: case ELOOP: case EXDEV: case ENOTEMPTY: return FR_DENIED;
    case ENODEV: case EBADF: return FR_NOT_READY;
    case EROFS: return FR_WRITE_PROTECTED;
    case ENOMEM: return FR_NOT_ENOUGH_CORE;
    case EALREADY: case EBUSY: return FR_LOCKED;
    case ENOSPC: return FR_DENIED;
    default: return FR_DISK_ERR;
    }
}

// The host volume is backed by a directory descriptor, not a FatFs block
// device. This implements only the calls below; remaining calls must be
// provided before the complete firmware can link and use the virtual card.
extern "C" FRESULT f_mount(FATFS *fs, const TCHAR *path, BYTE option)
{
    (void)option; // Host directory availability is validated eagerly.
    if (!path || std::strcmp(path, "sd") != 0) return FR_INVALID_DRIVE;
    if (fs) {
        int error = v2_sd_volume_initialize(v2_host_sd_root());
        if (error) return v2_fatfs_result(error);
        error = v2_fatfs_enumeration_initialize();
        if (error) { v2_sd_volume_shutdown(); return v2_fatfs_result(error); }
        error = v2_fatfs_files_initialize();
        if (error) { v2_fatfs_enumeration_shutdown(); v2_sd_volume_shutdown(); }
        else { fs->csize = 1; mounted_volume = fs; }
        return v2_fatfs_result(error);
    }
    int error = v2_fatfs_enumeration_busy();
    if (!error) error = v2_fatfs_files_busy();
    if (error) return v2_fatfs_result(error);
    error = v2_fatfs_files_shutdown();
    if (!error) error = v2_fatfs_enumeration_shutdown();
    if (!error) error = v2_sd_volume_shutdown();
    if (!error) mounted_volume = nullptr;
    return v2_fatfs_result(error);
}
extern "C" FRESULT f_getfree(const TCHAR *path, DWORD *count, FATFS **fs)
{
    if (!path || !count || !fs) return FR_INVALID_PARAMETER;
    if (!mounted_volume) return FR_NOT_READY;
    uint32_t sectors = 0;
    int error = v2_sd_volume_free_sectors(path, &sectors);
    if (error) return v2_fatfs_result(error);
    *count = sectors;
    *fs = mounted_volume;
    return FR_OK;
}
extern "C" FRESULT f_chdir(const TCHAR *path) { return v2_fatfs_result(v2_sd_volume_chdir(path)); }
extern "C" FRESULT f_mkdir(const TCHAR *path) { return v2_fatfs_result(v2_sd_volume_mkdir(path)); }
extern "C" FRESULT f_rename(const TCHAR *from, const TCHAR *to) { return v2_fatfs_result(v2_fatfs_guarded_rename(from, to)); }

FRESULT v2_fatfs_fill_info(const char *name, const struct stat& metadata, FILINFO *info)
{
    if (S_ISREG(metadata.st_mode) && (metadata.st_size < 0 ||
        static_cast<unsigned long long>(metadata.st_size) > std::numeric_limits<FSIZE_t>::max())) return FR_DENIED;
    std::size_t end = std::strlen(name);
    while (end && (name[end - 1] == '/' || name[end - 1] == '\\')) --end;
    std::size_t start = end;
    while (start && name[start - 1] != '/' && name[start - 1] != '\\') --start;
    if (end - start >= sizeof(info->fname)) return FR_INVALID_NAME;
    std::memset(info, 0, sizeof(*info));
    std::memcpy(info->fname, name + start, end - start);
    info->fsize = S_ISDIR(metadata.st_mode) ? 0 : static_cast<FSIZE_t>(metadata.st_size);
    if (S_ISDIR(metadata.st_mode)) info->fattrib |= AM_DIR;
    if (!(metadata.st_mode & S_IWUSR)) info->fattrib |= AM_RDO;
    std::tm converted{};
    if (!gmtime_r(&metadata.st_mtime, &converted)) converted = {};
    {
        if (converted.tm_year < 80) { converted.tm_year = 80; converted.tm_mon = 0; converted.tm_mday = 1; }
        if (converted.tm_year > 207) { converted.tm_year = 207; converted.tm_mon = 11; converted.tm_mday = 31; }
        info->fdate = static_cast<WORD>(((converted.tm_year - 80) << 9) | ((converted.tm_mon + 1) << 5) | converted.tm_mday);
        info->ftime = static_cast<WORD>((converted.tm_hour << 11) | (converted.tm_min << 5) | (converted.tm_sec / 2));
    }
    return FR_OK;
}

extern "C" FRESULT f_stat(const TCHAR *path, FILINFO *info)
{
    struct stat metadata{};
    int error = v2_sd_volume_stat(path, &metadata);
    if (error == ENOENT) return FR_NO_FILE;
    if (error) return v2_fatfs_result(error);
    return info ? v2_fatfs_fill_info(path, metadata, info) : FR_OK;
}

extern "C" FRESULT f_unlink(const TCHAR *path)
{
    int error = v2_fatfs_guarded_remove(path);
    return error == ENOENT ? FR_NO_FILE : v2_fatfs_result(error);
}
