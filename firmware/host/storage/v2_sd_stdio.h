#pragma once
#include <stdio.h>
#ifdef __cplusplus
extern "C" {
#endif
FILE *v2_sd_fopen(const char *path, const char *mode);
int v2_sd_unlink(const char *path);
int v2_sd_remove(const char *path);
int v2_sd_rename(const char *from, const char *to);
#ifdef __cplusplus
}
#endif
