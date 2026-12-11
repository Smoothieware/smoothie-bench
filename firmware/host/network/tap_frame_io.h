#pragma once

#include <cstddef>
#include <cstdint>
#include <vector>

namespace smoothie::server {

enum class FrameStatus { Frame, WouldBlock, Closed, Malformed, TooLarge, Error };

struct FrameResult {
    FrameStatus status;
    int error = 0;
    std::vector<std::uint8_t> frame;
};

// Borrows an exclusively controlled, nonblocking IFF_TAP | IFF_NO_PI descriptor.
// The owner must keep it open and must not change its flags during calls.
class TapFrameIO {
public:
    TapFrameIO(int descriptor, std::size_t maximum_frame_size);
    FrameResult receive() const;
    FrameResult send(const std::vector<std::uint8_t>& frame) const;
    FrameResult send(const std::uint8_t *data, std::size_t size) const;

private:
    int check_descriptor() const;
    int descriptor_;
    std::size_t maximum_frame_size_;
};

}
