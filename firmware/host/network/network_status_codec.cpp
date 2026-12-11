#include "network_status_codec.h"
#include <algorithm>
#include <cerrno>
#include <limits>

namespace smoothie::server {
namespace {
bool local_unicast(const std::uint8_t* mac) noexcept
{
    return (mac[0] & 3) == 2;
}

bool valid_snapshot(const NetworkStatus& value) noexcept
{
    if (!local_unicast(value.mac) || value.worker_errno < 0 ||
        !value.capture_monotonic_ns || !value.sequence) return false;
    if (value.dhcp_leased && !value.stack_up) return false;
    if (!value.stack_up)
        return !value.ipv4_address && !value.ipv4_netmask && !value.ipv4_gateway;
    const auto first_octet = value.ipv4_address >> 24;
    return value.carrier && !value.worker_errno && first_octet > 0 &&
           first_octet < 224 && first_octet != 127;
}

void write_big_endian(std::uint8_t* out, std::uint64_t value, unsigned size) noexcept
{
    for (unsigned i = 0; i < size; ++i) {
        out[size - i - 1] = static_cast<std::uint8_t>(value);
        value >>= 8;
    }
}

std::uint64_t read_big_endian(const std::uint8_t* bytes, unsigned size) noexcept
{
    std::uint64_t value = 0;
    for (unsigned i = 0; i < size; ++i) value = (value << 8) | bytes[i];
    return value;
}
}

int encode_network_status(const NetworkStatus& value, NetworkStatusPacket& packet) noexcept
{
    packet.fill(0);
    if (!valid_snapshot(value)) return EINVAL;
    packet[0] = 'S'; packet[1] = 'S'; packet[2] = 'N'; packet[3] = '1';
    packet[4] = (value.carrier ? 1 : 0) | (value.stack_up ? 2 : 0) |
                (value.dhcp_leased ? 4 : 0);
    std::copy_n(value.mac, 6, packet.begin() + 8);
    write_big_endian(packet.data() + 16, value.ipv4_address, 4);
    write_big_endian(packet.data() + 20, value.ipv4_netmask, 4);
    write_big_endian(packet.data() + 24, value.ipv4_gateway, 4);
    write_big_endian(packet.data() + 28, static_cast<std::uint32_t>(value.worker_errno), 4);
    write_big_endian(packet.data() + 32, value.capture_monotonic_ns, 8);
    write_big_endian(packet.data() + 40, value.sequence, 8);
    return 0;
}

NetworkStatusDecodeResult decode_network_status(const std::uint8_t* bytes, std::size_t size,
                                              const MacAddress& expected_mac) noexcept
{
    if (!local_unicast(expected_mac.data())) return {{}, EINVAL};
    if (!bytes || size != network_status_wire_size) return {{}, EPROTO};
    if (bytes[0] != 'S' || bytes[1] != 'S' || bytes[2] != 'N' || bytes[3] != '1' ||
        (bytes[4] & ~7) || bytes[5] || bytes[6] || bytes[7] || bytes[14] || bytes[15] ||
        !std::equal(expected_mac.begin(), expected_mac.end(), bytes + 8)) return {{}, EPROTO};
    const auto worker_error = read_big_endian(bytes + 28, 4);
    if (worker_error > static_cast<std::uint32_t>(std::numeric_limits<std::int32_t>::max()))
        return {{}, EPROTO};
    NetworkStatus value{};
    value.carrier = bytes[4] & 1;
    value.stack_up = bytes[4] & 2;
    value.dhcp_leased = bytes[4] & 4;
    std::copy_n(bytes + 8, 6, value.mac);
    value.ipv4_address = static_cast<std::uint32_t>(read_big_endian(bytes + 16, 4));
    value.ipv4_netmask = static_cast<std::uint32_t>(read_big_endian(bytes + 20, 4));
    value.ipv4_gateway = static_cast<std::uint32_t>(read_big_endian(bytes + 24, 4));
    value.worker_errno = static_cast<std::int32_t>(worker_error);
    value.capture_monotonic_ns = read_big_endian(bytes + 32, 8);
    value.sequence = read_big_endian(bytes + 40, 8);
    if (!valid_snapshot(value)) return {{}, EPROTO};
    return {value, 0};
}
}
