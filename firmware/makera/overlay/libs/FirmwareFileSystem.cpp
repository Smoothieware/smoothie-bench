// Host files for the firmware's "/sd" paths. Anything outside /sd does not exist.
#include "FirmwareFileSystem.h"

#include <cstdarg>
#include <cstring>
#include <filesystem>
#include <string>
#include <vector>

#include "makera_fs.h"

namespace {
std::string root = "/nonexistent";
}
namespace mk {
void set_sd_root(const std::string& path) { root = path; }
std::string host_path(const char* firmware_path)
{
    const std::string path = firmware_path ? firmware_path : "";
    if (path != "/sd" && path.rfind("/sd/", 0) != 0) return "/nonexistent" + path;
    const auto inside = std::filesystem::path(path.substr(3)).lexically_normal().string();
    if (inside.rfind("/..", 0) == 0) return "/nonexistent";
    // smoothie-bench calls every board's settings file config.ini; the Makera
    // firmware looks for config.txt.
    if (inside == "/config.txt" && !std::filesystem::exists(root + inside)) return root + "/config.ini";
    return root + (inside == "." ? "" : inside);
}
}

struct MkDir {
    std::vector<dirent> entries;
    size_t next{0};
};
dirent *readdir(DIR *dir) { return dir->next < dir->entries.size() ? &dir->entries[dir->next++] : nullptr; }
int closedir(DIR *dir) { delete dir; return 0; }

namespace fwfs {
FILE *fopen(const char *path, const char *mode) { return ::fopen(mk::host_path(path).c_str(), mode); }
FILE *freopen(const char *path, const char *mode, FILE *stream) { return ::freopen(mk::host_path(path).c_str(), mode, stream); }
int fclose(FILE *stream) { return stream ? ::fclose(stream) : EOF; }
size_t fread(void *ptr, size_t size, size_t count, FILE *stream) { return ::fread(ptr, size, count, stream); }
size_t fwrite(const void *ptr, size_t size, size_t count, FILE *stream) { return ::fwrite(ptr, size, count, stream); }
int fprintf(FILE *stream, const char *format, ...)
{
    va_list args;
    va_start(args, format);
    const int result = ::vfprintf(stream, format, args);
    va_end(args);
    return result;
}
char *fgets(char *str, int count, FILE *stream) { return ::fgets(str, count, stream); }
int fputs(const char *str, FILE *stream) { return ::fputs(str, stream); }
int fseek(FILE *stream, long offset, int origin) { return ::fseek(stream, offset, origin); }
long ftell(FILE *stream) { return ::ftell(stream); }
int fgetc(FILE *stream) { return ::fgetc(stream); }
int fputc(int ch, FILE *stream) { return ::fputc(ch, stream); }
int fgetpos(FILE *stream, fpos_t *pos) { return ::fgetpos(stream, pos); }
int fsetpos(FILE *stream, const fpos_t *pos) { return ::fsetpos(stream, pos); }
int feof(FILE *stream) { return ::feof(stream); }
int remove(const char *path) { return ::remove(mk::host_path(path).c_str()); }
int rename(const char *old_path, const char *new_path) { return ::rename(mk::host_path(old_path).c_str(), mk::host_path(new_path).c_str()); }
DIR *opendir(const char *path)
{
    std::error_code error;
    std::filesystem::directory_iterator it(mk::host_path(path), error), end;
    if (error) return nullptr;
    auto *dir = new MkDir;
    for (; !error && it != end; it.increment(error)) {
        const auto name = it->path().filename().string();
        if (name.rfind(".makera-", 0) == 0) continue;
        dirent entry{};
        std::snprintf(entry.d_name, sizeof entry.d_name, "%s", name.c_str());
        entry.d_isdir = it->is_directory(error) ? 1 : 0;
        entry.d_fsize = entry.d_isdir ? 0 : static_cast<long>(it->file_size(error));
        struct stat info{};
        tm when{};
        if (::stat(it->path().c_str(), &info) == 0 && localtime_r(&info.st_mtime, &when)) {
            entry.d_date = static_cast<unsigned short>(((when.tm_year - 80) << 9) | ((when.tm_mon + 1) << 5) | when.tm_mday);
            entry.d_time = static_cast<unsigned short>((when.tm_hour << 11) | (when.tm_min << 5) | (when.tm_sec / 2));
        }
        dir->entries.push_back(entry);
    }
    return dir;
}
int mkdir(const char *path, int mode) { return ::mkdir(mk::host_path(path).c_str(), mode); }
}
