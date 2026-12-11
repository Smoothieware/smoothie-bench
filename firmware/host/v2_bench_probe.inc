// Included by the bench stream, whose poll task owns outgoing probe records.
namespace {
struct ProbeArm {
    std::uint32_t token{0};
    std::uint32_t feed_um_s{0};
    int pin{-1};
    unsigned axes{0};
    bool backing_off{false};
    std::uint32_t debounce_polls{0};
};
std::mutex probe_lock;
ProbeArm active_probe, reported_probe;
std::uint32_t next_probe_token{0}, ready_probe_token{0};

void report_probe(std::uint64_t now_us)
{
    ProbeArm current;
    {
        std::lock_guard<std::mutex> hold(probe_lock);
        current = active_probe;
    }
    if (current.token == reported_probe.token && !repeat_probe) return;
    repeat_probe = false;
    // A new token supersedes the old one. A disarm names the old token explicitly.
    const auto& announcement = current.token ? current : reported_probe;
    if (announcement.token) {
        std::string payload;
        put32(payload, announcement.token);
        if (current.token) put32(payload, announcement.feed_um_s);
        if (announcement.pin == homing_ready_index) {
            if (current.token) {
                payload.push_back(static_cast<char>(announcement.axes));
                payload.push_back(static_cast<char>(announcement.backing_off));
                if (homing_debounce_supported) put32(payload, announcement.debounce_polls);
            }
            record(RecHoming, 0, route_all(), now_us, payload);
        } else {
            record(RecProbe, static_cast<std::uint8_t>(announcement.pin), route_all(), now_us, payload);
        }
    }
    reported_probe = current;
}


void accept_probe_ready(int pin, std::uint32_t token)
{
    std::lock_guard<std::mutex> hold(probe_lock);
    if (active_probe.token == token && active_probe.pin == pin) ready_probe_token = token;
}
}

smoothie::server::ProbeCycle::ProbeCycle(int pin, float feed_mm_s)
    : ProbeCycle(pin, feed_mm_s, 0, false, 0)
{
}

smoothie::server::HomingCycle::HomingCycle(float feed, unsigned axes, bool backing_off, float debounce_ms)
    : cycle_(homing_ready_index, feed, axes, backing_off,
          std::isfinite(debounce_ms) ? static_cast<std::uint32_t>(std::clamp(
              std::ceil(static_cast<double>(debounce_ms) / 10.0), 0.0, static_cast<double>(UINT32_MAX))) : 0U)
{
}

smoothie::server::ProbeCycle::ProbeCycle(int pin, float feed_mm_s, unsigned axes, bool backing_off,
                                        std::uint32_t debounce_polls)
{
    const bool homing = pin == homing_ready_index;
    const auto& supported = homing ? homing_ready_supported : probe_ready_supported;
    if (!started.load(std::memory_order_acquire) || !options.pace || !supported.load()) return;
    if (homing ? axes == 0 : (pin < 0 || pin >= pin_count)) return;
    const double feed_um_s = std::isfinite(feed_mm_s)
        ? std::clamp(static_cast<double>(feed_mm_s) * 1000.0, 0.0, static_cast<double>(UINT32_MAX))
        : 0.0;
    {
        std::lock_guard<std::mutex> hold(probe_lock);
        if (++next_probe_token == 0) ++next_probe_token;
        token_ = next_probe_token;
        ready_probe_token = 0;
        active_probe = {token_, static_cast<std::uint32_t>(std::ceil(feed_um_s)), pin, axes, backing_off, debounce_polls};
    }
    ready_ = false;
    while (!Module::is_halted()) {
        {
            std::lock_guard<std::mutex> hold(probe_lock);
            if (ready_probe_token == token_ || !supported.load()) {
                ready_ = true;
                break;
            }
        }
        vTaskDelay(1);
    }
}

smoothie::server::ProbeCycle::~ProbeCycle()
{
    if (!token_) return;
    std::lock_guard<std::mutex> hold(probe_lock);
    if (active_probe.token == token_) active_probe = {};
}
