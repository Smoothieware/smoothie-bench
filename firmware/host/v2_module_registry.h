#pragma once

class ConfigReader;

namespace smoothie::server {

// Invoke the firmware's registered module creators once, in linker order.
// Like firmware startup, creator return values are left to each creator to log.
void v2_load_registered_modules(ConfigReader &config);

}
