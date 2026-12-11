#include "network_status_transport.h"
#include <cerrno>
#include <fcntl.h>
#include <sys/socket.h>
#include <sys/un.h>

namespace smoothie::server {
namespace {
NetworkStatusSendResult send_failure(int error) noexcept
{
    if (error == EAGAIN || error == EWOULDBLOCK)
        return {NetworkStatusSendState::WouldBlock, error};
    if (error == EPIPE || error == ECONNRESET || error == ENOTCONN)
        return {NetworkStatusSendState::Closed, error};
    return {NetworkStatusSendState::Error, error};
}
}

int validate_network_status_descriptor(int descriptor) noexcept
{
    const int flags = ::fcntl(descriptor, F_GETFL);
    if (flags < 0) return errno;
    if (!(flags & O_NONBLOCK)) return EINVAL;
    int type = 0;
    socklen_t length = sizeof(type);
    if (::getsockopt(descriptor, SOL_SOCKET, SO_TYPE, &type, &length) < 0) return errno;
    if (length != sizeof(type) || type != SOCK_SEQPACKET) return EINVAL;
    sockaddr_un peer{};
    length = sizeof(peer);
    if (::getpeername(descriptor, reinterpret_cast<sockaddr*>(&peer), &length) < 0) return errno;
    if (length < sizeof(sa_family_t) || peer.sun_family != AF_UNIX) return EINVAL;
    return 0;
}

NetworkStatusSendResult send_network_status(int descriptor, const NetworkStatus& value) noexcept
{
    if (const int error = validate_network_status_descriptor(descriptor)) return send_failure(error);
    NetworkStatusPacket packet{};
    if (const int error = encode_network_status(value, packet)) return send_failure(error);
    const auto sent = ::send(descriptor, packet.data(), packet.size(), MSG_DONTWAIT | MSG_NOSIGNAL);
    if (sent < 0) return send_failure(errno);
    if (static_cast<std::size_t>(sent) != packet.size()) return send_failure(EIO);
    return {NetworkStatusSendState::Sent, 0};
}
}
