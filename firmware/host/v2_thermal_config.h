#pragma once

#include "v2_thermal_runtime.h"
#include <smoothie/v2/thermal_config.h>
#include <string>
#include <vector>

class ConfigReader;
namespace smoothie::server {
using ThermalConfiguration = v2::ThermalConfiguration;
// An absent section means no synthetic heaters; a present invalid section fails.
ThermalConfiguration read_v2_thermal_config(ConfigReader& reader);
}
