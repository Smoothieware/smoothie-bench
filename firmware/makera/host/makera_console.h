#pragma once
#include <string>
#include <string_view>

namespace mk {
// The first bytes identify a native Makera packet or an HTTP request.
// Each connection owns partial requests and unsent bytes.
struct ConsoleClient {
    enum Mode { Detect, Native, WebSocket, Closing } mode = Detect;
    std::string input, output;
    bool receive(std::string_view bytes);
    void message(std::string_view data, unsigned opcode = 1);
};
}
