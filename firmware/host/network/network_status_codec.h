#pragma once

#include "mac_address.h"
#include "network_status.h"
#include <array>
#include <cstddef>
#include <cstdint>

namespace smoothie::server {
// Observation protocol version 1 does not imply V1 firmware support.
inline constexpr std::size_t network_status_wire_size = 48;
using NetworkStatusPacket = std::array<std::uint8_t, network_status_wire_size>;

struct NetworkStatusDecodeResult {
    NetworkStatus snapshot{};
    int error{0};
};

// Return zero or EINVAL. Failure clears the packet.
int encode_network_status(const NetworkStatus&, NetworkStatusPacket&) noexcept;
// Malformed packets return EPROTO; invalid expected MAC returns EINVAL.
// Failure clears the snapshot. Freshness and sequence ordering are caller policy.
NetworkStatusDecodeResult decode_network_status(const std::uint8_t*, std::size_t,
                                              const MacAddress&) noexcept;
}
