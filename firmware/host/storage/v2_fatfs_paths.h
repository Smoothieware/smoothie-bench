#pragma once
#include <string>

namespace smoothie::server {
struct FatfsPathResult { std::string path; int error; };
// cwd is a canonical, card-relative path ("." for the root). The returned
// path is lexical and card-relative; callers must still use constrained I/O.
// An input component followed by .. is rejected until it can be verified as
// a directory. This models syntax only, not FatFs case-insensitive lookup.
FatfsPathResult resolve_fatfs_path(const std::string& cwd, const std::string& path);
}
