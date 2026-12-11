#include "thermal_model.h"
#include <cassert>
#include <cmath>
#include <limits>

using smoothie::server::ThermalModel;
using smoothie::server::beta_thermistor_adc;

int main()
{
    auto heater = ThermalModel::create({20.0, 10.0, 100.0}, 20.0);
    assert(heater);
    assert(heater->advance(1.0, 10.0));
    assert(std::abs(heater->temperature_c() - 83.2120558829) < 0.00001);
    assert(heater->advance(0.0, 10.0));
    assert(std::abs(heater->temperature_c() - 43.2544157935) < 0.00001);
    const double before = heater->temperature_c();
    assert(!heater->advance(-0.01, 1.0));
    assert(!heater->advance(1.01, 1.0));
    assert(!heater->advance(0.5, -1.0));
    assert(!heater->advance(std::numeric_limits<double>::quiet_NaN(), 1.0));
    assert(heater->temperature_c() == before);
    assert(heater->advance(0.5, 0.0));
    assert(heater->temperature_c() == before);
    assert(!ThermalModel::create({20.0, 0.0, 100.0}, 20.0));
    assert(!ThermalModel::create({20.0, 10.0, -1.0}, 20.0));
    assert(!ThermalModel::create({20.0, 10.0, 100.0}, std::numeric_limits<double>::infinity()));
    const smoothie::server::BetaThermistorConfig thermistor{100000, 25, 4066, 0, 4700};
    assert(beta_thermistor_adc(thermistor, 25) == 3911);
    assert(beta_thermistor_adc(thermistor, 100) == 2369);
    assert(beta_thermistor_adc(thermistor, 200) == 494);
    assert(beta_thermistor_adc({100000, 25, 4066, 100000, 4700}, 25) == 3743);
    assert(!beta_thermistor_adc(thermistor, -273.15));
    assert(!beta_thermistor_adc({100000, 25, 0, 0, 4700}, 25));
    assert(!beta_thermistor_adc({100000, 25, 4066, -1, 4700}, 25));
    assert(!beta_thermistor_adc(thermistor, std::numeric_limits<double>::infinity()));
    auto feedback = smoothie::server::ThermalFeedback::create({25, 10, 100}, thermistor, 25, 0, false);
    assert(feedback);
    assert(feedback->advance(10, true) == 3911);
    auto heated_adc = feedback->advance(20, false);
    assert(heated_adc && *heated_adc < 3911);
    assert(std::abs(feedback->temperature_c() - 88.2120558829) < 0.00001);
    assert(!feedback->advance(19, true));
    assert(std::abs(feedback->temperature_c() - 88.2120558829) < 0.00001);
    assert(feedback->advance(30, false));
    assert(feedback->temperature_c() < 88.2120558829);
    auto second = smoothie::server::ThermalFeedback::create({25, 10, 100}, thermistor, 25, 0, false);
    assert(second);
    assert(second->advance(30, false) == 3911);
    assert(second->temperature_c() == 25);
    assert(!second->advance(std::numeric_limits<double>::infinity(), true));
    assert(second->temperature_c() == 25);
}
