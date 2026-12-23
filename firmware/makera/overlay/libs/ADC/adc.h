// Host stand-in for the burst-mode ADC driver: channels are sampled by the host clock.
#pragma once
#include "PinNames.h"
#include "makera_hw.h"

namespace mbed {
class ADC {
public:
    ADC(int sample_rate, int cclk_div);
    void setup(PinName pin, int state);
    void burst(int) {}
    void interrupt_state(PinName, int) {}
    void append(void (*handler)(int chan, uint32_t value));
    int _pin_to_channel(PinName pin);
};
}
