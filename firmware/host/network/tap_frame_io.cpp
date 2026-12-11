#include "tap_frame_io.h"

#include <cerrno>
#include <fcntl.h>
#include <unistd.h>

namespace smoothie::server {
namespace {
constexpr std::size_t ethernet_header_size = 14;
constexpr std::size_t maximum_supported_frame_size = 65535;

FrameResult io_error(int error)
{
    if (error == EAGAIN || error == EWOULDBLOCK) return {FrameStatus::WouldBlock, error, {}};
    return {FrameStatus::Error, error, {}};
}
}

TapFrameIO::TapFrameIO(int descriptor, std::size_t maximum_frame_size)
    : descriptor_(descriptor), maximum_frame_size_(maximum_frame_size) {}

int TapFrameIO::check_descriptor() const
{
    if (maximum_frame_size_ < ethernet_header_size || maximum_frame_size_ > maximum_supported_frame_size) return EINVAL;
    int flags;
    do { flags = fcntl(descriptor_, F_GETFL); } while (flags < 0 && errno == EINTR);
    if (flags < 0) return errno;
    if ((flags & O_NONBLOCK) == 0) return EINVAL;
    return 0;
}

FrameResult TapFrameIO::receive() const
{
    int error = check_descriptor();
    if (error) return {FrameStatus::Error, error, {}};
    std::vector<std::uint8_t> data(maximum_frame_size_ + 1);
    ssize_t count;
    do { count = read(descriptor_, data.data(), data.size()); } while (count < 0 && errno == EINTR);
    if (count < 0) return io_error(errno);
    if (count == 0) return {FrameStatus::Closed, 0, {}};
    auto size = static_cast<std::size_t>(count);
    if (size > maximum_frame_size_) return {FrameStatus::TooLarge, 0, {}};
    if (size < ethernet_header_size) return {FrameStatus::Malformed, 0, {}};
    data.resize(size);
    return {FrameStatus::Frame, 0, std::move(data)};
}

FrameResult TapFrameIO::send(const std::vector<std::uint8_t>& frame) const
{
    return send(frame.data(), frame.size());
}

FrameResult TapFrameIO::send(const std::uint8_t *data, std::size_t size) const
{
    int error = check_descriptor();
    if (error) return {FrameStatus::Error, error, {}};
    if (size > maximum_frame_size_) return {FrameStatus::TooLarge, 0, {}};
    if (size < ethernet_header_size || data == nullptr) return {FrameStatus::Malformed, 0, {}};
    ssize_t count;
    do { count = write(descriptor_, data, size); } while (count < 0 && errno == EINTR);
    if (count < 0) return io_error(errno);
    if (static_cast<std::size_t>(count) != size) return {FrameStatus::Error, EIO, {}};
    return {FrameStatus::Frame, 0, {}};
}

}
