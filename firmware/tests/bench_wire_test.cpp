// Bench wire protocol: codec round trips, limits and corruption handling.
#include "bench_wire.h"

#include <cstdint>
#include <cstdio>
#include <initializer_list>
#include <string>
#include <vector>

using namespace smoothie::server::bench;

static int failures = 0;
#define CHECK(condition) do { if (!(condition)) { std::fprintf(stderr, "FAIL %s:%d %s\n", __FILE__, __LINE__, #condition); ++failures; } } while (0)
static const std::uint8_t* bytes(const std::string& s) { return reinterpret_cast<const std::uint8_t*>(s.data()); }

int main()
{
    // The standard CRC-32C check value.
    const std::string check = "123456789";
    CHECK(crc32c(bytes(check), check.size()) == 0xE3069283u);

    // Varints and zigzag, including extremes.
    for (std::int64_t value : std::initializer_list<std::int64_t>{0, 1, -1, 63, -64, 64, 123456789, -123456789, INT64_MAX, INT64_MIN}) {
        std::string out;
        put_svarint(out, value);
        std::uint64_t raw = 0;
        CHECK(get_varint(bytes(out), out.size(), raw) == out.size() && unzigzag(raw) == value);
    }
    { std::string cut(1, '\x80'); std::uint64_t raw = 0; CHECK(get_varint(bytes(cut), cut.size(), raw) == 0); }   // truncated

    std::vector<std::string> sent;
    std::vector<std::pair<std::uint32_t, std::uint16_t>> ranges;
    Encoder encoder(3, 0xCAFEF00Du, [&](std::uint32_t first, std::uint16_t count, const std::string& datagram) { sent.push_back(datagram); ranges.push_back({first, count}); });

    // Narrow and wide steps, an "other" message, all in one datagram.
    encoder.step(1000000, 0b0000101, 0b0000001);            // x+ and z- at t = 1,000,000 us
    encoder.step(1000250, 0b1000000, 0b1000000);            // axis 6 positive (still narrow)
    encoder.step(1000300, 0x8001, 0x0001);                  // axis 15 negative, axis 0 positive: wide
    CHECK(encoder.other(PinHigh, 42, 1000400, {}));
    std::string temp;
    put32(temp, static_cast<std::uint32_t>(static_cast<std::int32_t>(-1234)));
    temp.push_back(1);
    CHECK(encoder.other(Temp, 2, 1000500, temp));
    FullState state;
    state.axes = {{0, 240, 240, 0}, {1, -7, 3, 10}};
    state.pins[5] = 0x81;
    state.channels = {{-2550, 0}, {21000, 1}};
    const auto body = encode_state(state);
    std::string state_payload;
    put16(state_payload, static_cast<std::uint16_t>(body.size()));
    CHECK(encoder.other(State, 0, 1000600, state_payload + body));
    CHECK(sent.empty() && encoder.pending());
    encoder.flush();
    CHECK(sent.size() == 1 && !encoder.pending());
    CHECK(sent[0].size() <= max_datagram);

    Datagram decoded;
    std::string error;
    CHECK(decode_datagram(bytes(sent[0]), sent[0].size(), decoded, error));
    CHECK(decoded.board == 3 && decoded.session == 0xCAFEF00Du && decoded.first_id == 0 && decoded.base_us == 1000000);
    CHECK(decoded.messages.size() == 6);
    CHECK(decoded.messages[0].step && !decoded.messages[0].wide && decoded.messages[0].step_mask == 0b101 && decoded.messages[0].dir_mask == 1 && decoded.messages[0].time_us == 1000000);
    CHECK(decoded.messages[1].step && decoded.messages[1].step_mask == 0b1000000 && decoded.messages[1].time_us == 1000250);
    CHECK(decoded.messages[2].step && decoded.messages[2].wide && decoded.messages[2].step_mask == 0x8001 && decoded.messages[2].dir_mask == 1);
    CHECK(decoded.messages[3].subtype == PinHigh && decoded.messages[3].index == 42 && decoded.messages[3].time_us == 1000400);
    CHECK(decoded.messages[4].subtype == Temp && get32(bytes(decoded.messages[4].payload)) == static_cast<std::uint32_t>(-1234));
    CHECK(decoded.messages[5].id == 5 && decoded.messages[5].subtype == State);
    FullState back;
    CHECK(decode_state(bytes(decoded.messages[5].payload) + 2, decoded.messages[5].payload.size() - 2, back));
    CHECK(back.axes.size() == 2 && back.axes[1].position == -7 && back.axes[1].down == 10 && back.pins[5] == 0x81);
    CHECK(back.channels.size() == 2 && back.channels[0].centi == -2550 && back.channels[1].heater == 1);

    // Message ids continue across datagrams; a time jump past half the 16-bit span starts a new datagram.
    sent.clear(); ranges.clear();
    encoder.step(2000000, 1, 1);
    encoder.step(2000000 + time_window_us - 1, 1, 1);       // still inside the window
    CHECK(sent.empty());
    encoder.step(2000000 + time_window_us, 1, 1);           // exactly at the window: new datagram
    CHECK(sent.size() == 1 && ranges[0].first == 6 && ranges[0].second == 2);
    encoder.step(1500000, 1, 1);                            // time went backwards: new datagram, never a negative offset
    CHECK(sent.size() == 2 && ranges[1].first == 8 && ranges[1].second == 1);
    encoder.flush();
    CHECK(decode_datagram(bytes(sent[2]), sent[2].size(), decoded, error) && decoded.first_id == 9 && decoded.base_us == 1500000);

    // Datagram size is capped: many steps spill into several datagrams, each valid.
    sent.clear(); ranges.clear();
    for (int i = 0; i < 1000; ++i) encoder.step(3000000 + static_cast<std::uint64_t>(i) * 10, 1, 1);
    encoder.flush();
    std::uint32_t total = 0;
    for (std::size_t i = 0; i < sent.size(); ++i) {
        CHECK(sent[i].size() <= max_datagram);
        CHECK(decode_datagram(bytes(sent[i]), sent[i].size(), decoded, error));
        total += static_cast<std::uint32_t>(decoded.messages.size());
    }
    CHECK(total == 1000 && sent.size() >= 4);

    // Peripheral messages: duty, tool, input, sync and pace round-trip with their exact sizes.
    {
        std::vector<std::string> out;
        Encoder peripheral(1, 7, [&](std::uint32_t, std::uint16_t, const std::string& datagram) { out.push_back(datagram); });
        std::string duty, tool, input, sync, pace;
        put16(duty, 32768); put32(duty, 20000);
        put16(tool, static_cast<std::uint16_t>(static_cast<std::int16_t>(-3)));
        input.push_back(1); input.push_back(1);
        put32(sync, 0xAABBCCDDu); put32(sync, 5); put64(sync, 123456789012ULL);
        put64(pace, 5000000); pace.push_back(1);
        CHECK(peripheral.other(Duty, 5, 100, duty) && peripheral.other(Tool, 0, 200, tool) && peripheral.other(Input, 77, 300, input));
        CHECK(peripheral.other(Sync, 0, 400, sync) && peripheral.other(Pace, 0, 500, pace));
        peripheral.flush();
        CHECK(out.size() == 1 && decode_datagram(bytes(out[0]), out[0].size(), decoded, error) && decoded.messages.size() == 5);
        if (decoded.messages.size() == 5) {
            CHECK(decoded.messages[0].subtype == Duty && decoded.messages[0].index == 5 && get16(bytes(decoded.messages[0].payload)) == 32768 && get32(bytes(decoded.messages[0].payload) + 2) == 20000);
            CHECK(decoded.messages[1].subtype == Tool && static_cast<std::int16_t>(get16(bytes(decoded.messages[1].payload))) == -3);
            CHECK(decoded.messages[2].subtype == Input && decoded.messages[2].index == 77 && decoded.messages[2].payload.size() == 2);
            CHECK(decoded.messages[3].subtype == Sync && get64(bytes(decoded.messages[3].payload) + 8) == 123456789012ULL);
            CHECK(decoded.messages[4].subtype == Pace && get64(bytes(decoded.messages[4].payload)) == 5000000 && decoded.messages[4].payload[8] == 1);
        }
    }

    // Corruption: any flipped bit, truncation, bad magic or bad version is rejected.
    const std::string good = sent[0];
    for (std::size_t i = 0; i < good.size(); ++i) {
        std::string bad = good;
        bad[i] = static_cast<char>(bad[i] ^ 0x10);
        CHECK(!decode_datagram(bytes(bad), bad.size(), decoded, error));
    }
    CHECK(!decode_datagram(bytes(good), good.size() - 1, decoded, error));
    CHECK(!decode_datagram(bytes(good), 10, decoded, error));
    // A payload that does not fit is refused, not truncated.
    CHECK(!encoder.other(Declare, 0, 1, std::string(2000, 'x')));

    // Retransmission keeps the datagram valid and marks it.
    std::string again = good;
    mark_retransmit(again);
    CHECK(decode_datagram(bytes(again), again.size(), decoded, error) && (decoded.flags & flag_retransmit));

    // Requests.
    Request request{RequestResend, 2, 0xCAFEF00Du, 100, 5};
    const auto wire_request = encode_request(request);
    Request parsed;
    CHECK(wire_request.size() == request_size && decode_request(bytes(wire_request), wire_request.size(), parsed));
    CHECK(parsed.kind == RequestResend && parsed.board == 2 && parsed.session == 0xCAFEF00Du && parsed.first_id == 100 && parsed.count == 5);
    for (std::size_t i = 0; i < wire_request.size(); ++i) {
        std::string bad = wire_request;
        bad[i] = static_cast<char>(bad[i] ^ 1);
        CHECK(!decode_request(bytes(bad), bad.size(), parsed));
    }

    for (std::uint8_t kind : {RequestInput, RequestPace, RequestSync}) {
        const auto encoded = encode_request({kind, 0xFF, 0, 0xDEADBEEFu, 2});
        CHECK(decode_request(bytes(encoded), encoded.size(), parsed) && parsed.kind == kind && parsed.first_id == 0xDEADBEEFu && parsed.count == 2 && parsed.board == 0xFF);
    }
    { auto unknown = encode_request({6, 0, 0, 0, 0}); CHECK(!decode_request(bytes(unknown), unknown.size(), parsed)); }

    // Internal records.
    std::string batch;
    put_record(batch, RecStep, 1, route_bench | route_log, 12345, std::string(1, '\1'));
    put_record(batch, RecDeclare, 0, route_log, 7, "R\n");
    std::vector<Record> records;
    CHECK(parse_records(bytes(batch), batch.size(), records) && records.size() == 2 && records[0].time_us == 12345 && records[1].payload == "R\n");
    records.clear();
    CHECK(!parse_records(bytes(batch), batch.size() - 1, records) && records.empty());

    if (failures) { std::fprintf(stderr, "%d failures\n", failures); return 1; }
    std::printf("{\"type\":\"result\",\"test\":\"bench_wire\",\"passed\":true}\n");
    return 0;
}
