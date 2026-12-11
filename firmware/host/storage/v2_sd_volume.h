#pragma once
#include <sys/stat.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
// Initialize once, before concurrent operations. Duplicates root_fd; caller
// retains ownership of the original descriptor. Returns zero or positive errno.
int v2_sd_volume_initialize(int root_fd);
// These operations share the firmware's per-process working directory.
int v2_sd_volume_chdir(const char *path);
int v2_sd_volume_mkdir(const char *path);
typedef int (*v2_sd_check_entry)(const struct stat *info);
int v2_sd_volume_rename(const char *from, const char *to);
int v2_sd_volume_rename_checked(const char *from, const char *to, v2_sd_check_entry check);
int v2_sd_volume_stat(const char *path, struct stat *info);
int v2_sd_volume_free_sectors(const char *path, uint32_t *sectors);
enum v2_sd_file_mode { V2_SD_READ, V2_SD_CREATE_NEW, V2_SD_READ_WRITE,
                       V2_SD_OPEN_OR_CREATE, V2_SD_CREATE_OR_TRUNCATE };
// Caller owns returned file or directory descriptors on success.
int v2_sd_volume_open_file(const char *path, enum v2_sd_file_mode mode, int *fd);
int v2_sd_volume_open_directory(const char *path, int *fd);
int v2_sd_volume_remove(const char *path);
int v2_sd_volume_remove_checked(const char *path, v2_sd_check_entry check);
// Owner calls shutdown only after all volume users have stopped.
int v2_sd_volume_shutdown(void);
#ifdef __cplusplus
}
#endif
