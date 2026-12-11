#pragma once

#include <algorithm>
#include <cerrno>
#include <cstring>
#include <string>
#include <linux/if.h>
#include <linux/if_tun.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <unistd.h>

namespace smoothie::server {
struct TapLinkObservation {
    bool administrative_up;
    bool running;
    int error;
};
// Shared read-only kernel boundary for supervisor and firmware adapters.
// A positive flag snapshot does not prove bridge or router reachability.
inline bool valid_tap_name(const std::string& name)
{
    const auto valid = [](unsigned char c) {
        return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
               (c >= '0' && c <= '9') || c == '_' || c == '-';
    };
    return !name.empty() && name.size() < IFNAMSIZ && std::all_of(name.begin(), name.end(), valid);
}

// Borrows descriptor; never changes interface state or ownership.
inline TapLinkObservation observe_tap_link(int descriptor)
{
    struct ifreq request{};
    if (::ioctl(descriptor, TUNGETIFF, &request) < 0) return {false, false, errno};
    if (::strnlen(request.ifr_name, IFNAMSIZ) == IFNAMSIZ ||
        !valid_tap_name(request.ifr_name) || !(request.ifr_flags & IFF_TAP) ||
        !(request.ifr_flags & IFF_NO_PI) || (request.ifr_flags & IFF_VNET_HDR))
        return {false, false, EIO};
    int control = ::socket(AF_INET, SOCK_DGRAM | SOCK_CLOEXEC, 0);
    if (control < 0) return {false, false, errno};
    int result = ::ioctl(control, SIOCGIFFLAGS, &request);
    int error = result < 0 ? errno : 0;
    ::close(control);
    if (error) return {false, false, error};
    return {(request.ifr_flags & IFF_UP) != 0, (request.ifr_flags & IFF_RUNNING) != 0, 0};
}

}
