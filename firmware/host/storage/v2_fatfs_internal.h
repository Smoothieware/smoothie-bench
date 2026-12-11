#pragma once
#include "ff.h"
#include <sys/stat.h>
FRESULT v2_fatfs_result(int error);
FRESULT v2_fatfs_fill_info(const char *name, const struct stat& metadata, FILINFO *info);
int v2_fatfs_enumeration_initialize();
int v2_fatfs_enumeration_shutdown();
int v2_fatfs_enumeration_busy();
int v2_fatfs_files_initialize();
int v2_fatfs_files_busy();
int v2_fatfs_files_shutdown();
int v2_fatfs_guarded_remove(const char *path);
int v2_fatfs_guarded_rename(const char *from, const char *to);
