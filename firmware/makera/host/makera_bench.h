#pragma once

class Pin;
#include <cstdint>

namespace mk {
// Reads --bench-fd, --bench-pace, --bench-generation values.
void bench_configure(int descriptor, bool paced, uint32_t generation);
// Declares the axes and temperature channels; call after the firmware's init().
void bench_start(const char* build_id);
void pin_configured(int index, bool pulled_up);
int pin_index(const Pin& pin);
}
