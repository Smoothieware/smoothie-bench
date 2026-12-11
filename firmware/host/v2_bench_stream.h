#pragma once

#ifdef __cplusplus
#include <cstdint>
extern "C" {
#endif
/* Options (from the trailing "--bench-*" startup arguments, see v2_host_startup.h):
 *   --bench-fd=N        nonblocking connected Unix sequenced-packet socket to the supervisor
 *   --bench-format=F    "steps" or "positions" (what the bench target wants)
 *   --bench-log         also produce the step-resolution I/O log stream
 *   --bench-pace        simulated time stops at the limit the bench grants (starts at 0) */
/* Called by the existing synthetic timer task outside its suspended-scheduler section. */
void v2_bench_poll(void);
/* Upper bound for simulated microseconds since boot; infinity unless --bench-pace was given. */
double v2_bench_pace_limit_us(void);
/* Non-zero while the capture ring is above 75 %: simulated time must not advance (AB-13b). */
int v2_bench_ring_high(void);
#ifdef __cplusplus
}
namespace smoothie::server {
// Lives for one firmware probing or homing move. Waits for the bench to reach a grant boundary before motion.
class ProbeCycle {
public:
    ProbeCycle(int pin, float feed_mm_s);
    ~ProbeCycle();
    ProbeCycle(const ProbeCycle&) = delete;
    ProbeCycle& operator=(const ProbeCycle&) = delete;
    bool ready() const { return ready_; }

private:
    ProbeCycle(int pin, float feed, unsigned axes, bool backing_off, std::uint32_t debounce_polls);
    friend class HomingCycle;
    unsigned token_{0};
    bool ready_{true};
};

class HomingCycle {
public:
    HomingCycle(float feed, unsigned axes, bool backing_off, float debounce_ms);
    bool ready() const { return cycle_.ready(); }

private:
    ProbeCycle cycle_;
};

// Discover actuators and pins and start capturing. A no-op returning true when no stream was requested.
bool v2_configure_bench();
}
#endif
