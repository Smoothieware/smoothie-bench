// The bench record channel (firmware/host/bench_wire.h): the same records and
// controls as the V2 firmware adapter, fed by the virtual chip.
#include <algorithm>
#include <cerrno>
#include <cmath>
#include <cstdio>
#include <limits>
#include <poll.h>
#include <string>
#include <sys/socket.h>
#include <vector>

#include "bench_wire.h"
#include "makera_bench.h"
#include "makera_host.h"

#include "Kernel.h"
#include "Robot.h"
#include "StepperMotor.h"
#include "Pin.h"
#include "PublicData.h"
#include "checksumm.h"
#include "TemperatureControlPublicAccess.h"

using namespace smoothie::server::bench;

namespace {
int descriptor = -1;
bool paced = false;
uint32_t generation = 0;
uint64_t limit = std::numeric_limits<uint64_t>::max();
bool blocked = false, started = false, observations = false;
std::string batch, build;
// Simulated time when the firmware finished booting: the bench sees the board's clock from there.
uint64_t epoch = 0;
uint64_t board_time() { return mk::now_us() - epoch; }

struct Axis {
    int index, step, dir;
    bool step_inverted, dir_inverted;
    std::string declaration;
    int64_t position{0};
    uint64_t up{0}, down{0};
};
std::vector<Axis> axes;
int step_axis[mk::pin_count];
bool configured[mk::pin_count], declared[mk::pin_count];
int sampled[mk::pin_count];          // last reported level of an input, -1 before the first report

struct Channel { uint16_t id; std::string name; int32_t centi{0}; uint8_t heater{0}; bool known{false}; };
std::vector<Channel> channels;
struct Duty { int pin; uint16_t duty; uint32_t frequency; };
std::vector<Duty> duties;            // index = wire channel
std::string pwm_declarations;
int tool = -1000;
uint64_t next_sample = 0, next_keyframe = 0, input_id = 0;

void send_batch()
{
    if (batch.empty()) return;
    if (descriptor >= 0 && ::send(descriptor, batch.data(), batch.size(), MSG_DONTWAIT | MSG_NOSIGNAL) < 0
        && (errno == EAGAIN || errno == EWOULDBLOCK)) {
        blocked = true;              // keep the batch: simulated time waits for the bench
        return;
    }
    blocked = false;
    batch.clear();
}
void record(uint8_t kind, uint8_t index, const std::string& payload)
{
    if (descriptor < 0) return;
    put_record(batch, kind, index, route_bench, board_time(), payload);
    if (batch.size() >= 32 * 1024) send_batch();
}
void declare(const std::string& text) { record(RecDeclare, 0, text); }

std::string pin_declaration(int index)
{
    return "N " + std::to_string(index) + " " + mk::pin_name(index) + (mk::pin_is_output(index) ? " out" : " in") + "\n";
}

void keyframe()
{
    FullState state;
    for (const auto& axis : axes)
        state.axes.push_back({static_cast<uint8_t>(axis.index), axis.position, axis.up, axis.down});
    for (int index = 0; index < mk::pin_count; ++index)
        if (declared[index] && mk::pin_level(index))
            state.pins[index / 8] = static_cast<uint8_t>(state.pins[index / 8] | (1u << (index % 8)));
    for (const auto& channel : channels) state.channels.push_back({channel.centi, channel.heater});
    for (size_t i = 0; i < duties.size(); ++i)
        state.pwm.push_back({static_cast<uint8_t>(i), duties[i].duty, duties[i].frequency});
    const auto body = encode_state(state);
    std::string payload;
    put16(payload, static_cast<uint16_t>(body.size()));
    record(RecState, 0, payload + body);
}

void hello()
{
    std::string payload;
    put16(payload, 2); put32(payload, generation); put64(payload, 0); put32(payload, 65536);
    payload.push_back(static_cast<char>(std::min<size_t>(build.size(), 255)));
    payload += build.substr(0, 255);
    record(RecHello, 0, payload);
    std::string text = "R\n";
    for (const auto& axis : axes) text += axis.declaration;
    declare(text);
    text.clear();
    for (int index = 0; index < mk::pin_count; ++index) {
        if (!declared[index]) continue;
        text += pin_declaration(index);
        if (text.size() > 700) { declare(text); text.clear(); }
    }
    for (const auto& channel : channels) text += "C " + channel.name + " nc\n";
    text += pwm_declarations;
    if (!text.empty()) declare(text);
    keyframe();
}

void report_pace()
{
    if (!paced) return;
    std::string payload;
    put64(payload, limit);
    payload.push_back(board_time() >= limit ? '\1' : '\0');
    put32(payload, 0);
    record(RecPace, 0, payload);
}

void apply_input(const Record& command)
{
    const auto level = static_cast<uint8_t>(command.payload[0]);
    if (level == 2) mk::release_input(command.index);
    else mk::drive_input(command.index, level != 0);
    const uint64_t id = ++input_id;
    for (int read = 0; read < (level < 2 ? 2 : 1); ++read) {
        std::string payload;
        payload.push_back(static_cast<char>(level));
        payload.push_back(static_cast<char>(read));
        if (observations) { put64(payload, id); put64(payload, command.time_us); put64(payload, board_time()); }
        else if (!read && level != 2) continue;
        record(RecInput, command.index, payload);
    }
}

void read_controls()
{
    if (descriptor < 0) return;
    uint8_t buffer[4096];
    std::vector<Record> records;
    for (;;) {
        const auto count = ::recv(descriptor, buffer, sizeof(buffer), MSG_DONTWAIT);
        if (count == 0) std::exit(0);                 // the bench closed the channel
        if (count < 0) return;
        records.clear();
        if (!parse_records(buffer, static_cast<size_t>(count), records)) continue;
        for (const auto& command : records) {
            if (command.kind == RecInput && command.index < mk::pin_count && command.payload.size() == 1) apply_input(command);
            else if (command.kind == RecInputDrain && command.payload.size() == 10) record(RecInputDrain, 0, command.payload);
            else if (command.kind == RecHello) { hello(); report_pace(); }
            else if (command.kind == RecPace && command.payload.size() == 8) {
                observations = (command.index & 2) != 0;
                limit = get64(reinterpret_cast<const uint8_t*>(command.payload.data()));
            }
        }
    }
}

void sample()
{
    for (int index = 0; index < mk::pin_count; ++index) {
        if (!configured[index]) continue;
        if (!declared[index]) { declared[index] = true; declare(pin_declaration(index)); }
        if (mk::pin_is_output(index)) {
            // Outputs switched on while the board booted (the work light) were written before the stream began.
            const bool is_pwm = std::any_of(duties.begin(), duties.end(), [index](const auto& duty) { return duty.pin == index; });
            if (sampled[index] == -1 && (sampled[index] = 0, !is_pwm && mk::pin_level(index))) record(RecPin, static_cast<uint8_t>(index), std::string(1, '\1'));
            continue;
        }
        const int level = mk::pin_level(index) ? 1 : 0;
        if (sampled[index] == level) continue;
        sampled[index] = level;
        record(RecPin, static_cast<uint8_t>(index), std::string(1, static_cast<char>(level)));
    }
    std::vector<pad_temperature> controls;
    PublicData::get_value(temperature_control_checksum, poll_controls_checksum, &controls);
    for (const auto& control : controls) {
        auto found = std::find_if(channels.begin(), channels.end(), [&](const Channel& c) { return c.id == control.id; });
        if (found == channels.end()) continue;
        const int32_t centi = std::isfinite(control.current_temperature) ? static_cast<int32_t>(std::lround(control.current_temperature * 100)) : 0;
        const uint8_t heater = control.pwm > 0 ? 1 : 0;
        if (found->known && centi == found->centi && heater == found->heater) continue;
        found->known = true; found->centi = centi; found->heater = heater;
        std::string payload;
        put32(payload, static_cast<uint32_t>(centi));
        payload.push_back(static_cast<char>(heater));
        record(RecTemp, static_cast<uint8_t>(found - channels.begin()), payload);
    }
    if (THEKERNEL->eeprom_data->TOOL != tool) {
        tool = THEKERNEL->eeprom_data->TOOL;
        std::string payload;
        put16(payload, static_cast<uint16_t>(static_cast<int16_t>(tool)));
        record(RecTool, 0, payload);
    }
}
}

