#pragma once
// Smoothie bench wire protocol, version 1 (specification: documentation/bench-protocol.md).
//
// Header-only and dependency-free: shared by the firmware-side capture (internal records), the
// supervisor's bench hub (UDP datagram encoder, resend ring) and the tests (decoder).
// All integers are little-endian. Datagrams carry up to 1200 bytes so they never fragment.

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <string>
#include <vector>

namespace smoothie::server::bench {

constexpr std::uint8_t magic_data[2] = {'S', 'B'};      // supervisor -> bench
constexpr std::uint8_t magic_request[2] = {'S', 'Q'};   // bench -> supervisor
constexpr std::uint8_t version = 1;
constexpr std::size_t max_datagram = 1200;
constexpr std::size_t header_size = 26;
constexpr std::size_t crc_size = 4;
constexpr std::size_t max_body = max_datagram - header_size - crc_size;
constexpr std::uint32_t time_window_us = 32768;   // a 16-bit time code never passes half its span
constexpr std::size_t request_size = 22;
constexpr std::uint8_t flag_retransmit = 1;

// "Other" message subtypes (bit 0 of the first byte is 1; the subtype is the remaining 7 bits).
enum Subtype : std::uint8_t {
    PinLow = 1,      // index = pin number
    PinHigh = 2,     // index = pin number
    Temp = 3,        // index = channel; payload: i32 centi-degrees, u8 heater level
    Diff = 4,        // payload: u16 axis mask, then one zigzag varint of net steps per set bit
    State = 5,       // payload: u16 length, body (see encode_state)
    Model = 6,       // payload: u8 part, u8 parts, u16 length, bytes (JSON, split across messages)
    Dropped = 7,     // payload: u32 events lost on the board since the last such message
    Declare = 8,     // payload: u16 length, text lines (A, N, C, R declarations)
    Config = 9,      // payload: u16 index, u16 count, u32 total bytes, u32 crc32c of file, u16 length, bytes
    Gap = 10,        // payload: u32 first id, u32 count: requested messages are no longer available
    Restart = 11,    // no payload: the board's firmware restarted; its time and counters start over
    Duty = 12,       // index = PWM channel (timer * 4 + channel); payload: u16 duty (0..65535 = 0..100 %), u32 frequency in Hz
    Tool = 13,       // payload: i16 tool number selected by M6 / Tn
    Input = 14,      // index = pin; payload: u8 physical level, u8 source (1 = bench override, 0 = override released)
    Sync = 15,       // answer to RequestSync; payload: u32 a, u32 b (echoed), u64 firmware time in microseconds
    Pace = 16,       // payload: u64 granted limit in microseconds, u8 held (1 = the firmware is waiting for a grant)
};

inline std::uint32_t crc32c(const std::uint8_t* data, std::size_t size, std::uint32_t crc = 0)
{
    static const auto table = [] {
        std::vector<std::uint32_t> t(256);
        for (std::uint32_t i = 0; i < 256; ++i) {
            std::uint32_t value = i;
            for (int bit = 0; bit < 8; ++bit) value = (value & 1) ? (value >> 1) ^ 0x82F63B78u : value >> 1;
            t[i] = value;
        }
        return t;
    }();
    crc = ~crc;
    for (std::size_t i = 0; i < size; ++i) crc = table[(crc ^ data[i]) & 0xff] ^ (crc >> 8);
    return ~crc;
}

inline void put16(std::string& out, std::uint16_t v) { out.push_back(static_cast<char>(v)); out.push_back(static_cast<char>(v >> 8)); }
inline void put32(std::string& out, std::uint32_t v) { for (int i = 0; i < 4; ++i) out.push_back(static_cast<char>(v >> (8 * i))); }
inline void put64(std::string& out, std::uint64_t v) { for (int i = 0; i < 8; ++i) out.push_back(static_cast<char>(v >> (8 * i))); }
inline std::uint16_t get16(const std::uint8_t* p) { return static_cast<std::uint16_t>(p[0] | (p[1] << 8)); }
inline std::uint32_t get32(const std::uint8_t* p) { return static_cast<std::uint32_t>(p[0]) | (static_cast<std::uint32_t>(p[1]) << 8) | (static_cast<std::uint32_t>(p[2]) << 16) | (static_cast<std::uint32_t>(p[3]) << 24); }
inline std::uint64_t get64(const std::uint8_t* p) { return static_cast<std::uint64_t>(get32(p)) | (static_cast<std::uint64_t>(get32(p + 4)) << 32); }

inline void put_varint(std::string& out, std::uint64_t v)
{
    while (v >= 0x80) { out.push_back(static_cast<char>(v | 0x80)); v >>= 7; }
    out.push_back(static_cast<char>(v));
}
inline std::uint64_t zigzag(std::int64_t v) { return (static_cast<std::uint64_t>(v) << 1) ^ static_cast<std::uint64_t>(v >> 63); }
inline std::int64_t unzigzag(std::uint64_t v) { return static_cast<std::int64_t>(v >> 1) ^ -static_cast<std::int64_t>(v & 1); }
inline void put_svarint(std::string& out, std::int64_t v) { put_varint(out, zigzag(v)); }
// Returns the number of bytes used, or 0 when the data ends or the varint is longer than 10 bytes.
inline std::size_t get_varint(const std::uint8_t* p, std::size_t size, std::uint64_t& value)
{
    value = 0;
    for (std::size_t i = 0; i < size && i < 10; ++i) {
        value |= static_cast<std::uint64_t>(p[i] & 0x7f) << (7 * i);
        if (!(p[i] & 0x80)) return i + 1;
    }
    return 0;
}

// ---- FULL_STATE body -----------------------------------------------------------------------
// u8 axis count, per axis: u8 axis index, svarint position (steps), varint steps up, varint steps down;
// 22 bytes of pin levels (bit n of byte n/8 = pin n); u8 channel count, per channel: svarint centi-degrees, u8 heater.
constexpr std::size_t pin_bitmap_bytes = 22;
struct AxisTotals { std::uint8_t axis{0}; std::int64_t position{0}; std::uint64_t up{0}, down{0}; };
struct ChannelState { std::int64_t centi{0}; std::uint8_t heater{0}; };
struct PwmState { std::uint8_t channel{0}; std::uint16_t duty{0}; std::uint32_t frequency{0}; };
struct FullState {
    std::vector<PwmState> pwm;   // format 2
    std::vector<AxisTotals> axes;
    std::uint8_t pins[pin_bitmap_bytes]{};
    std::vector<ChannelState> channels;
};
inline std::string encode_state(const FullState& state)
{
    std::string body;
    body.push_back(static_cast<char>(state.axes.size()));
    for (const auto& axis : state.axes) {
        body.push_back(static_cast<char>(axis.axis));
        put_svarint(body, axis.position);
        put_varint(body, axis.up);
        put_varint(body, axis.down);
    }
    body.append(reinterpret_cast<const char*>(state.pins), pin_bitmap_bytes);
    body.push_back(static_cast<char>(state.channels.size()));
    for (const auto& channel : state.channels) { put_svarint(body, channel.centi); body.push_back(static_cast<char>(channel.heater)); }
    body.push_back(static_cast<char>(state.pwm.size()));   // format 2 PWM section
    for (const auto& pwm : state.pwm) {
        body.push_back(static_cast<char>(pwm.channel));
        body.push_back(static_cast<char>(pwm.duty & 0xff)); body.push_back(static_cast<char>(pwm.duty >> 8));
        for (int shift = 0; shift < 32; shift += 8) body.push_back(static_cast<char>((pwm.frequency >> shift) & 0xff));
    }
    return body;
}
inline bool decode_state(const std::uint8_t* p, std::size_t size, FullState& state)
{
    state = {};
    std::size_t at = 0;
    if (size < 1) return false;
    const std::size_t axes = p[at++];
    for (std::size_t i = 0; i < axes; ++i) {
        AxisTotals axis;
        if (at >= size) return false;
        axis.axis = p[at++];
        std::uint64_t value = 0;
        std::size_t used = get_varint(p + at, size - at, value);
        if (!used) return false;
        axis.position = unzigzag(value); at += used;
        used = get_varint(p + at, size - at, axis.up);
        if (!used) return false;
        at += used;
        used = get_varint(p + at, size - at, axis.down);
        if (!used) return false;
        at += used;
        state.axes.push_back(axis);
    }
    if (at + pin_bitmap_bytes + 1 > size) return false;
    std::memcpy(state.pins, p + at, pin_bitmap_bytes);
    at += pin_bitmap_bytes;
    const std::size_t channels = p[at++];
    for (std::size_t i = 0; i < channels; ++i) {
        ChannelState channel;
        std::uint64_t value = 0;
        const std::size_t used = get_varint(p + at, size - at, value);
        if (!used || at + used >= size) return false;
        channel.centi = unzigzag(value); at += used;
        if (at >= size) return false;
        channel.heater = p[at++];
        state.channels.push_back(channel);
    }
    return at == size;
}

// ---- Messages ------------------------------------------------------------------------------
// Step/dir message, narrow (4 bytes, axes 0-6): bit0 = 0, bit1 = 0, bits 2-8 step mask, bits 9-15 direction mask
// (1 = positive motion), bits 16-31 time code. Wide (8 bytes, axes 0-15): the first word has bit1 = 1 and bits
// 2-15 zero; the second word holds the step mask (bits 0-15) and direction mask (bits 16-31).
// Other message: byte 0 = (subtype << 1) | 1, byte 1 = index, bytes 2-3 time code, then the subtype's payload.
struct Message {
    std::uint32_t id{0};
    std::uint64_t time_us{0};
    bool step{false};
    bool wide{false};
    std::uint16_t step_mask{0}, dir_mask{0};
    std::uint8_t subtype{0}, index{0};
    std::string payload;   // raw payload bytes of an "other" message
};
struct Datagram {
    std::uint8_t flags{0}, board{0};
    std::uint32_t session{0}, first_id{0};
    std::uint64_t base_us{0};
    std::vector<Message> messages;
};

// Payload byte count of an "other" message, 0 for none, or -1 when truncated/unknown.
inline long other_payload_size(std::uint8_t subtype, const std::uint8_t* p, std::size_t remaining)
{
    switch (subtype) {
        case PinLow: case PinHigh: case Restart: return 0;
        case Duty: return 6;
        case Tool: return 2;
        case Input: return 2;
        case Sync: return 16;
        case Pace: return 9;
        case Temp: return 5;
        case Dropped: return 4;
        case Gap: return 8;
        case Diff: {
            if (remaining < 2) return -1;
            const unsigned mask = get16(p);
            std::size_t at = 2;
            for (unsigned bit = 0; bit < 16; ++bit) {
                if (!(mask & (1u << bit))) continue;
                std::uint64_t ignored = 0;
                const auto used = get_varint(p + at, remaining - at, ignored);
                if (!used) return -1;
                at += used;
            }
            return static_cast<long>(at);
        }
        case State: case Declare: return remaining >= 2 && remaining >= 2u + get16(p) ? 2 + get16(p) : -1;
        case Model: return remaining >= 4 && remaining >= 4u + get16(p + 2) ? 4 + get16(p + 2) : -1;
        case Config: return remaining >= 14 && remaining >= 14u + get16(p + 12) ? 14 + get16(p + 12) : -1;
        default: return -1;
    }
}

inline bool decode_datagram(const std::uint8_t* data, std::size_t size, Datagram& out, std::string& error)
{
    out = {};
    if (size < header_size + crc_size || size > max_datagram) { error = "bad datagram size"; return false; }
    if (data[0] != magic_data[0] || data[1] != magic_data[1] || data[2] != version) { error = "bad magic or version"; return false; }
    if (crc32c(data, size - crc_size) != get32(data + size - crc_size)) { error = "crc mismatch"; return false; }
    out.flags = data[3]; out.board = data[4];
    const std::size_t count = get16(data + 6);
    out.session = get32(data + 8); out.first_id = get32(data + 12); out.base_us = get64(data + 16);
    const std::size_t body = get16(data + 24);
    if (header_size + body + crc_size != size) { error = "body length mismatch"; return false; }
    const std::uint8_t* p = data + header_size;
    std::size_t at = 0;
    for (std::size_t i = 0; i < count; ++i) {
        Message message;
        message.id = out.first_id + static_cast<std::uint32_t>(i);
        if (at + 4 > body) { error = "truncated message"; return false; }
        if (!(p[at] & 1)) {
            message.step = true;
            message.wide = (p[at] & 2) != 0;
            const std::uint32_t word = get32(p + at);
            message.time_us = out.base_us + (word >> 16);
            if (message.wide) {
                if (at + 8 > body) { error = "truncated wide step"; return false; }
                const std::uint32_t second = get32(p + at + 4);
                message.step_mask = static_cast<std::uint16_t>(second & 0xffff);
                message.dir_mask = static_cast<std::uint16_t>(second >> 16);
                at += 8;
            } else {
                message.step_mask = static_cast<std::uint16_t>((word >> 2) & 0x7f);
                message.dir_mask = static_cast<std::uint16_t>((word >> 9) & 0x7f);
                at += 4;
            }
        } else {
            message.subtype = static_cast<std::uint8_t>(p[at] >> 1);
            message.index = p[at + 1];
            message.time_us = out.base_us + get16(p + at + 2);
            at += 4;
            const long length = other_payload_size(message.subtype, p + at, body - at);
            if (length < 0 || at + static_cast<std::size_t>(length) > body) { error = "bad or truncated payload"; return false; }
            message.payload.assign(reinterpret_cast<const char*>(p + at), static_cast<std::size_t>(length));
            at += static_cast<std::size_t>(length);
        }
        out.messages.push_back(std::move(message));
    }
    if (at != body) { error = "trailing bytes in body"; return false; }
    return true;
}

// ---- Encoder -------------------------------------------------------------------------------
// One per board. Packs messages into datagrams; the callback receives each finished datagram.
class Encoder {
public:
    using Sink = std::function<void(std::uint32_t first_id, std::uint16_t count, const std::string& datagram)>;
    Encoder(std::uint8_t board, std::uint32_t session, Sink sink) : board_(board), session_(session), sink_(std::move(sink)) {}

