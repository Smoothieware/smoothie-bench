#pragma once

#include <string>
#include <sys/stat.h>

namespace smoothie::server {

enum class SdOpenMode { Read, CreateNew, ReadWrite, TruncateExisting, OpenOrCreate, CreateOrTruncate };

struct SdOpenResult {
    int fd;
    int error;
};

// root_fd must refer to a trusted directory held open for the operation.
// This rejects existing hard links, but does not prevent concurrent changes to
// link counts; it must not replace process-level filesystem isolation.
// Returns an owned descriptor on success and a positive errno on failure.
// Requires openat2; no insecure fallback is used. This per-operation adapter
// does not confine unrelated libc or FatFs calls.
SdOpenResult open_sd_file(int root_fd, const std::string& path, SdOpenMode mode);

// Opens an owned readable directory descriptor using the same containment rules.
// The descriptor alone does not confine later operations or other APIs.
SdOpenResult open_sd_directory(int root_fd, const std::string& path);

// Reads metadata through a constrained descriptor; rejects special files and
// existing multiply linked regular files. Host mutation races still apply.
int stat_sd_entry(int root_fd, const std::string& path, struct stat& info);

// Creates a private directory and returns zero or a positive errno. A pinned
// parent can be moved concurrently by another process; process isolation and
// protection from untrusted host-side mutations are still required.
int create_sd_directory(int root_fd, const std::string& path);

// Atomically moves a regular file or directory without replacing an existing
// destination. The caller must prevent untrusted concurrent host mutations.
int rename_sd_entry(int root_fd, const std::string& from, const std::string& to);
int remove_sd_entry(int root_fd, const std::string& path);

}