namespace mk {
int pin_index(const Pin& pin)
{
    return const_cast<Pin&>(pin).connected() ? pin.port_number * 32 + pin.pin : -1;
}
void pin_configured(int index, bool pulled_up)
{
    if (index < 0 || index >= pin_count) return;
    configured[index] = true;
    rest_input(index, pulled_up);
}
void bench_configure(int fd, bool pace, uint32_t boot_generation)
{
    descriptor = fd; paced = pace; generation = boot_generation;
    std::fill(std::begin(step_axis), std::end(step_axis), -1);
    std::fill(std::begin(sampled), std::end(sampled), -1);
}
void bench_start(const char* build_id)
{
    build = build_id;
    static const char letters[] = "xyzabc";
    static const char* const names[] = {"alpha", "beta", "gamma", "delta", "epsilon", "zeta"};
    for (size_t i = 0; i < THEROBOT->actuators.size() && i < 6; ++i) {
        const auto& motor = *THEROBOT->actuators[i];
        const int step = pin_index(motor.bench_step_pin()), dir = pin_index(motor.bench_direction_pin());
        // A family without a clamp or C axis leaves those motors on a pin a fitted motor already uses.
        if (step < 0 || dir < 0 || step_axis[step] >= 0) continue;
        Axis axis{static_cast<int>(i), step, dir, motor.bench_step_pin().is_inverting(), motor.bench_direction_pin().is_inverting(), {}};
        char line[128];
        std::snprintf(line, sizeof line, "A %c %s %s %s %d %.9g\n", letters[i], names[i], pin_name(step).c_str(),
                      pin_name(dir).c_str(), axis.dir_inverted ? 1 : 0, motor.get_steps_per_mm());
        axis.declaration = line;
        step_axis[step] = static_cast<int>(axes.size());
        axes.push_back(axis);
    }
    std::vector<pad_temperature> controls;
    PublicData::get_value(temperature_control_checksum, poll_controls_checksum, &controls);
    for (const auto& control : controls) channels.push_back({control.id, control.designator});
    started = true;
    epoch = now_us();
    if (paced) limit = 0;            // boot ran unpaced; from here the bench grants time
    if (descriptor >= 0) { hello(); report_pace(); send_batch(); }
}
void bench_pin_written(int index, bool level)
{
    if (!started) return;
    if (step_axis[index] >= 0) {
        auto& axis = axes[step_axis[index]];
        if (level != axis.step_inverted) {
            const bool negative = pin_level(axis.dir) != axis.dir_inverted;
            axis.position += negative ? -1 : 1;
            if (negative) ++axis.down; else ++axis.up;
            record(RecStep, static_cast<uint8_t>(axis.index), std::string(1, negative ? '\0' : '\1'));
        }
        return;
    }
    if (declared[index] && pin_is_output(index)) record(RecPin, static_cast<uint8_t>(index), std::string(1, level ? '\1' : '\0'));
}
float pwm_duty(int pin)
{
    for (const auto& duty : duties)
        if (duty.pin == pin) return duty.duty / 65535.0f;
    return 0;
}
void periph_pwm_written(int pin, float duty, float frequency)
{
    size_t channel = 0;
    while (channel < duties.size() && duties[channel].pin != pin) ++channel;
    if (channel == duties.size()) {
        duties.push_back({pin, 0, 0});
        const auto line = "W " + std::to_string(channel) + " " + pin_name(pin) + "\n";
        pwm_declarations += line;
        if (started) declare(line);
    }
    duties[channel].duty = static_cast<uint16_t>(std::lround(duty * 65535.0f));
    duties[channel].frequency = static_cast<uint32_t>(std::lround(frequency));
    std::string payload;
    put16(payload, duties[channel].duty);
    put32(payload, duties[channel].frequency);
    if (started) record(RecDuty, static_cast<uint8_t>(channel), payload);
}
uint64_t bench_pace_limit() { return limit >= std::numeric_limits<uint64_t>::max() - epoch ? std::numeric_limits<uint64_t>::max() : limit + epoch; }
bool bench_blocked() { return blocked; }
void bench_wait()
{
    if (descriptor < 0) return;
    report_pace();
    send_batch();
    pollfd entry{descriptor, static_cast<short>(POLLIN | (blocked ? POLLOUT : 0)), 0};
    ::poll(&entry, 1, 100);
    if (blocked) send_batch();
    read_controls();
    net_poll(0);
}
void bench_poll()
{
    if (!started || descriptor < 0) return;
    if (blocked) { send_batch(); return; }
    read_controls();
    if (now_us() >= next_sample) { next_sample = now_us() + 33000; sample(); }
    if (now_us() >= next_keyframe) { next_keyframe = now_us() + 2000000; keyframe(); report_pace(); }
    send_batch();
}
}
