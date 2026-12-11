#include <cstdint>

// No STM32 clock, USB mass storage or DFU device exists in a native process.
// A zero clock is reported as unavailable, never a measured physical rate.
uint32_t SystemCoreClock = 0;
extern "C" {
int config_dfu_required = 0;
int config_msc_enable = 0;
bool DFU_requested_detach() { return false; }
void DFU_reset_requested_detach() {}
}
