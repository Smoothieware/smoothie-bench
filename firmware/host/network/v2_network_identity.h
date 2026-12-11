#pragma once
#include <stdbool.h>
#include <stdint.h>

// Configure once, before starting firmware tasks. No concurrent calls.
#ifdef __cplusplus
extern "C" {
#endif
bool v2_host_network_set_mac(const uint8_t *mac);
bool v2_host_network_mac(uint8_t *mac);
#ifdef __cplusplus
}
#endif
