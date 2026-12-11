#pragma once

#include "mac_address.h"
#include "network_status.h"
#include <cstdint>

namespace smoothie::server {
// Normalizes raw stack facts into a snapshot the codec accepts, never claiming
// more than the stack reported: a failed worker, down carrier or unusable
// address yields stack-down with cleared addresses, and a lease needs stack-up.
// The caller samples the monotonic clock before observing the stack.
NetworkStatus make_network_status(const NetworkStackObservation&, const MacAddress&,
                                  std::uint64_t capture_monotonic_ns,
                                  std::uint64_t sequence) noexcept;
}
