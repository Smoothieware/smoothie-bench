#pragma once

#include <array>
#include <cstdint>
#include <optional>
#include <string_view>

namespace smoothie::server {
using MacAddress = std::array<std::uint8_t, 6>;

inline std::optional<MacAddress> parse_local_mac(std::string_view text)
{
    if (text.size() != 17) return std::nullopt;
    auto hex = [](char c) -> int {
        if (c >= '0' && c <= '9') return c - '0';
        if (c >= 'a' && c <= 'f') return c - 'a' + 10;
        if (c >= 'A' && c <= 'F') return c - 'A' + 10;
        return -1;
    };
    MacAddress mac{};
    for (std::size_t i = 0; i < mac.size(); ++i) {
        auto offset = i * 3;
        int high = hex(text[offset]), low = hex(text[offset + 1]);
        if (high < 0 || low < 0 || (i < 5 && text[offset + 2] != ':')) return std::nullopt;
        mac[i] = static_cast<std::uint8_t>((high << 4) | low);
    }
    if ((mac[0] & 3) != 2) return std::nullopt;
    return mac;
}
}
