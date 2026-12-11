#include "v2_sd_stream.h"
#include "v2_sd_stdio.h"

#include <new>

V2SdFileStream::V2SdFileStream() : std::iostream(nullptr)
{
    std::iostream::rdbuf(&closed_buffer_);
    clear();
}

V2SdFileStream::V2SdFileStream(const char *path, std::ios::openmode mode)
    : V2SdFileStream()
{
    open(path, mode);
}

V2SdFileStream::~V2SdFileStream()
{
    exceptions(std::ios::goodbit);
    if (file_) close();
}

void V2SdFileStream::open(const char *path, std::ios::openmode mode)
{
    if (file_) { setstate(std::ios::failbit); return; }
    const auto flags = mode & ~(std::ios::binary | std::ios::ate);
    const char *stdio_mode = nullptr;
    if (flags == std::ios::in) stdio_mode = "r";
    else if (flags == std::ios::out || flags == (std::ios::out | std::ios::trunc)) stdio_mode = "w";
    else if (flags == (std::ios::in | std::ios::out)) stdio_mode = "r+";
    else if (flags == (std::ios::in | std::ios::out | std::ios::trunc)) stdio_mode = "w+";
    else if (flags == std::ios::app || flags == (std::ios::out | std::ios::app)) stdio_mode = "a";
    else if (flags == (std::ios::in | std::ios::app) || flags == (std::ios::in | std::ios::out | std::ios::app)) stdio_mode = "a+";
    if (!stdio_mode || !path || !(file_ = v2_sd_fopen(path, stdio_mode))) {
        setstate(std::ios::failbit);
        return;
    }
    if ((mode & std::ios::ate) && fseeko(file_, 0, SEEK_END) != 0) {
        fclose(file_); file_ = nullptr; setstate(std::ios::failbit); return;
    }
    buffer_.reset(new (std::nothrow) __gnu_cxx::stdio_sync_filebuf<char>(file_));
    if (!buffer_) { fclose(file_); file_ = nullptr; setstate(std::ios::failbit); return; }
    std::iostream::rdbuf(buffer_.get());
    clear();
}

bool V2SdFileStream::is_open() const { return file_ != nullptr; }

void V2SdFileStream::close()
{
    if (!file_) { setstate(std::ios::failbit); return; }
    const bool sync_failed = buffer_->pubsync() != 0;
    const auto state = rdstate();
    const auto exception_mask = exceptions();
    exceptions(std::ios::goodbit);
    std::iostream::rdbuf(&closed_buffer_);
    buffer_.reset();
    const bool close_failed = fclose(file_) != 0;
    file_ = nullptr;
    clear(state | (sync_failed || close_failed ? std::ios::failbit : std::ios::goodbit));
    exceptions(exception_mask);
}
