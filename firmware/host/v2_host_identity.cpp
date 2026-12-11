#include "v2_network_identity.h"

#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <string>

std::string get_mcu()
{
    return "Smoothie V2 native simulator (synthetic identity)";
}

extern "C" void get_uid(uint32_t *buffer, size_t length)
{
    if (length == 0) return;
    uint8_t mac[6];
    if (!buffer || !v2_host_network_mac(mac)) std::abort();
    // Prefix the injected six-byte MAC to make this explicitly synthetic;
    // distinct valid MACs map to distinct identifiers within this process.
    const uint32_t uid[3] = {
        0x53494d32U,
        (uint32_t(mac[0]) << 24) | (uint32_t(mac[1]) << 16) | (uint32_t(mac[2]) << 8) | mac[3],
        (uint32_t(mac[4]) << 8) | mac[5]
    };
    for (size_t i = 0; i < length && i < 3; ++i) buffer[i] = uid[i];
}
