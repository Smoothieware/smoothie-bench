#pragma once
#include <string>
#include <vector>
class ConfigReader;
namespace smoothie::server {
// Native source-list omissions only, not certification of linked hardware.
// Uses firmware enable defaults; retains ConfigReader usability for startup.
std::vector<std::string> unsupported_native_modules(ConfigReader&);
}
