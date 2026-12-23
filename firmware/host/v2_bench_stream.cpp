#include "v2_bench_stream.h"
#include "bench_wire.h"
#include "v2_host_startup.h"
#include "v2_host_timer_driver.h"

#include "v2_thermal_runtime.h"
#include "v2_network_report.h"

#include <Pin.h>
#include <Pwm.h>
#include "Dispatcher.h"
#include "GCode.h"
#include "Module.h"
#include "OutputStream.h"
#include "Robot.h"
#include "StepperMotor.h"
#include "FreeRTOS.h"
#include "task.h"

#include <algorithm>
#include <atomic>
#include <cstdarg>
#include <deque>
#include <iterator>
#include <limits>
#include <mutex>
#include <cerrno>
#include <charconv>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <sys/ioctl.h>
#include <linux/sockios.h>
#include <sys/socket.h>
#include <vector>

extern "C" double sim_v2_timer_now_us();

// Send bench_wire records over the private record socket with timestamps in simulated microseconds since boot.
// The simulator supplies absolute encoder counts, so a coalesced grant cannot lose steps.
static std::atomic<std::uint32_t> spindle_count{0};
// Index capture latches the crossing time, independent of host scheduling latency.
static std::atomic<std::uint32_t> spindle_index_us{0};
std::uint32_t bench_index_us() { return spindle_index_us.load(); }
bool setup_quadrature_encoder(bool) { return true; }
std::uint32_t read_quadrature_encoder() { return spindle_count.load(); }
std::uint32_t get_quadrature_encoder_max_count() { return 65535; }
std::uint32_t get_quadrature_encoder_div() { return 4; }

