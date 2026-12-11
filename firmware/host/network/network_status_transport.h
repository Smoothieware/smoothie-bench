#pragma once

#include "network_status_codec.h"

namespace smoothie::server {
// Child-side half of the observation channel, shared by the supervisor and the
// native firmware so the firmware links no supervisor code.
enum class NetworkStatusSendState { Sent, WouldBlock, Closed, Error };
struct NetworkStatusSendResult {
    NetworkStatusSendState state{NetworkStatusSendState::Error};
    int error{0};
};

// Borrowed descriptor; must be a nonblocking connected Unix sequenced socket.
// Does not change flags or ownership; an exec grant may intentionally lack CLOEXEC.
int validate_network_status_descriptor(int) noexcept;
// One bounded attempt; never queues retries or raises SIGPIPE.
NetworkStatusSendResult send_network_status(int, const NetworkStatus&) noexcept;
}
