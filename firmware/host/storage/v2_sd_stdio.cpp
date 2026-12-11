#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "v2_sd_stdio.h"
#include "ff.h"
#include <cerrno>
#include <climits>
#include <cstdint>
#include <cstring>
#include <limits>
#include <new>

namespace {
struct Stream { FIL file{}; bool append = false; };
int error_number(FRESULT result)
{
    switch (result) {
    case FR_NO_FILE: case FR_NO_PATH: return ENOENT;
    case FR_EXIST: return EEXIST;
    case FR_DENIED: case FR_WRITE_PROTECTED: return EACCES;
    case FR_LOCKED: return EBUSY;
    case FR_TOO_MANY_OPEN_FILES: return EMFILE;
    case FR_NOT_ENOUGH_CORE: return ENOMEM;
    case FR_INVALID_NAME: case FR_INVALID_PARAMETER: return EINVAL;
    default: return EIO;
    }
}
ssize_t read_stream(void *cookie, char *buffer, size_t size)
{
    auto *stream = static_cast<Stream *>(cookie);
    UINT requested = size > UINT_MAX ? UINT_MAX : static_cast<UINT>(size);
    UINT transferred = 0;
    FRESULT result = f_read(&stream->file, buffer, requested, &transferred);
    if (result != FR_OK) { errno = error_number(result); return -1; }
    return transferred;
}
ssize_t write_stream(void *cookie, const char *buffer, size_t size)
{
    auto *stream = static_cast<Stream *>(cookie);
    if (stream->append) {
        FRESULT result = f_lseek(&stream->file, f_size(&stream->file));
        if (result != FR_OK) { errno = error_number(result); return -1; }
    }
    UINT requested = size > UINT_MAX ? UINT_MAX : static_cast<UINT>(size);
    UINT transferred = 0;
    FRESULT result = f_write(&stream->file, buffer, requested, &transferred);
    if (result != FR_OK) { errno = error_number(result); return -1; }
    return transferred;
}
int seek_stream(void *cookie, off64_t *offset, int origin)
{
    auto *stream = static_cast<Stream *>(cookie);
    uint64_t base;
    if (origin == SEEK_SET) base = 0;
    else if (origin == SEEK_CUR) base = f_tell(&stream->file);
    else if (origin == SEEK_END) base = f_size(&stream->file);
    else { errno = EINVAL; return -1; }
    uint64_t limit = std::numeric_limits<FSIZE_t>::max();
    if (limit > static_cast<uint64_t>(INT64_MAX)) limit = INT64_MAX;
    if (base > limit || *offset < -static_cast<int64_t>(base) ||
        *offset > static_cast<int64_t>(limit - base)) {
        errno = EINVAL;
        return -1;
    }
    FSIZE_t position = static_cast<FSIZE_t>(static_cast<int64_t>(base) + *offset);
    FRESULT result = f_lseek(&stream->file, position);
    if (result != FR_OK) { errno = error_number(result); return -1; }
    *offset = f_tell(&stream->file);
    return 0;
}
int close_stream(void *cookie)
{
    auto *stream = static_cast<Stream *>(cookie);
    FRESULT result = f_close(&stream->file);
    delete stream;
    if (result != FR_OK) { errno = error_number(result); return -1; }
    return 0;
}
}

extern "C" FILE *v2_sd_fopen(const char *path, const char *mode)
{
    if (!path || !mode || !*mode) { errno = EINVAL; return nullptr; }
    char access = *mode++;
    if (access != 'r' && access != 'w' && access != 'a') { errno = EINVAL; return nullptr; }
    bool plus = false, binary = false;
    for (; *mode; ++mode) {
        if (*mode == '+' && !plus) plus = true;
        else if (*mode == 'b' && !binary) binary = true;
        else { errno = EINVAL; return nullptr; }
    }
    BYTE flags = access == 'r' ? FA_READ : FA_WRITE;
    if (plus) flags |= FA_READ | FA_WRITE;
    if (access == 'w') flags |= FA_CREATE_ALWAYS;
    if (access == 'a') flags |= FA_OPEN_APPEND;
    auto *stream = new (std::nothrow) Stream;
    if (!stream) { errno = ENOMEM; return nullptr; }
    stream->append = access == 'a';
    FRESULT result = f_open(&stream->file, path, flags);
    if (result != FR_OK) { delete stream; errno = error_number(result); return nullptr; }
    cookie_io_functions_t functions{read_stream, write_stream, seek_stream, close_stream};
    const char *cookie_mode = plus ? (access == 'r' ? "r+" : access == 'w' ? "w+" : "a+") :
                                   (access == 'r' ? "r" : access == 'w' ? "w" : "a");
    FILE *file = fopencookie(stream, cookie_mode, functions);
    if (!file) { int error = errno; f_close(&stream->file); delete stream; errno = error; }
    return file;
}