namespace {
using namespace smoothie::server::bench;
constexpr int pin_count = 176;
constexpr std::size_t ring_size = 1u << 16;
constexpr std::size_t flush_bytes = 32 * 1024;
constexpr int sample_ms = 33;
constexpr int snapshot_ms = 2000;

struct Options {
    int descriptor{-1};
    bool bench{false};      // a bench target wants the stream
    bool positions{true};
    bool log{false};
    bool pace{false};       // simulated time may not pass the limit the bench grants
    std::uint32_t generation{0};
} options;
struct Raw {
    std::atomic<std::uint64_t> sequence{0};
    std::uint64_t time_us{0};
    std::uint8_t pin{0}, level{0};
    std::uint8_t kind{0};   // 0 pin edge, 1 PWM duty change (pin = channel)
    std::uint16_t duty{0};
    std::uint32_t frequency{0};
};
Raw ring[ring_size];
std::atomic<std::uint64_t> head{0}, tail_published{0}, dropped_events{0};
std::uint64_t tail = 0;
struct Axis {
    bool present{false};
    std::string actuator;
    int step_pin{-1}, dir_pin{-1};
    bool step_inverted{false}, dir_inverted{false}, negative{false};
    double steps_per_mm{80};
    std::int64_t position{0}, reported{0};
    std::uint64_t up{0}, down{0};
};
Axis axes[6];
const char axis_letters[] = "xyzabc";
const char* const actuator_names[] = {"alpha", "beta", "gamma", "delta", "epsilon", "zeta"};
int step_axis[pin_count], dir_axis[pin_count];
bool declared[pin_count], is_input[pin_count], input_known[pin_count], input_level[pin_count], level_known[pin_count], level[pin_count];
std::atomic<bool> started{false};
std::uint64_t last_sample_tick = 0, last_snapshot_tick = 0, reported_drops = 0;
bool sent_reset = false;
std::string pending_declarations, batch, all_declarations;
struct Channel { std::string name, heater; double temperature{-1e9}; int heater_level{-1}; };
std::vector<Channel> channels;

std::string pin_name(int index)
{
    return std::string("P") + static_cast<char>('A' + index / 16) + std::to_string(index % 16);
}

void append(std::string& out, const char* format, ...) __attribute__((format(printf, 2, 3)));
void append(std::string& out, const char* format, ...)
{
    va_list args;
    va_start(args, format);
    va_list copy;
    va_copy(copy, args);
    const int length = std::vsnprintf(nullptr, 0, format, copy);
    va_end(copy);
    if (length > 0) {
        const auto old = out.size();
        out.resize(old + static_cast<std::size_t>(length) + 1);
        std::vsnprintf(&out[old], static_cast<std::size_t>(length) + 1, format, args);
        out.resize(old + static_cast<std::size_t>(length));
    }
    va_end(args);
}

std::atomic<bool> send_blocked{false};
void send_batch()
{
    if (batch.empty() || options.descriptor < 0) { batch.clear(); return; }
    if (::send(options.descriptor, batch.data(), batch.size(), MSG_DONTWAIT | MSG_NOSIGNAL) < 0) {
        // A full socket keeps the batch for the next drain (AB-13b item 3); the timer driver stops time meanwhile.
        if (errno == EAGAIN || errno == EWOULDBLOCK) { send_blocked.store(true, std::memory_order_relaxed); return; }
        dropped_events.fetch_add(1, std::memory_order_relaxed);   // closed channel or oversize: counted loss
    }
    send_blocked.store(false, std::memory_order_relaxed);
    batch.clear();
}
bool socket_pressure()
{
    if (options.descriptor < 0) return false;
    static int sndbuf = 0;
    if (sndbuf == 0) {
        socklen_t length = sizeof(sndbuf);
        if (::getsockopt(options.descriptor, SOL_SOCKET, SO_SNDBUF, &sndbuf, &length) != 0 || sndbuf <= 0) sndbuf = 1;
    }
    int queued = 0;
    return ::ioctl(options.descriptor, SIOCOUTQ, &queued) == 0 && queued > sndbuf / 2;
}

void flush(bool force)
{
    if (force || batch.size() >= flush_bytes) send_batch();
}

std::uint8_t route_all() { return static_cast<std::uint8_t>((options.bench ? route_bench : 0) | (options.log ? route_log : 0)); }

void record(std::uint8_t kind, std::uint8_t index, std::uint8_t route, std::uint64_t time_us, const std::string& payload)
{
    if (!route) return;
    put_record(batch, kind, index, route, time_us, payload);
    if (batch.size() >= flush_bytes) send_batch();
}

void send_declarations(const std::string& text, std::uint64_t now_us)
{
    if (text.rfind("R\n", 0) != 0) all_declarations += text; else all_declarations = text.substr(2);
    std::size_t at = 0;
    while (at < text.size()) {
        std::size_t end = std::min(text.size(), at + 800);
        if (end < text.size()) { const auto line = text.rfind('\n', end - 1); if (line != std::string::npos && line >= at) end = line + 1; }
        record(RecDeclare, 0, route_all(), now_us, text.substr(at, end - at));
        at = end;
    }
}

bool hello_pending{false};
std::uint64_t boot_us{0};
int pace_band{0};
bool duty_known[8]{};
std::uint16_t duty_value[8]{};
std::uint32_t duty_frequency[8]{};

void send_declarations(const std::string& text, std::uint64_t now_us);
void capture(int pin, bool value)
{
    std::uint64_t ticket = head.load(std::memory_order_relaxed);
    for (;;) {
        if (ticket - tail_published.load(std::memory_order_acquire) >= ring_size) {
            dropped_events.fetch_add(1, std::memory_order_relaxed);
            return;
        }
        if (head.compare_exchange_weak(ticket, ticket + 1, std::memory_order_acq_rel)) break;
    }
    Raw& slot = ring[ticket % ring_size];
    slot.time_us = static_cast<std::uint64_t>(sim_v2_timer_now_us());
    slot.pin = static_cast<std::uint8_t>(pin);
    slot.level = value ? 1 : 0;
    slot.kind = 0;
    slot.sequence.store(ticket + 1, std::memory_order_release);
}

// Producer side of a PWM duty change (AB-13a): ordered with step and pin events in the same ring.
void capture_duty(int index, std::uint16_t duty, std::uint32_t frequency)
{
    std::uint64_t ticket = head.load(std::memory_order_relaxed);
    for (;;) {
        if (ticket - tail_published.load(std::memory_order_acquire) >= ring_size) {
            dropped_events.fetch_add(1, std::memory_order_relaxed);
            return;
        }
        if (head.compare_exchange_weak(ticket, ticket + 1, std::memory_order_acq_rel)) break;
    }
    Raw& slot = ring[ticket % ring_size];
    slot.time_us = static_cast<std::uint64_t>(sim_v2_timer_now_us());
    slot.pin = static_cast<std::uint8_t>(index);
    slot.kind = 1; slot.duty = duty; slot.frequency = frequency;
    slot.sequence.store(ticket + 1, std::memory_order_release);
}

void declare_new_pins()
{
    std::string text;
    for (int index = 0; index < pin_count; ++index) {
        if (declared[index]) continue;
        const auto name = pin_name(index);
        if (!Pin::has_external_pin(name)) continue;
        declared[index] = true;
        is_input[index] = Pin::external_is_input(name);
        bool value = false;
        if (Pin::external_level(name, value)) { level[index] = value; level_known[index] = true; }
        append(text, "N %d %s %s\n", index, name.c_str(), is_input[index] ? "in" : "out");
    }
    pending_declarations += text;
}

void emit_full(std::uint64_t now_us)
{
    FullState state;
    for (int i = 0; i < 6; ++i)
        if (axes[i].present) state.axes.push_back({static_cast<std::uint8_t>(i), axes[i].position, axes[i].up, axes[i].down});
    for (int index = 0; index < pin_count; ++index) {
        if (!declared[index]) continue;
        bool value = level[index];
        if (is_input[index]) Pin::external_level(pin_name(index), value);
        if (value) state.pins[index / 8] = static_cast<std::uint8_t>(state.pins[index / 8] | (1u << (index % 8)));
    }
    for (const auto& channel : channels)
        state.channels.push_back({channel.heater_level < 0 ? 0 : static_cast<std::int64_t>(std::llround(channel.temperature * 100.0)),
                                  static_cast<std::uint8_t>(channel.heater_level > 0 ? 1 : 0)});
    for (int index = 0; index < 8; ++index)
        if (duty_known[index]) state.pwm.push_back({static_cast<std::uint8_t>(index), duty_value[index], duty_frequency[index]});
    const auto body = encode_state(state);
    std::string payload;
    put16(payload, static_cast<std::uint16_t>(body.size()));
    payload += body;
    record(RecState, 0, route_all(), now_us, payload);
}

// Emits ring events stamped up to now_us; later ones wait for the next poll so that records leave in time order
// (the samples and state written after the drain carry now_us).
void drain(std::uint64_t now_us)
{
    while (!send_blocked.load(std::memory_order_relaxed)) {
        const auto available = head.load(std::memory_order_acquire);
        if (tail >= available) break;
        Raw& slot = ring[tail % ring_size];
        if (slot.sequence.load(std::memory_order_acquire) != tail + 1) break;   // producer still writing
        if (slot.time_us > now_us) break;
        const int pin = slot.pin;
        const bool value = slot.level != 0;
        const auto time_us = slot.time_us;
        const auto kind = slot.kind; const auto duty = slot.duty; const auto frequency = slot.frequency;
        ++tail;
        tail_published.store(tail, std::memory_order_release);
        if (kind == 1) {   // PWM duty change
            if (!duty_known[pin]) {
                if (const Pwm* pwm = Pwm::get_allocation(pin / 4, pin % 4)) send_declarations("W " + std::to_string(pin) + " " + pwm->to_string() + "\n", time_us);
            }
            duty_known[pin] = true; duty_value[pin] = duty; duty_frequency[pin] = frequency;
            std::string payload;
            put16(payload, duty); put32(payload, frequency);
            record(RecDuty, static_cast<std::uint8_t>(pin), route_all(), time_us, payload);
            continue;
        }
        level[pin] = value; level_known[pin] = true;
        if (step_axis[pin] >= 0) {
            auto& axis = axes[step_axis[pin]];
            if (value ^ axis.step_inverted) {   // active edge: one step
                axis.position += axis.negative ? -1 : 1;
                if (axis.negative) ++axis.down; else ++axis.up;
                // Steps are always sent to the log; the bench gets them only in "steps" format.
                const std::uint8_t route = static_cast<std::uint8_t>(((options.bench && !options.positions) ? route_bench : 0) | (options.log ? route_log : 0));
                record(RecStep, static_cast<std::uint8_t>(step_axis[pin]), route, time_us, std::string(1, axis.negative ? '\0' : '\1'));
            }
        } else {
            if (dir_axis[pin] >= 0) axes[dir_axis[pin]].negative = value ^ axes[dir_axis[pin]].dir_inverted;
            record(RecPin, static_cast<std::uint8_t>(pin), route_all(), time_us, std::string(1, value ? '\1' : '\0'));
        }
    }
}

// ---- Inputs forced by the bench, pacing, PWM duty and tool changes ----
std::atomic<double> pace_limit{std::numeric_limits<double>::infinity()};
bool pace_held_reported{false};
double pace_limit_reported{-1};
std::mutex tool_lock;
std::deque<int> tool_events;
bool repeat_probe{false};
std::atomic<bool> probe_ready_supported{false};
std::atomic<bool> homing_ready_supported{false};
bool homing_debounce_supported{false}; // Read and written only by the stream poll task.
void report_probe(std::uint64_t now_us);
void accept_probe_ready(int pin, std::uint32_t token);

#include "v2_bench_inputs.inc"

void send_hello(std::uint64_t now_us)
{
    repeat_probe = true;
    std::string payload;
    put16(payload, 2); put32(payload, options.generation); put64(payload, boot_us); put32(payload, static_cast<std::uint32_t>(ring_size));
    const std::string build_id = __GITVERSIONSTRING__;
    payload.push_back(static_cast<char>(std::min<std::size_t>(build_id.size(), 255)));
    payload += build_id.substr(0, 255);
    record(RecHello, 0, route_all(), now_us, payload);
    const std::string known = all_declarations;
    send_declarations("R\n" + known, now_us);
    emit_full(now_us);
}

std::uint64_t ring_occupancy()
{
    return head.load(std::memory_order_relaxed) - tail_published.load(std::memory_order_relaxed);
}
int occupancy_band(std::uint64_t occupancy)
{
    return static_cast<int>(std::min<std::uint64_t>(3, occupancy * 4 / ring_size));
}

void report_pace(std::uint64_t now_us, std::uint64_t occupancy, bool force)
{
    if (!options.pace) return;
    const int band = occupancy_band(occupancy);
    if (band != pace_band) { pace_band = band; force = true; }
    const double limit = pace_limit.load();
    const bool held = static_cast<double>(now_us) >= limit;
    if (!force && held == pace_held_reported && limit == pace_limit_reported) return;
    pace_held_reported = held; pace_limit_reported = limit;
    std::string payload;
    put64(payload, static_cast<std::uint64_t>(limit));
    payload.push_back(held ? '\1' : '\0');
    put32(payload, static_cast<std::uint32_t>(occupancy));
    record(RecPace, 0, route_all(), now_us, payload);
}

void drain_tools(std::uint64_t now_us)
{
    std::deque<int> events;
    {
        smoothie::server::TaskLock hold(tool_lock);
        events.swap(tool_events);
    }
    for (const int tool : events) {
        std::string payload;
        put16(payload, static_cast<std::uint16_t>(static_cast<std::int16_t>(tool)));
        record(RecTool, 0, route_all(), now_us, payload);
    }
}

void sample(std::uint64_t now_us)
{
    // Input pins carry no edge callbacks: sample them and report changes.
    for (int index = 0; index < pin_count; ++index) {
        if (!declared[index] || !is_input[index]) continue;
        bool value = false;
        if (!Pin::external_level(pin_name(index), value)) continue;
        const auto& input = forced_inputs[index];
        if (input.first_read.load(std::memory_order_relaxed) != no_read) {
            value = input.level.load(std::memory_order_relaxed) != 0;
        }
        if (input_known[index] && input_level[index] == value) continue;
        input_known[index] = true; input_level[index] = value;
        record(RecPin, static_cast<std::uint8_t>(index), route_all(), now_us, std::string(1, value ? '\1' : '\0'));
    }
    if (options.bench && options.positions) {
        unsigned mask = 0;
        std::string deltas;
        for (int i = 0; i < 6; ++i) {
            if (!axes[i].present || axes[i].position == axes[i].reported) continue;
            mask |= 1u << i;
            put_svarint(deltas, axes[i].position - axes[i].reported);
            axes[i].reported = axes[i].position;
        }
        if (mask) {
            std::string payload;
            put16(payload, static_cast<std::uint16_t>(mask));
            record(RecDiff, 0, route_bench, now_us, payload + deltas);
        }
    }
    for (std::size_t index = 0; index < channels.size(); ++index) {
        auto& channel = channels[index];
        const auto observed = smoothie::server::v2_thermal_observe(channel.name);
        if (!observed) continue;
        const double rounded = std::round(observed->temperature_c * 100.0) / 100.0;
        const int heater = observed->output_level ? 1 : 0;
        if (rounded == channel.temperature && heater == channel.heater_level) continue;
        channel.temperature = rounded; channel.heater_level = heater;
        std::string payload;
        put32(payload, static_cast<std::uint32_t>(static_cast<std::int32_t>(std::llround(rounded * 100.0))));
        payload.push_back(static_cast<char>(heater));
        record(RecTemp, static_cast<std::uint8_t>(index), route_all(), now_us, payload);
    }
}
}

