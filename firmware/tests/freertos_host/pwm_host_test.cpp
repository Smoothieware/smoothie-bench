#include "Pwm.h"

int main()
{
    if (!Pwm::post_config_setup() || !Pwm::setup(0, 10000)) return 1;
    Pwm channel("PWM1_1");
    if (!channel.is_valid()) return 2;
    channel.set(0.25f);
    return Pwm::post_config_setup() && channel.get() == 0.25f ? 0 : 3;
}
