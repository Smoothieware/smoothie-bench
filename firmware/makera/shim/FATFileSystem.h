// The SD card is a host folder; only the FatFs path limit and SDFAT are used.
#pragma once
#include "SDFAT.h"
#define FATFS_PATH_MAX 260
#ifndef NAME_MAX
#define NAME_MAX 255
#endif