#include "v2_bench_options.inc"

namespace smoothie::server {
bool v2_configure_bench()
{
    if (const int error = parse_options()) {
        std::printf("ERROR: invalid bench stream options (error %d)\n", error);
        return false;
    }
    if (options.descriptor < 0) return true;
    for (int i = 0; i < pin_count; ++i) { step_axis[i] = -1; dir_axis[i] = -1; }
    const auto& motors = Robot::getInstance()->actuators;
    for (std::size_t i = 0; i < motors.size() && i < std::size(actuator_names); ++i) {
        const auto& motor = *motors[i];
        const auto& step_pin = motor.bench_step_pin();
        const auto& dir_pin = motor.bench_direction_pin();
        const int step = Pin::external_pin_index(step_pin.to_string());
        const int dir = Pin::external_pin_index(dir_pin.to_string());
        if (step < 0 || step >= pin_count || dir < 0 || dir >= pin_count) continue;
        Axis axis;
        axis.present = true;
        axis.actuator = actuator_names[i];
        axis.step_pin = step; axis.dir_pin = dir;
        axis.step_inverted = step_pin.is_inverting(); axis.dir_inverted = dir_pin.is_inverting();
        axis.steps_per_mm = motor.get_steps_per_mm();
        axes[i] = axis;
        step_axis[step] = static_cast<int>(i);
        dir_axis[dir] = static_cast<int>(i);
        append(pending_declarations, "A %c %s %s %s %d %g\n", axis_letters[i], actuator_names[i], pin_name(step).c_str(),
               pin_name(dir).c_str(), axis.dir_inverted ? 1 : 0, axis.steps_per_mm);
    }
    // Pins first, so each axis starts from the level its direction pin really has.
    declare_new_pins();
    for (auto& axis : axes)
        if (axis.present && level_known[axis.dir_pin]) axis.negative = level[axis.dir_pin] ^ axis.dir_inverted;
    for (const auto& binding : v2_thermal_bindings()) {
        Channel channel;
        channel.name = binding.sensor_channel;
        channel.heater = binding.heater_pin;
        channels.push_back(channel);
        append(pending_declarations, "C %s %s\n", binding.sensor_channel.c_str(), binding.heater_pin.c_str());
    }
    if (options.pace) pace_limit.store(0.0);
    vTaskSuspendAll();
    Pin::add_input_provider(read_forced_input);
    xTaskResumeAll();
    Dispatcher::getInstance()->add_handler(Dispatcher::MCODE_HANDLER, 6, [](GCode& gcode, OutputStream&) {
        if (gcode.has_arg('T')) {
            smoothie::server::TaskLock hold(tool_lock);
            if (tool_events.size() < 256) tool_events.push_back(gcode.get_int_arg('T'));
        }
        return false;   // observation only: the firmware's own handling is unchanged
    });
    vTaskSuspendAll();
    const auto token = Pin::add_output_observer([](int pin, bool value) { if (pin >= 0 && pin < pin_count) capture(pin, value); });
    xTaskResumeAll();
    if (!token) {
        std::printf("ERROR: bench stream cannot observe output pins\n");
        return false;
    }
    std::printf("INFO: bench stream enabled (%s%s, %zu actuators)\n", options.bench ? (options.positions ? "positions" : "steps") : "no bench target",
                options.log ? " + io log" : "", static_cast<std::size_t>(std::count_if(std::begin(axes), std::end(axes), [](const Axis& a) { return a.present; })));
    started.store(true, std::memory_order_release);
    return true;
}
}

