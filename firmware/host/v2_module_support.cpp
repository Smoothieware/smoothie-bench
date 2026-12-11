#include "v2_module_support.h"
#include "ConfigReader.h"

namespace smoothie::server {
std::vector<std::string> unsupported_native_modules(ConfigReader& reader)
{
    std::vector<std::string> unsupported;
    // Keep aligned with modules intentionally absent from Makefile.v2.
    for (const char* section : {"lathe", "els", "drillingcycles", "max7219", "st7920", "tm1638"}) {
        ConfigReader::section_map_t settings;
        if (reader.get_section(section, settings) && reader.get_bool(settings, "enable", false))
            unsupported.emplace_back(section);
    }
    for (const char* section : {"mpg", "dro", "button box"}) {
        ConfigReader::sub_section_map_t groups;
        if (!reader.get_sub_sections(section, groups)) continue;
        const std::string name(section);
        const auto common = groups.find("common");
        if (name == "dro" && common != groups.end() && !reader.get_bool(common->second, "enable", true))
            continue;
        for (const auto& group : groups) {
            if (group.first == "common" && name != "mpg") continue;
            if (reader.get_bool(group.second, "enable", name != "mpg"))
                unsupported.push_back(name + "." + group.first);
        }
    }
    return unsupported;
}
}
