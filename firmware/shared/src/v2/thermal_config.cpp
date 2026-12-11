// SPDX-License-Identifier: GPL-2.0-or-later
#include <smoothie/v2/thermal_config.h>
#include <Pin.h>
#include "ConfigReader.h"

#include <cmath>
#include <locale>
#include <set>
#include <sstream>
#include <utility>

namespace smoothie::v2 {
using models::ThermalFeedback;
namespace {
bool number(const ConfigReader::section_map_t& values, const char *key, double& out)
{
    const auto it = values.find(key);
    if (it == values.end() || it->second.empty()) return false;
    std::istringstream input(it->second);
    input.imbue(std::locale::classic());
    input >> std::noskipws >> out;
    return input && input.peek() == std::char_traits<char>::eof() && std::isfinite(out);
}
}

std::string validate_thermal_bindings(ConfigReader& reader, const std::vector<ThermalBinding>& bindings)
{
    ConfigReader::sub_section_map_t controls;
    reader.get_sub_sections("temperature control", controls);
    std::set<std::pair<int,std::string>> expected;
    for (const auto& control : controls) {
        if (!reader.get_bool(control.second,"enable",false)) continue;
        if (std::string(reader.get_string(control.second,"sensor","thermistor")) != "thermistor")
            return "synthetic thermal feedback supports analog thermistors only: " + control.first;
        // Board defaults vary. Require explicit topology rather than duplicating
        // board pin tables and silently connecting the wrong physical channel.
        const std::string heater = reader.get_string(control.second,"heater_pin","");
        const std::string sensor = reader.get_string(control.second,"thermistor_pin","");
        const int pin = Pin::external_pin_index(heater);
        if (pin < 0 || sensor.size()!=6 || sensor.compare(0,5,"ADC1_")!=0 ||
            sensor[5]<'0' || sensor[5]>'6' || !expected.emplace(pin,sensor).second)
            return "thermal model requires unique explicit heater and ADC pins: " + control.first;
    }
    for (const auto& binding : bindings)
        if (!expected.erase({Pin::external_pin_index(binding.heater_pin),binding.sensor_channel}))
            return "thermal model does not match an enabled firmware heater and sensor";
    if (!expected.empty()) return "thermal model lacks an enabled firmware heater binding";
    return {};
}

ThermalConfiguration read_thermal_configuration(ConfigReader& reader, const std::string& section)
{
    ConfigReader::sections_t sections;
    reader.get_sections(sections);
    if (!sections.count(section)) return {};
    ConfigReader::section_map_t raw;
    ConfigReader::sub_section_map_t groups;
    reader.get_section(section.c_str(), raw);
    reader.get_sub_sections(section.c_str(), groups);
    if (groups.empty()) return {{}, "simulated thermal section has no bindings"};
    const std::set<std::string> keys = {"heater_pin", "sensor_channel", "active_level", "ambient_c",
        "time_constant_seconds", "full_power_rise_c", "initial_c", "reference_ohms", "reference_c",
        "beta_kelvin", "parallel_ohms", "pullup_ohms", "sensor_lag_seconds", "heater_fault", "sensor_fault"};
    for (const auto& entry : raw) {
        auto dot = entry.first.find('.');
        if (dot == std::string::npos || dot == 0 || !groups.count(entry.first.substr(0, dot)) ||
            !keys.count(entry.first.substr(dot + 1)))
            return {{}, "unknown simulated thermal setting: " + entry.first};
    }
    ThermalConfiguration result;
    std::set<int> pins;
    std::set<std::string> sensors;
    for (const auto& group : groups) {
        const auto& v = group.second;
        auto pin = v.find("heater_pin"), sensor = v.find("sensor_channel"), active = v.find("active_level");
        ThermalBinding b{};
        if (pin == v.end() || pin->second.empty() || sensor == v.end() || sensor->second.empty() ||
            active == v.end() || (active->second != "true" && active->second != "false"))
            return {{}, "invalid simulated thermal binding: " + group.first};
        b.heater_pin = pin->second;
        b.sensor_channel = sensor->second;
        b.active_level = active->second == "true";
        if (!Pin::can_address_external(b.heater_pin) ||
            !pins.insert(Pin::external_pin_index(b.heater_pin)).second ||
            b.sensor_channel.size()!=6 || b.sensor_channel.compare(0,5,"ADC1_")!=0 ||
            b.sensor_channel[5]<'0' || b.sensor_channel[5]>'6' ||
            !sensors.insert(b.sensor_channel).second)
            return {{}, "invalid or duplicate thermal channel: " + group.first};
        if (v.count("sensor_lag_seconds") && !number(v,"sensor_lag_seconds",b.sensor_lag_seconds))
            return {{}, "invalid thermal sensor lag: " + group.first};
        if (v.count("heater_fault")) {
            const auto& fault = v.at("heater_fault");
            if (fault == "normal") b.heater_fault = HeaterFault::Normal;
            else if (fault == "disconnected") b.heater_fault = HeaterFault::Disconnected;
            else if (fault == "stuck_on") b.heater_fault = HeaterFault::StuckOn;
            else return {{}, "unknown thermal heater fault: " + group.first};
        }
        if (v.count("sensor_fault")) {
            const auto& fault = v.at("sensor_fault");
            if (fault == "normal") b.sensor_fault = SensorFault::Normal;
            else if (fault == "disconnected") b.sensor_fault = SensorFault::Disconnected;
            else if (fault == "shorted") b.sensor_fault = SensorFault::Shorted;
            else if (fault == "frozen") b.sensor_fault = SensorFault::Frozen;
            else return {{}, "unknown thermal sensor fault: " + group.first};
        }
        if (!number(v, "ambient_c", b.thermal.ambient_c) ||
            !number(v, "time_constant_seconds", b.thermal.time_constant_seconds) ||
            !number(v, "full_power_rise_c", b.thermal.full_power_rise_c) ||
            !number(v, "initial_c", b.initial_c) ||
            !number(v, "reference_ohms", b.sensor.reference_ohms) ||
            !number(v, "reference_c", b.sensor.reference_c) ||
            !number(v, "beta_kelvin", b.sensor.beta_kelvin) ||
            !number(v, "parallel_ohms", b.sensor.parallel_ohms) ||
            !number(v, "pullup_ohms", b.sensor.pullup_ohms) ||
            !ThermalFeedback::create(b.thermal, b.sensor, b.initial_c, 0, false, b.sensor_lag_seconds))
            return {{}, "invalid simulated thermal parameters: " + group.first};
        result.bindings.push_back(std::move(b));
    }
    return result;
}
}
