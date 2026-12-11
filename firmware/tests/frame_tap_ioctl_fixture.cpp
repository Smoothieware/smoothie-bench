// Test-only TAP observation boundary for firmware carried over Unix datagrams.
// This fixture never creates or configures a host interface. Protocols, DHCP,
// command execution and storage remain the actual staged firmware code.
#include <cerrno>
#include <cstdarg>
#include <cstdio>
#include <linux/if.h>
#include <linux/if_tun.h>
#include <sys/ioctl.h>

extern "C" int __wrap_ioctl(int fd, unsigned long request, ...)
{
    va_list args; va_start(args, request);
    auto *device = va_arg(args, struct ifreq *); va_end(args);
    if (request == TUNGETIFF) {
        std::snprintf(device->ifr_name, IFNAMSIZ, "sstap%d", fd);
        device->ifr_flags = IFF_TAP | IFF_NO_PI;
        return 0;
    }
    if (request == SIOCGIFFLAGS) {
        device->ifr_flags = IFF_UP | IFF_RUNNING;
        return 0;
    }
    errno = ENOTTY;
    return -1;
}
