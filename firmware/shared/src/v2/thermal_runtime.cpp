// SPDX-License-Identifier: GPL-2.0-or-later
#include <smoothie/v2/thermal_runtime.h>
#include <Adc.h>
#include <Pin.h>
#include <cmath>
#include <limits>
#include <set>
#include <sstream>
#include <locale>
#include <iomanip>
#include <utility>

namespace smoothie::v2 {
namespace {
ThermalRuntime* active_runtime = nullptr;
bool valid(HeaterFault fault) {
    return fault == HeaterFault::Normal || fault == HeaterFault::Disconnected || fault == HeaterFault::StuckOn;
}
bool valid(SensorFault fault) {
    return fault == SensorFault::Normal || fault == SensorFault::Disconnected ||
        fault == SensorFault::Shorted || fault == SensorFault::Frozen;
}
const char* name(HeaterFault fault) {
    switch (fault) {
        case HeaterFault::Normal: return "normal";
        case HeaterFault::Disconnected: return "disconnected";
        case HeaterFault::StuckOn: return "stuck_on";
    }
    return "invalid";
}
const char* name(SensorFault fault) {
    switch (fault) {
        case SensorFault::Normal: return "normal";
        case SensorFault::Disconnected: return "disconnected";
        case SensorFault::Shorted: return "shorted";
        case SensorFault::Frozen: return "frozen";
    }
    return "invalid";
}
bool heating(bool level, bool active_level, HeaterFault fault) {
    return fault == HeaterFault::StuckOn || (fault == HeaterFault::Normal && level == active_level);
}
}
ThermalRuntime::~ThermalRuntime() { stop(); }
bool ThermalRuntime::start(const std::vector<ThermalBinding>& bindings, Clock clock)
{
    if (active_runtime || started_ || bindings.empty() || !clock) return false;
    const double now = clock();
    if (!std::isfinite(now)) return false;
    std::vector<Channel> candidate;
    std::set<int> pins, sensors;
    for (const auto& binding : bindings) {
        if (!valid(binding.heater_fault) || !valid(binding.sensor_fault)) return false;
        const int pin = Pin::external_pin_index(binding.heater_pin);
        const int sensor = Adc::external_channel_index(binding.sensor_channel);
        bool level = false;
        if (!Pin::external_is_output(binding.heater_pin) || sensor < 0 ||
            !pins.insert(pin).second || !sensors.insert(sensor).second ||
            !Pin::external_level(binding.heater_pin, level)) return false;
        auto feedback = models::ThermalFeedback::create(binding.thermal, binding.sensor,
                                        binding.initial_c, now, heating(level,binding.active_level,binding.heater_fault),
                                        binding.sensor_lag_seconds);
        if (!feedback) return false;
        candidate.push_back({pin,binding.sensor_channel,binding.active_level,level,*feedback,0,
                             binding.heater_fault,binding.sensor_fault,
                             *models::beta_thermistor_adc(binding.sensor,binding.initial_c)});
    }
    const auto token = Pin::add_output_observer([this](int pin, bool level) { output_changed(pin,level); });
    if (!token) return false;
    channels_ = std::move(candidate);
    clock_ = std::move(clock);
    observer_ = token;
    active_runtime = this;
    started_ = healthy_ = true;
    if (!advance(now)) { stop(); return false; }
    return true;
}
bool ThermalRuntime::sample(Channel& channel, bool level, double now)
{
    auto value = channel.feedback.advance(now, heating(level,channel.active_level,channel.heater_fault));
    if (value) {
        switch (channel.sensor_fault) {
            case SensorFault::Normal: break;
            case SensorFault::Disconnected: value = 4095; break;
            case SensorFault::Shorted: value = 0; break;
            case SensorFault::Frozen: value = channel.adc; break;
        }
    }
    if (!value || !Adc::set_external_value(channel.sensor, *value)) {
        healthy_ = false;
        return false;
    }
    if (level != channel.output_level && channel.transitions != std::numeric_limits<unsigned long>::max())
        ++channel.transitions;
    channel.output_level = level;
    channel.adc = *value;
    return true;
}
void ThermalRuntime::output_changed(int pin, bool level)
{
    if (!healthy()) return;
    const double now = clock_();
    for (auto& channel : channels_) if (channel.pin == pin) sample(channel,level,now);
}
bool ThermalRuntime::advance(double now)
{
    if (!healthy()) return false;
    for (auto& channel : channels_) if (!sample(channel,channel.output_level,now)) return false;
    return true;
}
std::optional<ThermalObservation> ThermalRuntime::observe(const std::string& sensor) const
{
    if (!started_) return std::nullopt;
    for (const auto& channel : channels_) if (channel.sensor == sensor)
        return ThermalObservation{channel.feedback.temperature_c(),channel.output_level,channel.transitions,
                                  channel.feedback.sensor_temperature_c(),channel.adc,
                                  channel.heater_fault,channel.sensor_fault};
    return std::nullopt;
}
bool ThermalRuntime::set_faults(const std::string& sensor, HeaterFault heater, SensorFault sensing)
{
    if (!healthy() || !valid(heater) || !valid(sensing)) return false;
    for (auto& channel : channels_) if (channel.sensor == sensor) {
        const double now = clock_();
        // Integrate the preceding fault state up to the change instant before
        // installing the new state; a frozen sensor holds that final sample.
        if (!sample(channel,channel.output_level,now)) return false;
        channel.heater_fault = heater;
        channel.sensor_fault = sensing;
        return sample(channel,channel.output_level,now);
    }
    return false;
}
std::string ThermalRuntime::command(const std::string& arguments)
{
    const std::string rejected = "{\"synthetic\":true,\"ok\":false,\"error\":\"invalid thermal command or unbound sensor\"}\n";
    std::istringstream input(arguments);
    input.imbue(std::locale::classic());
    std::string verb, sensor, heater, sensing, extra;
    input >> verb;
    if (verb == "fault") {
        if (!(input >> sensor >> heater >> sensing) || (input >> extra)) return rejected;
        std::optional<HeaterFault> heater_fault;
        std::optional<SensorFault> sensor_fault;
        for (auto candidate : {HeaterFault::Normal,HeaterFault::Disconnected,HeaterFault::StuckOn})
            if (heater == name(candidate)) heater_fault = candidate;
        for (auto candidate : {SensorFault::Normal,SensorFault::Disconnected,SensorFault::Shorted,SensorFault::Frozen})
            if (sensing == name(candidate)) sensor_fault = candidate;
        if (!heater_fault || !sensor_fault || !set_faults(sensor,*heater_fault,*sensor_fault)) return rejected;
    } else if (verb != "status" || (input >> extra)) return rejected;
    if (healthy()) advance(clock_());
    std::ostringstream output;
    output.imbue(std::locale::classic());
    output << std::boolalpha << std::setprecision(17);
    output << "{\"synthetic\":true,\"ok\":" << healthy() << ",\"healthy\":" << healthy() << ",\"channels\":[";
    bool first = true;
    for (const auto& channel : channels_) {
        if (!first) output << ',';
        first = false;
        // Sensor names originate from allocated, validated ADC channels.
        output << "{\"sensor_channel\":\"" << channel.sensor << "\",\"temperature_c\":" << channel.feedback.temperature_c()
               << ",\"sensor_temperature_c\":" << channel.feedback.sensor_temperature_c()
               << ",\"adc\":" << channel.adc << ",\"output_level\":" << channel.output_level
               << ",\"transitions\":" << channel.transitions
               << ",\"heater_fault\":\"" << name(channel.heater_fault)
               << "\",\"sensor_fault\":\"" << name(channel.sensor_fault) << "\"}";
    }
    output << "]}\n";
    return output.str();
}
void ThermalRuntime::stop()
{
    if (observer_) Pin::remove_output_observer(observer_);
    observer_ = 0;
    if (active_runtime == this) active_runtime = nullptr;
    for (const auto& channel : channels_) Adc::clear_external_value(channel.sensor);
    channels_.clear();
    clock_ = {};
    started_ = healthy_ = false;
}
}