    void step(std::uint64_t time_us, std::uint16_t step_mask, std::uint16_t dir_mask)
    {
        const bool wide = (step_mask | dir_mask) > 0x7f;
        std::string message;
        if (!wide) {
            std::uint32_t word = (static_cast<std::uint32_t>(step_mask) << 2) | (static_cast<std::uint32_t>(dir_mask) << 9);
            message.resize(4);
            reserve(message.size(), time_us);
            word |= static_cast<std::uint32_t>(offset(time_us)) << 16;
            for (int i = 0; i < 4; ++i) message[static_cast<std::size_t>(i)] = static_cast<char>(word >> (8 * i));
        } else {
            message.resize(8);
            reserve(message.size(), time_us);
            const std::uint32_t first = 2u | (static_cast<std::uint32_t>(offset(time_us)) << 16);
            const std::uint32_t second = static_cast<std::uint32_t>(step_mask) | (static_cast<std::uint32_t>(dir_mask) << 16);
            for (int i = 0; i < 4; ++i) { message[static_cast<std::size_t>(i)] = static_cast<char>(first >> (8 * i)); message[static_cast<std::size_t>(4 + i)] = static_cast<char>(second >> (8 * i)); }
        }
        append(message);
    }

    // payload must already be in wire form (length-prefixed where the subtype says so). Returns false if it can never fit.
    bool other(std::uint8_t subtype, std::uint8_t index, std::uint64_t time_us, const std::string& payload)
    {
        if (4 + payload.size() > max_body) return false;
        reserve(4 + payload.size(), time_us);
        std::string message;
        message.push_back(static_cast<char>((subtype << 1) | 1));
        message.push_back(static_cast<char>(index));
        put16(message, static_cast<std::uint16_t>(offset(time_us)));
        message += payload;
        append(message);
        return true;
    }

