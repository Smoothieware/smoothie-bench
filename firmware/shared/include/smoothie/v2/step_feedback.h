// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once
#include <cstddef>

namespace smoothie { namespace v2 {

struct StepPulse {
    std::size_t actuator;
    bool direction_level;
    bool enabled;
    double firmware_steps_per_mm;
};
enum class StepDelivery { NoObserver, Delivered, Rejected };

// The consumer owns the callback context. Attach/detach only while stepping is
// stopped, serialized with publishing; callbacks must not mutate this port.
// Publishing neither allocates nor schedules work. Adapter rejection is visible
// to the caller and must be reported by the consumer's machine-health path.
class StepFeedbackPort {
public:
    using Observer = bool (*)(void*, const StepPulse&);
    bool attached() const { return observer_ != nullptr; }
    bool attach(Observer observer, void* context) {
        if (!observer || observer_) return false;
        observer_ = observer;
        context_ = context;
        return true;
    }
    bool detach(Observer observer, void* context) {
        if (!observer_ || observer_ != observer || context_ != context) return false;
        observer_ = nullptr;
        context_ = nullptr;
        return true;
    }
    StepDelivery publish(const StepPulse& pulse) const {
        if (!observer_) return StepDelivery::NoObserver;
        return observer_(context_, pulse) ? StepDelivery::Delivered : StepDelivery::Rejected;
    }
private:
    Observer observer_ = nullptr;
    void* context_ = nullptr;
};

// Firmware instances are separate processes; both consumers use this same port.
inline StepFeedbackPort& step_feedback_port() {
    static StepFeedbackPort port;
    return port;
}

} }
