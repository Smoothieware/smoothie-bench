#pragma once

#include <optional>
#include <cstdint>

namespace smoothie::models {

struct ThermalConfig {
    double ambient_c;
    double time_constant_seconds;
    double full_power_rise_c;
};

struct BetaThermistorConfig {
    double reference_ohms;
    double reference_c;
    double beta_kelvin;
    double parallel_ohms; // zero means no parallel resistor
    double pullup_ohms;
};

// A 12-bit value for the simulator ADC adapter; unsupported curves are not implied.
std::optional<std::uint16_t> beta_thermistor_adc(BetaThermistorConfig config, double temperature_c);

// A synthetic first-order thermal system, not a physical safety model.
class ThermalModel {
public:
    static std::optional<ThermalModel> create(ThermalConfig config, double initial_c);
    bool advance(double duty, double seconds);
    double temperature_c() const { return temperature_c_; }

private:
    ThermalModel(ThermalConfig config, double initial_c) : config_(config), temperature_c_(initial_c) {}
    ThermalConfig config_;
    double temperature_c_;
};

// Integrate each output level from the preceding timestamp, then sample its ADC.
class ThermalFeedback {
public:
    static std::optional<ThermalFeedback> create(ThermalConfig thermal, BetaThermistorConfig sensor,
                                                  double initial_c, double start_seconds, bool output_on,
                                                  double sensor_lag_seconds = 0);
    std::optional<std::uint16_t> advance(double time_seconds, bool output_on);
    double temperature_c() const { return model_.temperature_c(); }
    double sensor_temperature_c() const { return sensor_temperature_c_; }

private:
    ThermalFeedback(ThermalModel model, ThermalConfig thermal, BetaThermistorConfig sensor,
                    double start_seconds, bool output_on, double sensor_lag_seconds)
        : model_(model), thermal_(thermal), sensor_(sensor), last_seconds_(start_seconds),
          output_on_(output_on), sensor_temperature_c_(model.temperature_c()),
          sensor_lag_seconds_(sensor_lag_seconds) {}
    ThermalModel model_;
    ThermalConfig thermal_;
    BetaThermistorConfig sensor_;
    double last_seconds_;
    bool output_on_;
    double sensor_temperature_c_;
    double sensor_lag_seconds_;
};

}
