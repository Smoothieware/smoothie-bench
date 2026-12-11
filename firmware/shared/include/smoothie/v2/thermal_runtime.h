// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once
#include <smoothie/models/thermal_model.h>
#include <functional>
#include <string>
#include <vector>

namespace smoothie::v2 {
enum class HeaterFault { Normal, Disconnected, StuckOn };
enum class SensorFault { Normal, Disconnected, Shorted, Frozen };
struct ThermalBinding {
    std::string heater_pin, sensor_channel;
    bool active_level;
    models::ThermalConfig thermal;
    models::BetaThermistorConfig sensor;
    double initial_c;
    double sensor_lag_seconds = 0;
    HeaterFault heater_fault = HeaterFault::Normal;
    SensorFault sensor_fault = SensorFault::Normal;
};
struct ThermalObservation {
    double temperature_c;
    bool output_level;
    unsigned long transitions;
    double sensor_temperature_c;
    std::uint16_t adc;
    HeaterFault heater_fault;
    SensorFault sensor_fault;
};
// One owner per firmware process. Caller serializes every operation, pin writes
// and clock access; stop before destroying the HAL or clock dependencies.
class ThermalRuntime {
public:
    using Clock = std::function<double()>;
    ~ThermalRuntime();
    ThermalRuntime() = default;
    ThermalRuntime(const ThermalRuntime&) = delete;
    ThermalRuntime& operator=(const ThermalRuntime&) = delete;
    bool start(const std::vector<ThermalBinding>&, Clock);
    bool advance(double time_seconds);
    std::string command(const std::string& arguments);
    bool set_faults(const std::string&, HeaterFault, SensorFault);
    void stop();
    bool healthy() const { return started_ && healthy_; }
    std::optional<ThermalObservation> observe(const std::string&) const;
private:
    struct Channel {
        int pin;
        std::string sensor;
        bool active_level, output_level;
        models::ThermalFeedback feedback;
        unsigned long transitions;
        HeaterFault heater_fault;
        SensorFault sensor_fault;
        std::uint16_t adc;
    };
    bool sample(Channel&, bool, double);
    void output_changed(int, bool);
    std::vector<Channel> channels_;
    Clock clock_;
    std::size_t observer_ = 0;
    bool started_ = false, healthy_ = false;
};
}
