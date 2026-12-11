#include "v2_fatfs_paths.h"
#include <cerrno>
#include <vector>

namespace smoothie::server {
namespace {
bool separator(char ch) { return ch == '/' || ch == '\\'; }
bool volume_sd(const std::string& path)
{
    return path.size() >= 3 && path[0] == '/' &&
        (path[1] == 's' || path[1] == 'S') && (path[2] == 'd' || path[2] == 'D') &&
        (path.size() == 3 || path[3] == '/');
}
int append_components(const std::string& path, std::vector<std::string>& components, bool cwd)
{
    std::size_t i = 0;
    bool saw_path_component = false;
    while (i < path.size()) {
        while (i < path.size() && separator(path[i])) ++i;
        auto start = i;
        while (i < path.size() && !separator(path[i])) {
            if (static_cast<unsigned char>(path[i]) < ' ' || path[i] == ':') return EINVAL;
            ++i;
        }
        if (start == i) continue;
        std::string part = path.substr(start, i - start);
        if (part == ".") { if (cwd && path != ".") return EINVAL; continue; }
        if (part == "..") {
            if (cwd || saw_path_component) return EINVAL;
            if (components.empty()) return EACCES;
            components.pop_back();
        } else { components.push_back(part); saw_path_component = true; }
    }
    return 0;
}
}

FatfsPathResult resolve_fatfs_path(const std::string& cwd, const std::string& path)
{
    if (cwd.empty() || path.empty() || separator(cwd.front()) || cwd.back() == '/' || cwd.find('\\') != std::string::npos || cwd.find("//") != std::string::npos)
        return {{}, EINVAL};
    std::vector<std::string> components;
    int error = append_components(cwd, components, true);
    if (error) return {{}, error};
    std::string remaining = path;
    bool numbered = remaining.size() >= 2 && remaining[1] == ':';
    if (numbered) {
        if (remaining[0] != '0') return {{}, EINVAL};
        remaining.erase(0, 2);
        if (remaining.empty()) return {{}, EINVAL};
    }
    if (!numbered && volume_sd(remaining)) remaining.erase(0, 3);
    if (remaining.empty()) return {".", 0};
    if (separator(remaining.front())) components.clear();
    error = append_components(remaining, components, false);
    if (error) return {{}, error};
    std::string result;
    for (const auto& component : components) {
        if (!result.empty()) result += '/';
        result += component;
    }
    return {result.empty() ? "." : result, 0};
}
}
