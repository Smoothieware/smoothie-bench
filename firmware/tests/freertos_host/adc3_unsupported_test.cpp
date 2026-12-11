#include "Adc3.h"
#include <cmath>

int main()
{
    Adc3 *adc = Adc3::getInstance();
    float scale = 1.0F;
    if (adc->is_valid() || adc->allocate(0) || adc->from_string("ADC3_0", scale) != -1 ||
        !std::isinf(adc->read_temp()) || !std::isinf(adc->read_voltage(0))) return 1;
    Adc3::deinit();
    return 0;
}
