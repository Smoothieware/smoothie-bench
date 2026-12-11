#include <smoothie/v2/thermal_config.h>
#include "v2_thermal_startup.h"
#include "v2_thermal_config.h"
#include <cstdio>

namespace smoothie::server {
bool v2_configure_thermal_feedback(ConfigReader& reader)
{
    auto config = read_v2_thermal_config(reader);
    if (!config.error.empty()) {
        std::printf("ERROR: %s\n", config.error.c_str());
        return false;
    }
    if (config.bindings.empty()) return true;
    const auto mapping_error = v2::validate_thermal_bindings(reader,config.bindings);
    if (!mapping_error.empty()) {
        std::printf("ERROR: %s\n",mapping_error.c_str());
        return false;
    }
    if (!v2_thermal_start(config.bindings)) {
        std::printf("ERROR: failed to initialize synthetic thermal feedback; check pins and sensor channels\n");
        return false;
    }
    std::printf("INFO: synthetic thermal feedback enabled for %zu channel(s)\n", config.bindings.size());
    return true;
}
}
