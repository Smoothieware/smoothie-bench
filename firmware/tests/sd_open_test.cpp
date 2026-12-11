#include "sd_open.h"
#include "v2_fatfs_paths.h"

#include <cassert>
#include <cerrno>
#include <fcntl.h>
#include <filesystem>
#include <fstream>
#include <string>
#include <unistd.h>

using smoothie::server::SdOpenMode;
using smoothie::server::open_sd_file;
using smoothie::server::open_sd_directory;
using smoothie::server::create_sd_directory;
using smoothie::server::rename_sd_entry;

int main()
{
    namespace fs = std::filesystem;
    fs::create_directories("output/card/sub");
    fs::create_directories("output/other");
    std::ofstream("output/other/secret") << "secret";
    fs::create_symlink("../other/secret", "output/card/escape");
    fs::create_directory_symlink("../../other", "output/card/sub/escape");
    fs::create_hard_link("output/other/secret", "output/card/hardlink");
    int root = ::open("output/card", O_PATH | O_DIRECTORY | O_CLOEXEC);
    assert(root >= 0);

    auto directory = open_sd_directory(root, "/sd/sub");
    assert(directory.fd >= 0 && directory.error == 0);
    assert(::close(directory.fd) == 0);
    auto card_root = open_sd_directory(root, "/sd");
    assert(card_root.fd >= 0 && ::close(card_root.fd) == 0);
    assert(open_sd_directory(root, "/sd/sub/escape").fd == -1);
    assert(open_sd_directory(root, "/sd/../other").fd == -1);
    assert(open_sd_directory(root, "/etc").fd == -1);
    assert(open_sd_directory(root, std::string("sub\0escape", 10)).fd == -1);
    assert(open_sd_directory(root, "/sd/missing").error == ENOENT);

    assert(create_sd_directory(root, "/sd/sub/new") == 0);
    assert(create_sd_directory(root, "/sd/sub/new") == EEXIST);
    assert(create_sd_directory(root, "/sd/sub/escape/created") != 0);
    assert(create_sd_directory(root, "/sd/../other/created") != 0);
    assert(create_sd_directory(root, "/sd/sub/..") != 0);
    assert(create_sd_directory(root, "/sd/missing/created") == ENOENT);
    assert(!fs::exists("output/other/created"));

    auto created = open_sd_file(root, "/sd/sub/config.ini", SdOpenMode::CreateNew);
    assert(created.fd >= 0 && created.error == 0);
    assert(::write(created.fd, "value", 5) == 5);
    assert(::close(created.fd) == 0);
    auto read = open_sd_file(root, "/sd/sub/config.ini", SdOpenMode::Read);
    assert(read.fd >= 0 && read.error == 0);
    char buffer[6]{};
    assert(::read(read.fd, buffer, 5) == 5);
    assert(std::string(buffer) == "value");
    assert(::close(read.fd) == 0);

    auto open_or_create = open_sd_file(root, "/sd/sub/created.txt", SdOpenMode::OpenOrCreate);
    assert(open_or_create.fd >= 0 && ::write(open_or_create.fd, "old", 3) == 3 && ::close(open_or_create.fd) == 0);
    auto create_always = open_sd_file(root, "/sd/sub/created.txt", SdOpenMode::CreateOrTruncate);
    assert(create_always.fd >= 0 && ::write(create_always.fd, "x", 1) == 1 && ::close(create_always.fd) == 0);
    std::ifstream just_created("output/card/sub/created.txt");
    std::string created_value; just_created >> created_value; assert(created_value == "x");
    assert(open_sd_file(root, "/sd/hardlink", SdOpenMode::CreateOrTruncate).error == EACCES);

    auto write_existing = open_sd_file(root, "/sd/sub/config.ini", SdOpenMode::ReadWrite);
    assert(write_existing.fd >= 0 && ::pwrite(write_existing.fd, "V", 1, 0) == 1);
    assert(::close(write_existing.fd) == 0);
    auto truncate_existing = open_sd_file(root, "/sd/sub/config.ini", SdOpenMode::TruncateExisting);
    assert(truncate_existing.fd >= 0);
    assert(::write(truncate_existing.fd, "new", 3) == 3);
    assert(::close(truncate_existing.fd) == 0);
    std::ifstream updated("output/card/sub/config.ini");
    std::string updated_value; updated >> updated_value; assert(updated_value == "new");
    assert(open_sd_file(root, "/sd/missing", SdOpenMode::TruncateExisting).error == ENOENT);
    assert(open_sd_file(root, "/sd/hardlink", SdOpenMode::TruncateExisting).error == EACCES);
    std::ifstream outside("output/other/secret");
    std::string outside_value; outside >> outside_value; assert(outside_value == "secret");

    assert(rename_sd_entry(root, "/sd/sub/config.ini", "/sd/sub/new/moved.ini") == 0);
    assert(fs::exists("output/card/sub/new/moved.ini"));
    assert(rename_sd_entry(root, "/sd/sub/new/moved.ini", "/sd/hardlink") == EEXIST);
    assert(rename_sd_entry(root, "/sd/hardlink", "/sd/sub/new/hardlink") != 0);
    assert(rename_sd_entry(root, "/sd/escape", "/sd/sub/new/symlink") != 0);
    assert(rename_sd_entry(root, "/sd/sub/new/moved.ini", "/sd/sub/escape/moved") != 0);
    assert(rename_sd_entry(root, "/sd/sub/new/moved.ini", "/sd/../other/moved") != 0);
    assert(!fs::exists("output/other/moved"));
    assert(rename_sd_entry(root, "/sd/sub/new/moved.ini", "/sd/sub/config.ini") == 0);

    auto fatfs_path = smoothie::server::resolve_fatfs_path(".", "/sub/config.ini");
    assert(fatfs_path.error == 0);
    auto through_fatfs = open_sd_file(root, fatfs_path.path, SdOpenMode::Read);
    assert(through_fatfs.fd >= 0 && ::close(through_fatfs.fd) == 0);
    auto outside_path = smoothie::server::resolve_fatfs_path(".", "/etc/passwd");
    assert(outside_path.error == 0 && open_sd_file(root, outside_path.path, SdOpenMode::Read).fd < 0);
    assert(smoothie::server::resolve_fatfs_path(".", "/../other/secret").error == EACCES);

    assert(open_sd_file(root, "/sd/sub/config.ini", SdOpenMode::CreateNew).error == EEXIST);
    assert(open_sd_file(root, "/sd/missing", SdOpenMode::Read).error == ENOENT);
    assert(open_sd_file(root, "/sd/../other/secret", SdOpenMode::Read).fd == -1);
    assert(open_sd_file(root, "/etc/passwd", SdOpenMode::Read).fd == -1);
    assert(open_sd_file(root, "/sd/escape", SdOpenMode::Read).fd == -1);
    assert(open_sd_file(root, "/sd/sub/escape/secret", SdOpenMode::Read).fd == -1);
    assert(open_sd_file(root, "/sd/hardlink", SdOpenMode::Read).fd == -1);
    assert(open_sd_file(root, "/sd/escape", SdOpenMode::CreateNew).fd == -1);
    assert(open_sd_file(root, std::string("/sd/sub/config.ini\0x", 20), SdOpenMode::Read).fd == -1);
    assert(::close(root) == 0);
    assert(fs::remove("output/card/escape"));
    assert(fs::remove("output/card/sub/escape"));
    assert(fs::remove("output/card/hardlink"));
}