    void flush()
    {
        if (!count_) return;
        std::string datagram;
        datagram.reserve(header_size + body_.size() + crc_size);
        datagram.append(reinterpret_cast<const char*>(magic_data), 2);
        datagram.push_back(static_cast<char>(version));
        datagram.push_back(0);
        datagram.push_back(static_cast<char>(board_));
        datagram.push_back(0);
        put16(datagram, count_);
        put32(datagram, session_);
        put32(datagram, first_id_);
        put64(datagram, base_us_);
        put16(datagram, static_cast<std::uint16_t>(body_.size()));
        datagram += body_;
        put32(datagram, crc32c(reinterpret_cast<const std::uint8_t*>(datagram.data()), datagram.size()));
        const auto first = first_id_;
        const auto count = count_;
        next_id_ = first_id_ + count_;
        body_.clear(); count_ = 0;
        sink_(first, count, datagram);
    }
    std::uint32_t next_id() const { return count_ ? first_id_ + count_ : next_id_; }
    bool pending() const { return count_ != 0; }

private:
    void reserve(std::size_t size, std::uint64_t time_us)
    {
        if (count_ && (body_.size() + size > max_body || count_ == 0xffff || time_us < base_us_ || time_us - base_us_ >= time_window_us)) flush();
        if (!count_) { base_us_ = time_us; first_id_ = next_id_; }
    }
    std::uint64_t offset(std::uint64_t time_us) const { return time_us - base_us_; }
    void append(const std::string& message) { body_ += message; ++count_; }

