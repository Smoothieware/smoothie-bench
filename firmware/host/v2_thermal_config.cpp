#include "v2_thermal_config.h"
namespace smoothie::server {
ThermalConfiguration read_v2_thermal_config(ConfigReader& reader)
{
    return v2::read_thermal_configuration(reader, "simulated thermal");
}
}
