#include <smoothie/models/thermal_model.h>
#include <cmath>
#include <limits>

namespace smoothie::models {

std::optional<std::uint16_t> beta_thermistor_adc(BetaThermistorConfig config, double temperature_c)
{
    if (!std::isfinite(temperature_c) || temperature_c <= -273.15 ||
        !std::isfinite(config.reference_c) || config.reference_c <= -273.15 ||
        !std::isfinite(config.reference_ohms) || config.reference_ohms <= 0 ||
        !std::isfinite(config.beta_kelvin) || config.beta_kelvin <= 0 ||
        !std::isfinite(config.parallel_ohms) || config.parallel_ohms < 0 ||
        !std::isfinite(config.pullup_ohms) || config.pullup_ohms <= 0) return std::nullopt;
    long double log_r = std::log(static_cast<long double>(config.reference_ohms)) +
        static_cast<long double>(config.beta_kelvin) *
        (1.0L / (static_cast<long double>(temperature_c) + 273.15L) -
         1.0L / (static_cast<long double>(config.reference_c) + 273.15L));
    if (config.parallel_ohms > 0) {
        const long double log_parallel = std::log(static_cast<long double>(config.parallel_ohms));
        const long double difference = log_r - log_parallel;
        log_r = difference > 0 ? log_parallel - std::log1p(std::exp(-difference))
                               : log_r - std::log1p(std::exp(difference));
    }
    const long double ratio = log_r - std::log(static_cast<long double>(config.pullup_ohms));
    const long double voltage = ratio >= 0 ? 1 / (1 + std::exp(-ratio))
                                          : std::exp(ratio) / (1 + std::exp(ratio));
    return static_cast<std::uint16_t>(std::lround(voltage * 4095));
}

std::optional<ThermalModel> ThermalModel::create(ThermalConfig config, double initial_c)
{
    if (!std::isfinite(config.ambient_c) || !std::isfinite(config.time_constant_seconds) ||
        !std::isfinite(config.full_power_rise_c) || !std::isfinite(initial_c) ||
        config.time_constant_seconds <= 0 || config.full_power_rise_c < 0) return std::nullopt;
    return ThermalModel(config, initial_c);
}

bool ThermalModel::advance(double duty, double seconds)
{
    if (!std::isfinite(duty) || duty < 0 || duty > 1 || !std::isfinite(seconds) || seconds < 0) return false;
    const long double target = static_cast<long double>(config_.ambient_c) +
                               static_cast<long double>(config_.full_power_rise_c) * duty;
    const long double fraction = -std::expm1(-static_cast<long double>(seconds) / config_.time_constant_seconds);
    const long double next = static_cast<long double>(temperature_c_) * (1 - fraction) + target * fraction;
    if (!std::isfinite(next) || std::abs(next) > std::numeric_limits<double>::max()) return false;
    temperature_c_ = static_cast<double>(next);
    return true;
}

std::optional<ThermalFeedback> ThermalFeedback::create(ThermalConfig thermal, BetaThermistorConfig sensor,
                                                       double initial_c, double start_seconds, bool output_on,
                                                       double sensor_lag_seconds)
{
    auto model = ThermalModel::create(thermal, initial_c);
    if (!model || !std::isfinite(start_seconds) || !std::isfinite(sensor_lag_seconds) ||
        sensor_lag_seconds < 0 || !beta_thermistor_adc(sensor, initial_c)) return std::nullopt;
    return ThermalFeedback(*model, thermal, sensor, start_seconds, output_on, sensor_lag_seconds);
}

std::optional<std::uint16_t> ThermalFeedback::advance(double time_seconds, bool output_on)
{
    if (!std::isfinite(time_seconds) || time_seconds < last_seconds_) return std::nullopt;
    ThermalModel next = model_;
    if (!next.advance(output_on_ ? 1.0 : 0.0, time_seconds - last_seconds_)) return std::nullopt;
    long double sensor_temperature = next.temperature_c();
    if (sensor_lag_seconds_ > 0) {
        // Exact cascade of body and sensor first-order responses. expm1 avoids
        // cancellation when the time constants nearly coincide.
        const long double elapsed = static_cast<long double>(time_seconds) - last_seconds_;
        const long double body_tau = thermal_.time_constant_seconds;
        const long double sensor_tau = sensor_lag_seconds_;
        const long double body_decay = std::exp(-elapsed / body_tau);
        const long double sensor_decay = std::exp(-elapsed / sensor_tau);
        long double coupling;
        if (body_tau == sensor_tau) {
            coupling = (elapsed / body_tau) * body_decay;
        } else if (body_tau > sensor_tau) {
            coupling = body_tau / (body_tau - sensor_tau) * body_decay *
                -std::expm1(-elapsed * ((body_tau - sensor_tau) / sensor_tau / body_tau));
        } else {
            coupling = body_tau / (sensor_tau - body_tau) * sensor_decay *
                -std::expm1(-elapsed * ((sensor_tau - body_tau) / body_tau / sensor_tau));
        }
        const long double target = static_cast<long double>(thermal_.ambient_c) +
            (output_on_ ? static_cast<long double>(thermal_.full_power_rise_c) : 0);
        sensor_temperature = target + (sensor_temperature_c_ - target) * sensor_decay +
            (model_.temperature_c() - target) * coupling;
    }
    if (!std::isfinite(sensor_temperature) ||
        std::abs(sensor_temperature) > std::numeric_limits<double>::max()) return std::nullopt;
    auto sample = beta_thermistor_adc(sensor_, static_cast<double>(sensor_temperature));
    if (!sample) return std::nullopt;
    model_ = next;
    sensor_temperature_c_ = static_cast<double>(sensor_temperature);
    last_seconds_ = time_seconds;
    output_on_ = output_on;
    return sample;
}

}
