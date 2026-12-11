#include "v2_network_identity.h"
#include <cstring>

namespace {
uint8_t identity[6];
bool configured = false;
}

extern "C" bool v2_host_network_set_mac(const uint8_t *mac)
{
    if (configured || !mac || (mac[0] & 3) != 2) return false;
    std::memcpy(identity, mac, sizeof(identity));
    configured = true;
    return true;
}

extern "C" bool v2_host_network_mac(uint8_t *mac)
{
    if (!mac || !configured) return false;
    std::memcpy(mac, identity, sizeof(identity));
    return true;
}
