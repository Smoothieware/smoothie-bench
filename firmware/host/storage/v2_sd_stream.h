#pragma once
#include <ios>
#include <iostream>
#include <memory>
#include <string>
#include <ext/stdio_sync_filebuf.h>
class V2SdFileStream : public std::iostream {
public:
    V2SdFileStream();
    V2SdFileStream(const char *path, std::ios::openmode mode);
    ~V2SdFileStream();
    void open(const char *path, std::ios::openmode mode);
    void open(const std::string& path, std::ios::openmode mode) { open(path.c_str(), mode); }
    bool is_open() const;
    void close();
private:
    struct ClosedBuffer : std::streambuf {};
    ClosedBuffer closed_buffer_;
    FILE *file_ = nullptr;
    std::unique_ptr<__gnu_cxx::stdio_sync_filebuf<char>> buffer_;
};
