#pragma once
class ConfigReader;
namespace smoothie::server {
// Starts the synthetic thermal bindings of /sd/simulation.ini; rejects [axis], [switch] and [probe].
bool v2_configure_simulation_ini(ConfigReader& reader);
}
