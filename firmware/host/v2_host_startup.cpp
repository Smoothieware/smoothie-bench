#include "v2_host_startup.h"
#include "v2_freertos_network.h"
#include "v2_network_report.h"
#include "mac_address.h"
#include "tap_link.h"

#include <cerrno>
#include <charconv>
#include <cstring>
#include <string>
#include <vector>
#include <sys/socket.h>
#include <sys/stat.h>

namespace {
int sd_root_fd = -1;
int frame_fd = -1;
std::vector<std::string> extra_options;

int observe_carrier(void *context, BaseType_t *up)
{
    const auto state = smoothie::server::observe_tap_link(*static_cast<int *>(context));
    if (state.error) return state.error;
    *up = state.administrative_up && state.running ? pdTRUE : pdFALSE;
    return 0;
}

// User-mode networking: the frame descriptor is a datagram socket whose peer is the
// supervisor's user-space network, so there is no kernel TAP to observe. The link is
// up for as long as the process runs.
int observe_user_link(void *, BaseType_t *up)
{
    *up = pdTRUE;
    return 0;
}

bool parse_descriptor(const char *text, int &descriptor)
{
    if (!text) return false;
    const char *end = text + std::strlen(text);
    auto parsed = std::from_chars(text, end, descriptor);
    return parsed.ec == std::errc{} && parsed.ptr == end && descriptor >= 3;
}
}

extern "C" int v2_host_startup_prepare(int argc, char *argv[])
{
    if (argc < 5 || !argv || !argv[1] || !argv[2] || !argv[3] || !argv[4]) return EINVAL;
    // Optional sixth argument: a per-board observation descriptor. Anything after it must be a
    // "--bench-*" option, interpreted later by the bench stream.
    int first_option = 5;
    bool has_report = false;
    if (argc > 5) {
        if (!argv[5]) return EINVAL;
        has_report = argv[5][0] != '-';
        if (has_report) first_option = 6;
    }
    std::vector<std::string> options;
    for (int i = first_option; i < argc; ++i) {
        if (!argv[i] || std::strncmp(argv[i], "--bench-", 8) != 0) return EINVAL;
        options.push_back(argv[i]);
    }
    int descriptor = -1, sd_descriptor = -1, report_descriptor = -1;
    if (!parse_descriptor(argv[1], descriptor) || !parse_descriptor(argv[4], sd_descriptor)) return EINVAL;
    // The optional fifth argument is a per-board observation channel.
    if (has_report) {
        if (!parse_descriptor(argv[5], report_descriptor) || report_descriptor == descriptor ||
            report_descriptor == sd_descriptor) return EINVAL;
        if (const int report_error = v2_network_report_validate(report_descriptor)) return report_error;
    }
    struct stat info{};
    if (fstat(sd_descriptor, &info) != 0) return errno;
    if (!S_ISDIR(info.st_mode)) return ENOTDIR;
    auto mac = smoothie::server::parse_local_mac(argv[2]);
    if (!mac) return EINVAL;
    BaseType_t link;
    bool user_link = false;
    if (std::strcmp(argv[3], "up") == 0) link = pdTRUE;
    else if (std::strcmp(argv[3], "down") == 0) link = pdFALSE;
    else if (std::strcmp(argv[3], "user") == 0) { link = pdTRUE; user_link = true; }
    else return EINVAL;
    int error = 0;
    if (user_link) {
        int type = 0;
        socklen_t length = sizeof(type);
        if (getsockopt(descriptor, SOL_SOCKET, SO_TYPE, &type, &length) != 0) return errno;
        if (type != SOCK_DGRAM) return EINVAL;
    } else {
        // The launch argument is a validated snapshot. Reobserve at the actual
        // firmware boundary so launch delays cannot preserve stale carrier state.
        error = observe_carrier(&descriptor, &link);
        if (error) return error;
    }
    error = v2_network_prepare(descriptor, mac->data(), link);
    if (!error) {
        frame_fd = descriptor;
        error = v2_network_observe_link(user_link ? observe_user_link : observe_carrier, &frame_fd);
        if (error) {
            v2_network_shutdown();
            frame_fd = -1;
        }
    }
    if (!error && has_report) {
        error = v2_network_report_configure(report_descriptor, mac->data());
        if (error) {
            v2_network_shutdown();
            frame_fd = -1;
        }
    }
    if (!error) { sd_root_fd = sd_descriptor; extra_options = std::move(options); }
    return error;
}

extern "C" int v2_host_sd_root(void) { return sd_root_fd; }
extern "C" int v2_host_extra_option_count(void) { return static_cast<int>(extra_options.size()); }
extern "C" const char *v2_host_extra_option(int index)
{
    return index >= 0 && static_cast<std::size_t>(index) < extra_options.size() ? extra_options[static_cast<std::size_t>(index)].c_str() : nullptr;
}
