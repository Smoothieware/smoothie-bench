// Included in the stream's private namespace. Only the input provider runs in
// other firmware tasks or in the synthetic timer callbacks.
constexpr std::uint8_t pace_supports_input_observations = 2;
bool input_observations_supported = false;
constexpr std::uint64_t no_read = std::numeric_limits<std::uint64_t>::max();
struct ForcedInput {
    std::atomic<std::uint8_t> level{2};
    std::atomic<std::uint64_t> first_read{no_read};
    std::uint64_t command_id{0}, requested_at{0};
    bool awaiting_read{false};
};
ForcedInput forced_inputs[pin_count];
std::uint64_t input_command_id = 0;
std::vector<Record> pending_controls;
std::size_t next_control = 0;

bool read_forced_input(int pin, bool& value)
{
    if (pin < 0 || pin >= pin_count) return false;
    auto& input = forced_inputs[pin];
    const auto level = input.level.load(std::memory_order_relaxed);
    if (level > 1) return false;
    value = level != 0;
    if (input.first_read.load(std::memory_order_relaxed) == no_read) {
        auto empty = no_read;
        const auto time = static_cast<std::uint64_t>(sim_v2_timer_now_us());
        input.first_read.compare_exchange_strong(empty, time, std::memory_order_relaxed);
    }
    return true;
}

// Carry the actual time in the payload. First reads can precede the later motion
// already drained into this packet, so the ordered record header uses poll time.
void report_input(std::uint8_t pin, std::uint8_t level, bool read, std::uint64_t id,
                  std::uint64_t requested, std::uint64_t observed, std::uint64_t now_us)
{
    std::string payload;
    payload.push_back(static_cast<char>(level));
    payload.push_back(read ? '\1' : '\0');
    if (input_observations_supported) {
        put64(payload, id);
        put64(payload, requested);
        put64(payload, observed);
        record(RecInput, pin, route_all(), now_us, payload);
        return;
    }
    if (read || level == 2) {
        if (level == 2) payload[0] = '\0';
        record(RecInput, pin, route_all(), now_us, payload);
    }
}

void report_input_read(std::uint8_t pin, ForcedInput& input, std::uint64_t stamp, std::uint64_t now_us)
{
    if (!input.awaiting_read || stamp == no_read) return;
    input.awaiting_read = false;
    report_input(pin, input.level.load(std::memory_order_relaxed), true,
                 input.command_id, input.requested_at, stamp, now_us);
}

void apply_input(const Record& command, std::uint64_t now_us)
{
    auto& input = forced_inputs[command.index];
    const auto old_level = input.level.load(std::memory_order_relaxed);
    const auto level = static_cast<std::uint8_t>(command.payload[0]);
    // Do not allow another task to see a new level with the old read latch.
    vTaskSuspendAll();
    const auto stamp = input.first_read.exchange(no_read, std::memory_order_relaxed);
    input.level.store(level, std::memory_order_relaxed);
    xTaskResumeAll();
    if (input.awaiting_read && stamp != no_read) {
        report_input(command.index, old_level, true, input.command_id, input.requested_at, stamp, now_us);
    }
    input.command_id = ++input_command_id;
    input.requested_at = command.time_us;
    input.awaiting_read = level < 2;
    report_input(command.index, level, false, input.command_id, input.requested_at, now_us, now_us);
}

void read_controls(std::uint64_t now_us)
{
    if (options.descriptor < 0) return;
    for (int pin = 0; pin < pin_count; ++pin) {
        auto& input = forced_inputs[pin];
        report_input_read(static_cast<std::uint8_t>(pin), input,
                          input.first_read.load(std::memory_order_relaxed), now_us);
    }
    bool changed[pin_count]{};
    std::uint8_t buffer[4096];
    for (int received = 0; ; ) {
        if (next_control == pending_controls.size()) {
            if (received == 16) return;
            ++received;
            pending_controls.clear();
            next_control = 0;
            const auto count = ::recv(options.descriptor, buffer, sizeof(buffer), MSG_DONTWAIT);
            if (count <= 0) return;
            if (!parse_records(buffer, static_cast<std::size_t>(count), pending_controls)) continue;
            if (pending_controls.empty()) continue;
        }
        const auto& command = pending_controls[next_control];
        if (command.kind == RecInput && command.index < pin_count && command.payload.size() == 1
            && static_cast<std::uint8_t>(command.payload[0]) <= 2) {
            // Leave each distinct level visible for at least one timer-task
            // interval, even when a short pulse arrived together in one packet.
            if (changed[command.index]) return;
            changed[command.index] = true;
            apply_input(command, now_us);
        } else if (command.kind == RecEncoder && command.payload.size() == 8 && command.index < pin_count) {
            const auto* data = reinterpret_cast<const std::uint8_t*>(command.payload.data());
            spindle_count.store(get32(data) & 0xffff);
            static std::uint32_t last_turn = 0;
            const auto turn = get32(data + 4);
            if (turn != last_turn) {
                last_turn = turn;
                spindle_index_us.store(static_cast<std::uint32_t>(command.time_us ? command.time_us : now_us));
                const auto pin = std::string("P") + char('A' + command.index / 16) + std::to_string(command.index % 16);
                Pin::set_external_level(pin, true);
                Pin::set_external_level(pin, false);
            }
        } else if (command.kind == RecProbe && command.payload.size() == 4) {
            accept_probe_ready(command.index, get32(reinterpret_cast<const std::uint8_t*>(command.payload.data())));
        } else if (command.kind == RecInputDrain && command.index == 0 && command.payload.size() == 10) {
            // The input queue is consumed in order, even when two writes to the same pin span polls.
            record(RecInputDrain, 0, route_all(), now_us, command.payload);
        } else if (command.kind == RecHello) {
            hello_pending = true;
        } else if (command.kind == RecPace && command.payload.size() == 8) {
            probe_ready_supported.store((command.index & pace_supports_probe) != 0);
            homing_ready_supported.store((command.index & pace_supports_homing) != 0);
            homing_debounce_supported = (command.index & pace_supports_homing_debounce) != 0;
            input_observations_supported = (command.index & pace_supports_input_observations) != 0;
            pace_limit.store(static_cast<double>(get64(reinterpret_cast<const std::uint8_t*>(command.payload.data()))));
        }
        ++next_control;
        if (send_blocked.load(std::memory_order_relaxed)) return;
    }
}
