#pragma once
#include <cstdint>
#include <functional>
using StartupFunc_t = std::function<void()>;
void register_startup(StartupFunc_t);
void safe_sleep(uint32_t);
extern uint8_t board_id;
float get_voltage_monitor(const char *);
// SmoothieV2 micro-ROS fork: main.h declares these hooks; firmware code calls
// them only behind microros_hooks::enabled, which is false in the simulator.
class OutputStream;
namespace microros_hooks {
enum Feature : bool { enabled = false };
template <typename Stream> void read_configuration(Stream &config); void recover_configuration();
void firmware_update_failed(); bool legacy_admit(OutputStream &os, const char *line); const char *upload_name(const char *line); void pump_renewals(); bool in_safety_task(); bool tune_cancelled();
void configuration_complete(bool ok);
}
