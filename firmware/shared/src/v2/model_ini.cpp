// SPDX-License-Identifier: GPL-2.0-or-later
#include <smoothie/v2/model_ini.h>
#include "StringUtils.h"
#include <sstream>
#include <utility>
namespace smoothie { namespace v2 {
namespace {
bool identifier(const std::string& value)
{
    return !value.empty() && value.find_first_not_of(
        "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-") == std::string::npos;
}

}
bool read_model_ini(std::istream& input, const std::set<std::string>& allowed,
                    std::map<std::string,std::string>& result)
{
    result.clear();
    std::map<std::string,std::string> sections_text;
    std::string bytes(65537, '\0');
    input.read(&bytes[0], static_cast<std::streamsize>(bytes.size()));
    const auto count = input.gcount();
    if (input.bad() || (input.fail() && !input.eof()) || count > 65536) return false;
    bytes.resize(static_cast<std::size_t>(count));
    if (bytes.find('\0') != std::string::npos) return false;
    std::istringstream lines(bytes);
    std::string line, section;
    std::set<std::string> sections, keys;
    while (std::getline(lines, line)) {
        line = stringutils::trim(line.substr(0, line.find_first_of("#;")));
        if (line.empty()) continue;
        if (line.front() == '[') {
            if (line.back() != ']') return false;
            section = stringutils::trim(line.substr(1, line.size() - 2));
            if (!allowed.count(section) ||
                !sections.insert(section).second) return false;
            sections_text[section] = "[" + section + "]\n";
            continue;
        }
        const auto equals = line.find('=');
        if (section.empty() || equals == std::string::npos) return false;
        const auto key = stringutils::trim(line.substr(0, equals));
        const auto dot = key.find('.');
        if (dot == std::string::npos || key.find('.', dot + 1) != std::string::npos) return false;
        const auto group = stringutils::trim(key.substr(0, dot));
        const auto field = stringutils::trim(key.substr(dot + 1));
        const auto value = stringutils::trim(line.substr(equals + 1));
        const auto canonical = group + "." + field;
        if (!identifier(group) || !identifier(field) || value.empty() ||
            !keys.insert(section + ":" + canonical).second) return false;
        sections_text[section] += canonical + "=" + value + "\n";
    }
    if (sections.empty()) return false;
    result = std::move(sections_text);
    return true;
}

} }
