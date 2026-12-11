#include <cstdint>
#include <cstring>

// FreeRTOS stores an IPv4 address in network byte order, so its in-memory bytes
// are the octets expected by the firmware's network configuration routine.
extern "C" void inet_addr_convert(uint32_t address, uint8_t octets[4])
{
    std::memcpy(octets, &address, sizeof(address));
}
