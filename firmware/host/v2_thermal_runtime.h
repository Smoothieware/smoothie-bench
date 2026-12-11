#pragma once

#include "thermal_model.h"
#include <smoothie/v2/thermal_runtime.h>
#include <string>
#include <vector>

namespace smoothie::server {

using ThermalBinding = v2::ThermalBinding;
using ThermalObservation = v2::ThermalObservation;

// Install once after firmware modules allocate pins and before ticker startup.
// The bindings and observer are owned by the firmware process for its lifetime.
bool v2_thermal_start(const std::vector<ThermalBinding>& bindings);
bool v2_thermal_healthy();
// The bindings given to v2_thermal_start (empty before it). Read-only after startup.
const std::vector<ThermalBinding>& v2_thermal_bindings();

std::optional<ThermalObservation> v2_thermal_observe(const std::string& sensor_channel);

}
