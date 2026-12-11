#include "Adc.h"
#include "sim_runtime.h"

SimState SIM;

int main()
{
    if (Adc::allocated_count() != 0 || Adc::post_config_setup() || Adc::start()) return 1;
    {
        Adc first("ADC1_0"), duplicate("ADC1_0"), second("ADC1_1");
        if (!first.is_valid() || duplicate.is_valid() || !second.is_valid()) return 2;
        if (Adc::allocated_count() != 2 || !Adc::post_config_setup() || !Adc::start()) return 3;
        if (Adc::external_channel_index("ADC1_0") != 0 || Adc::external_channel_index("ADC1_2") != -1) return 7;
        if (!Adc::set_external_value("ADC1_0", 2048) || first.read() != 2048u * 65535u / 4095u) return 4;
        if (Adc::set_external_value("ADC1_2", 2048) || Adc::set_external_value("ADC1_0", 4096)) return 5;
    }
    return Adc::allocated_count() == 0 && !Adc::post_config_setup() ? 0 : 6;
}