    std::uint8_t board_;
    std::uint32_t session_;
    Sink sink_;
    std::string body_;
    std::uint16_t count_{0};
    std::uint32_t first_id_{0}, next_id_{0};
    std::uint64_t base_us_{0};
};

// Marks an already built datagram as a retransmission and refreshes its CRC.
inline void mark_retransmit(std::string& datagram)
{
    if (datagram.size() < header_size + crc_size) return;
    datagram[3] = static_cast<char>(static_cast<std::uint8_t>(datagram[3]) | flag_retransmit);
    const auto crc = crc32c(reinterpret_cast<const std::uint8_t*>(datagram.data()), datagram.size() - crc_size);
    for (int i = 0; i < 4; ++i) datagram[datagram.size() - crc_size + static_cast<std::size_t>(i)] = static_cast<char>(crc >> (8 * i));
}

// ---- Requests (bench -> supervisor) ----------------------------------------------------------
// Field use per kind (first_id and count are two general 32-bit arguments a and b):
//   Resend: a = first message id, b = count      Hello: none
//   Input:  a = pin number, b = 0 low, 1 high, 2 release the override (physical level)
//   Pace:   a, b = low and high halves of the granted limit in firmware microseconds since the board started
//   Sync:   a, b = any token, echoed back in a Sync message together with the firmware time
enum RequestKind : std::uint8_t { RequestResend = 1, RequestHello = 2, RequestInput = 3, RequestPace = 4, RequestSync = 5 };
struct Request { std::uint8_t kind{0}, board{0}; std::uint32_t session{0}, first_id{0}, count{0}; };
inline std::string encode_request(const Request& request)
{
    std::string out(reinterpret_cast<const char*>(magic_request), 2);
    out.push_back(static_cast<char>(version));
    out.push_back(static_cast<char>(request.kind));
    out.push_back(static_cast<char>(request.board));
    out.push_back(0);
    put32(out, request.session); put32(out, request.first_id); put32(out, request.count);
    put32(out, crc32c(reinterpret_cast<const std::uint8_t*>(out.data()), out.size()));
    return out;
}
inline bool decode_request(const std::uint8_t* data, std::size_t size, Request& request)
{
    if (size != request_size || data[0] != magic_request[0] || data[1] != magic_request[1] || data[2] != version) return false;
    if (crc32c(data, size - crc_size) != get32(data + size - crc_size)) return false;
    request.kind = data[3]; request.board = data[4];
    request.session = get32(data + 6); request.first_id = get32(data + 10); request.count = get32(data + 14);
    return request.kind >= RequestResend && request.kind <= RequestSync;
}

// ---- Internal records (firmware capture process -> supervisor hub) ---------------------------
// 16-byte header + payload. Not part of the bench protocol; it only crosses the private socket pair.
enum RecordKind : std::uint8_t { RecStep = 1, RecPin = 2, RecTemp = 3, RecDiff = 4, RecState = 5, RecModel = 6, RecDropped = 7, RecDeclare = 8,
                              RecDuty = 9, RecTool = 10,
                              RecInput = 11,   // firmware -> hub: applied level; hub -> firmware: payload u8 0 low, 1 high, 2 release
                              RecPace = 12,
                              RecHello = 13,   // both directions: request (empty) or firmware announcement
                              RecProbe = 14,   // pin index, u32 cycle token, u32 feed (µm/s) on arm only
                              RecInputDrain = 15, // zero index, u64 token / u16 release count echoed after earlier input writes
                              RecEncoder = 18, // absolute quadrature count and revolution number, u32 each
                              RecHoming = 16 }; // zero index, u32 token, followed on arm by u32 feed, u8 axes, u8 backoff
constexpr std::uint8_t route_bench = 1, route_log = 2;
constexpr std::uint8_t pace_supports_probe = 1;
constexpr std::uint8_t pace_supports_homing = 4;
constexpr std::uint8_t pace_supports_homing_debounce = 8;
constexpr std::uint8_t homing_ready_index = 255;
constexpr std::size_t record_header_size = 16;
inline void put_record(std::string& batch, std::uint8_t kind, std::uint8_t index, std::uint8_t route, std::uint64_t time_us, const std::string& payload)
{
    batch.push_back(static_cast<char>(kind)); batch.push_back(static_cast<char>(index)); batch.push_back(static_cast<char>(route)); batch.push_back(0);
    put32(batch, static_cast<std::uint32_t>(payload.size()));
    put64(batch, time_us);
    batch += payload;
}
struct Record { std::uint8_t kind{0}, index{0}, route{0}; std::uint64_t time_us{0}; std::string payload; };
// Parses one packet's worth of records; false (and nothing kept) on any malformed byte.
inline bool parse_records(const std::uint8_t* data, std::size_t size, std::vector<Record>& records)
{
    std::vector<Record> parsed;
    std::size_t at = 0;
    while (at < size) {
        if (size - at < record_header_size) return false;
        Record record;
        record.kind = data[at]; record.index = data[at + 1]; record.route = data[at + 2];
        const std::size_t length = get32(data + at + 4);
        record.time_us = get64(data + at + 8);
        at += record_header_size;
        if (length > size - at) return false;
        record.payload.assign(reinterpret_cast<const char*>(data + at), length);
        at += length;
        parsed.push_back(std::move(record));
    }
    records.insert(records.end(), std::make_move_iterator(parsed.begin()), std::make_move_iterator(parsed.end()));
    return true;
}

}
