#include "network_status_snapshot.h"
#include <algorithm>
#include <cerrno>

namespace smoothie::server {
namespace {
bool usable_unicast(std::uint32_t address) noexcept
{
    const auto first_octet = address >> 24;
    return first_octet > 0 && first_octet < 224 && first_octet != 127;
}
}

NetworkStatus make_network_status(const NetworkStackObservation& observed, const MacAddress& mac,
                                  std::uint64_t capture_monotonic_ns, std::uint64_t sequence) noexcept
{
    NetworkStatus status{};
    std::copy(mac.begin(), mac.end(), status.mac);
    status.capture_monotonic_ns = capture_monotonic_ns;
    status.sequence = sequence;
    status.worker_errno = observed.worker_present && observed.worker_failed ? EIO : 0;
    status.carrier = observed.owner_link_up && !status.worker_errno;
    status.stack_up = observed.stack_up && status.carrier && usable_unicast(observed.ipv4_address);
    if (status.stack_up) {
        status.ipv4_address = observed.ipv4_address;
        status.ipv4_netmask = observed.ipv4_netmask;
        status.ipv4_gateway = observed.ipv4_gateway;
    }
    status.dhcp_leased = status.stack_up && observed.dhcp_leased;
    return status;
}
}
