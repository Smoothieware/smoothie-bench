#include "v2_network_report.h"
#include "v2_freertos_network.h"
#include "mac_address.h"
#include "network_status_snapshot.h"
#include "network_status_transport.h"

#include "FreeRTOS.h"
#include "task.h"

#include <algorithm>
#include <cerrno>
#include <ctime>

namespace {
// At most four observations per second; the parent expires them after three.
constexpr TickType_t report_interval_ms = 250;
int report_descriptor = -1;
smoothie::server::MacAddress report_mac{};
TickType_t last_report_tick = 0;
bool reported_once = false;
std::uint64_t sequence = 0;

std::uint64_t monotonic_nanoseconds()
{
    timespec now{};
    if (::clock_gettime(CLOCK_MONOTONIC, &now) != 0) return 0;
    return static_cast<std::uint64_t>(now.tv_sec) * 1000000000ULL + static_cast<std::uint64_t>(now.tv_nsec);
}

}

extern "C" int v2_network_report_validate(int descriptor)
{
    return descriptor < 3 ? EINVAL : smoothie::server::validate_network_status_descriptor(descriptor);
}

extern "C" int v2_network_report_configure(int descriptor, const uint8_t *mac)
{
    if (!mac) return EINVAL;
    if (report_descriptor >= 0) return EALREADY;
    if (const int error = v2_network_report_validate(descriptor)) return error;
    std::copy(mac, mac + report_mac.size(), report_mac.begin());
    report_descriptor = descriptor;
    return 0;
}

extern "C" void v2_network_report_poll(void)
{
    if (report_descriptor < 0) return;
    const TickType_t now = xTaskGetTickCount();
    if (reported_once && now - last_report_tick < pdMS_TO_TICKS(report_interval_ms)) return;
    reported_once = true;
    last_report_tick = now;
    // Sample the clock first so the timestamp never post-dates the observation.
    const auto captured = monotonic_nanoseconds();
    NetworkStackObservation observed{};
    if (!captured || v2_network_observe_stack(&observed) != 0) return;
    // A fresh capture each period replaces any report lost to backpressure.
    const auto status = smoothie::server::make_network_status(observed, report_mac, captured, ++sequence);
    (void)smoothie::server::send_network_status(report_descriptor, status);
}
