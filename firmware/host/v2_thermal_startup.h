#pragma once
class ConfigReader;
namespace smoothie::server {
// Called after configured firmware pins and ADC channels have been allocated.
bool v2_configure_thermal_feedback(ConfigReader& reader);
}