extern "C" void v2_bench_poll(void)
{
    if (!started.load(std::memory_order_acquire)) return;
    // Retry the pending packet before draining more records into it. Otherwise
    // an extended stall can grow the packet past the socket's datagram limit.
    if (send_blocked.load(std::memory_order_relaxed)) {
        send_batch();
        if (send_blocked.load(std::memory_order_relaxed)) return;
    }
    const auto now_us = static_cast<std::uint64_t>(sim_v2_timer_now_us());
    const std::uint64_t tick = xTaskGetTickCount();
    if (!sent_reset) {
        sent_reset = true;
        boot_us = now_us;
        send_hello(now_us);
        send_declarations("R\n" + pending_declarations, now_us);
        pending_declarations.clear();
        last_sample_tick = last_snapshot_tick = tick;
        emit_full(now_us);
    }
    if (!pending_declarations.empty()) {
        send_declarations(pending_declarations, now_us);
        pending_declarations.clear();
    }
    const auto occupancy_before_drain = ring_occupancy();
    drain(now_us);
    if (send_blocked.load(std::memory_order_relaxed)) return;
    read_controls(now_us);
    const bool replying_hello = hello_pending;
    if (replying_hello) { hello_pending = false; send_hello(now_us); }
    drain_tools(now_us);
    report_probe(now_us);
    // Publish pre-drain band changes after the drain so a held report remains
    // a watermark for the timer-driven records through this timestamp.
    if (occupancy_band(occupancy_before_drain) != pace_band) {
        report_pace(now_us, occupancy_before_drain, false);
    }
    // A reattached simulator needs a fresh ceiling even if the firmware is already held.
    report_pace(now_us, ring_occupancy(), replying_hello);
    if (tick - last_sample_tick >= pdMS_TO_TICKS(sample_ms)) {
        last_sample_tick = tick;
        sample(now_us);
    }
    if (tick - last_snapshot_tick >= pdMS_TO_TICKS(snapshot_ms)) {
        last_snapshot_tick = tick;
        declare_new_pins();
        if (!pending_declarations.empty()) { send_declarations(pending_declarations, now_us); pending_declarations.clear(); }
        emit_full(now_us);
        report_pace(now_us, ring_occupancy(), true);
        const auto lost = dropped_events.load(std::memory_order_relaxed);
        if (lost != reported_drops) {
            std::string payload;
            put32(payload, static_cast<std::uint32_t>(lost - reported_drops));
            record(RecDropped, 0, route_all(), now_us, payload);
            reported_drops = lost;
        }
    }
    flush(true);
}

