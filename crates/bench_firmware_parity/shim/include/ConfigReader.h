// Stand-in for the firmware's ConfigReader: every section holds the values the harness passed in.
#pragma once
#include <map>
#include <string>

class ConfigReader {
    public:
        typedef std::map<std::string, double> section_map_t;
        section_map_t values;

        bool get_section(const char*, section_map_t& m) { m = values; return true; }
        float get_float(const section_map_t& m, const char* key, float def) {
            auto i = m.find(key);
            return i == m.end() ? def : static_cast<float>(i->second);
        }
        double get_double(const section_map_t& m, const char* key, double def) {
            auto i = m.find(key);
            return i == m.end() ? def : i->second;
        }
        bool get_bool(const section_map_t& m, const char* key, bool def) {
            auto i = m.find(key);
            return i == m.end() ? def : i->second != 0.0;
        }
};
