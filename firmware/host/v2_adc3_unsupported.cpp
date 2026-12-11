#include "Adc3.h"

#include <cstdio>
#include <limits>

// ADC3 measures board voltage and MCU temperature; it is separate from the
// simulator's thermistor feedback. Do not invent valid board measurements.
Adc3 *Adc3::instance = nullptr;

Adc3::Adc3()
{
    std::printf("WARNING: ADC3 board voltage and MCU temperature are unsupported in the host simulator\n");
}

Adc3::~Adc3() { instance = nullptr; }

int32_t Adc3::from_string(const char *, float&) { return -1; }
bool Adc3::allocate(int32_t) const { return false; }
float Adc3::read_temp() { return std::numeric_limits<float>::infinity(); }
float Adc3::read_voltage(int32_t) { return std::numeric_limits<float>::infinity(); }
