#pragma once
#include <string>

namespace mk {
// The host folder that holds the board's "/sd".
void set_sd_root(const std::string& path);
std::string host_path(const char* firmware_path);
}
