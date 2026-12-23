#include "makera_console.h"
#include "makera_host.h"
#include <openssl/sha.h>
#include <openssl/evp.h>
#include <cctype>

namespace {
void uart(std::string_view bytes)
{
    mk::serial_receive(mk::Console, reinterpret_cast<const uint8_t*>(bytes.data()), bytes.size());
}

void command(std::string line)
{
    bool realtime = line.size() == 1 && line.find_first_of("?!~\x18\x19") == 0;
    if (!realtime && !line.ends_with('\n')) line += '\n';
    size_t size = line.size() + 3;
    std::string packet{char(size >> 8), char(size), char(realtime ? 0xa1 : 0xa2)};
    packet += line;
    uint16_t crc = 0;
    for (unsigned char c : packet) {
        crc ^= uint16_t(c) << 8;
        for (int i = 0; i < 8; ++i) crc = (crc << 1) ^ ((crc & 0x8000) ? 0x1021 : 0);
    }
    uart("\x86\x68" + packet + char(crc >> 8) + char(crc) + "\x55\xaa");
}

std::string accept_key(std::string key)
{
    key += "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    unsigned char hash[SHA_DIGEST_LENGTH], encoded[32];
    SHA1(reinterpret_cast<const unsigned char*>(key.data()), key.size(), hash);
    int size = EVP_EncodeBlock(encoded, hash, sizeof hash);
    return std::string(reinterpret_cast<char*>(encoded), size);
}
}

namespace mk {
void ConsoleClient::message(std::string_view data, unsigned opcode)
{
    if (mode != WebSocket || data.size() > 65535) return;
    output += char(0x80 | opcode);
    if (data.size() >= 126) {
        output += char(126);
        output += char(data.size() >> 8);
    }
    output += char(data.size());
    output += data;
}

bool ConsoleClient::receive(std::string_view bytes)
{
    if (mode == Closing) return false;
    if (mode == Native) { uart(bytes); return true; }
    input += bytes;
    if (mode == Detect) {
        if (uint8_t(input.front()) == 0x86) {
            mode = Native;
            uart(input);
            input.clear();
            return true;
        }
        auto end = input.find("\r\n\r\n");
        if (end == std::string::npos) return input.size() <= 8192;
        std::string header = input.substr(0, end + 2);
        input.erase(0, end + 4);
        std::string lower = header;
        for (char& c : lower) c = char(std::tolower(static_cast<unsigned char>(c)));
        const std::string field = "\r\nsec-websocket-key:";
        auto pos = lower.find(field);
        if (!header.starts_with("GET /command HTTP/1.1\r\n") || pos == std::string::npos ||
            lower.find("\r\nupgrade: websocket\r\n") == std::string::npos) {
            bool root = header.starts_with("GET / HTTP/");
            output = root ? "HTTP/1.1 200 OK" : "HTTP/1.1 404 Not Found";
            output += "\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n";
            if (root) output += "Makera " __GITVERSIONSTRING__ "\nWebSocket /command\n";
            mode = Closing;
            return true;
        }
        pos = header.find_first_not_of(" \t", pos + field.size());
        if (pos == std::string::npos || header.find("\r\n", pos) - pos != 24) return false;
        output = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                 "Sec-WebSocket-Accept: " + accept_key(header.substr(pos, 24)) + "\r\n\r\n";
        mode = WebSocket;
    }
    while (input.size() >= 2) {
        const auto* p = reinterpret_cast<const uint8_t*>(input.data());
        if ((p[0] & 0xf0) != 0x80 || !(p[1] & 0x80)) return false;
        unsigned op = p[0] & 15;
        size_t length = p[1] & 127, offset = 2;
        if (length == 127 || (op >= 8 && length > 125)) return false;
        if (length == 126) {
            if (input.size() < 4) return true;
            length = (p[2] << 8) | p[3];
            offset = 4;
        }
        if (length > 4096) return false;
        if (input.size() < offset + 4 + length) return true;
        std::string data = input.substr(offset + 4, length);
        for (size_t i = 0; i < length; ++i) data[i] ^= p[offset + i % 4];
        input.erase(0, offset + 4 + length);
        if (op == 8) { message(data, 8); mode = Closing; return true; }
        if (op == 9) message(data, 10);
        else if (op == 1) command(data);
        else if (op != 10) return false;
    }
    return true;
}
}
