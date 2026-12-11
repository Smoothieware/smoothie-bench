#pragma once
#include <smoothie/models/thermal_model.h>

// Preserve the server boundary while physics has one canonical implementation.
namespace smoothie::server {
using models::ThermalConfig;
using models::BetaThermistorConfig;
using models::ThermalModel;
using models::ThermalFeedback;
using models::beta_thermistor_adc;
}
