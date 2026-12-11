#pragma once
#include <cstddef>

namespace smoothie::server {

// Restrict the calling process and its future children to filesystem access
// beneath root_fd. This is irreversible and must only run in an isolated child.
// Returns zero or an errno; unsupported Landlock ABI fails closed. Existing
// open descriptors remain usable, and Landlock does not cover all operations
// (including metadata, sockets and hard links already inside the directory).
// It is a building block, not a complete firmware sandbox or exec policy.
int restrict_to_sd_directory(int root_fd);

// Additionally allow read and execute access to explicitly supplied regular
// files or directory trees, for the firmware executable and runtime libraries.
// Callers must choose trusted paths; a directory grants access to its subtree.
int restrict_filesystem(int root_fd, const int *runtime_fds, std::size_t count);

}
