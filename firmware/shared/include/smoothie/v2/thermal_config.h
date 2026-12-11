// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once
#include <smoothie/v2/thermal_runtime.h>
class ConfigReader;
namespace smoothie::v2 {
struct ThermalConfiguration {
    std::vector<ThermalBinding> bindings;
    std::string error;
};
// Validate explicit enabled firmware heater/thermistor topology before installing callbacks.
std::string validate_thermal_bindings(ConfigReader&, const std::vector<ThermalBinding>&);
// Typed reader after strict model syntax validation, or legacy firmware parsing.
ThermalConfiguration read_thermal_configuration(ConfigReader&, const std::string& section="thermal");
}
