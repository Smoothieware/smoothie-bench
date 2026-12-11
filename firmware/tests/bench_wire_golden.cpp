// Writes one record-channel packet per record kind with the firmware's own bench_wire.h, as golden files for the
// Rust codec (crates/bench_wire/tests/cpp_golden.rs). Usage: bench-wire-golden OUTPUT_DIRECTORY
#include "bench_wire.h"

#include <cstdint>
#include <cstdio>
#include <string>

using namespace smoothie::server::bench;

static bool write_file(const std::string& path, const std::string& data)
{
    std::FILE* file = std::fopen(path.c_str(), "wb");
    if (!file) return false;
    const bool ok = std::fwrite(data.data(), 1, data.size(), file) == data.size();
    return std::fclose(file) == 0 && ok;
}

static std::string bytes_of(std::initializer_list<int> values)
{
    std::string out;
    for (int v : values) out.push_back(static_cast<char>(v));
    return out;
}

static bool emit(const std::string& dir, const char* name, std::uint8_t kind, std::uint8_t index, const std::string& payload)
{
    std::string batch;
    put_record(batch, kind, index, route_bench | route_log, 1234500u + kind, payload);
    return write_file(dir + "/" + name + ".bin", batch);
}

int main(int argc, char** argv)
{
    if (argc != 2) { std::fprintf(stderr, "usage: %s OUTPUT_DIRECTORY\n", argv[0]); return 2; }
    const std::string dir = argv[1];
    bool ok = true;
    ok &= emit(dir, "step", RecStep, 0, bytes_of({1}));
    ok &= emit(dir, "pin", RecPin, 7, bytes_of({1}));
    { std::string p; put32(p, 2500); ok &= emit(dir, "temp", RecTemp, 1, p); }
    { std::string p; put16(p, 0b101); put_svarint(p, 5); put_svarint(p, -3); ok &= emit(dir, "diff", RecDiff, 0, p); }
    {
        FullState state;
        state.axes.push_back({0, 100, 150, 50});
        state.axes.push_back({1, -20, 0, 20});
        state.pins[0] = 0x05;
        state.channels.push_back({2500, 1});
        state.pwm.push_back({0, 32768, 1000});
        const std::string body = encode_state(state);
        std::string p; put16(p, static_cast<std::uint16_t>(body.size())); p += body;
        ok &= emit(dir, "state", RecState, 0, p);
    }
    { std::string p; put32(p, 3); ok &= emit(dir, "dropped", RecDropped, 0, p); }
    ok &= emit(dir, "declare", RecDeclare, 0, "R\nA x alpha PA0 PA1 0 80\n");
    ok &= emit(dir, "duty", RecDuty, 2, bytes_of({0, 0x00, 0x80, 0xe8, 0x03, 0}));
    ok &= emit(dir, "tool", RecTool, 0, bytes_of({3, 1}));
    ok &= emit(dir, "input", RecInput, 5, bytes_of({2}));
    { std::string p; put64(p, 5000000); p.push_back(1); put32(p, 12); ok &= emit(dir, "pace", RecPace, 0, p); }
    { std::string p; put16(p, 2); put32(p, 7); put64(p, 123456); put32(p, 65536); p.push_back(9); p += "build-xyz"; ok &= emit(dir, "hello", RecHello, 0, p); }
    if (!ok) { std::fprintf(stderr, "cannot write golden files into %s\n", dir.c_str()); return 1; }
    return 0;
}
