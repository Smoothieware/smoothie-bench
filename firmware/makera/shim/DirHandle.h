// mbed's directory entries carry a directory flag, a size and FAT date/time words.
#pragma once
#include <sys/stat.h>
struct dirent { char d_name[256]; int d_isdir; long d_fsize; unsigned short d_date, d_time; };
struct MkDir;
typedef MkDir DIR;
dirent *readdir(DIR *dir);
int closedir(DIR *dir);