extern "C" double v2_bench_pace_limit_us(void)
{
    return pace_limit.load(std::memory_order_relaxed);
}

// PWM duty or frequency changed on the firmware side (called from Pwm::set / set_frequency; AB-13a).
extern "C" void v2_bench_duty_changed(int timer, int channel)
{
    if (!started.load(std::memory_order_acquire) || options.descriptor < 0) return;
    const Pwm* pwm = Pwm::get_allocation(timer, channel);
    if (!pwm) return;
    capture_duty(timer * 4 + channel, static_cast<std::uint16_t>(std::lround(std::max(0.0f, std::min(1.0f, pwm->get())) * 65535.0f)), pwm->get_frequency());
}

// True while the capture ring is above its 75 % high-water mark: the timer driver then stops advancing simulated time (AB-13b).
extern "C" int v2_bench_ring_high(void)
{
    bool ring_high = false;
    bool socket_high = false;
#ifndef SMOOTHIE_BENCH_TEST_NO_RING_CLAMP
    ring_high = occupancy_band(ring_occupancy()) == 3;
#endif
#ifndef SMOOTHIE_BENCH_TEST_NO_SOCKET_CLAMP
    socket_high = send_blocked.load(std::memory_order_relaxed) || socket_pressure();
#endif
    return ring_high || socket_high;
}
#include "v2_bench_probe.inc"
