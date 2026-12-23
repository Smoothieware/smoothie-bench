// The machine-side hardware the firmware talks to.
#include "makera_host.h"

#include <string>

#include "Kernel.h"
#include "Config.h"
#include "ConfigValue.h"
#include "Pin.h"
#include "checksumm.h"
#include "makera_bench.h"

namespace mk {
// Room temperature on a 100 kOhm thermistor with a 4.7 kOhm pull-up.
uint16_t adc_sample(int) { return 3911; }
void periph_pin_written(int, bool) {}

namespace {
// The spindle motor and its tachometer: speed follows the PWM duty with a short lag, and the feedback pin
// pulses as the motor turns, so the firmware's speed controller closes its loop. Synthetic.
struct Tachometer {
    int pwm{-1}, feedback{-1};
    bool inverted{false};
    double full_rpm{0}, per_motor_rev{0}, ratio{1}, rpm{0}, pulses{0};
} tachometer;

int configured_pin(uint16_t key, bool* inverted = nullptr)
{
    Pin pin;
    pin.from_string(THEKERNEL->config->value(CHECKSUM("spindle"), key)->as_string("nc"));
    if (inverted) *inverted = pin.is_inverting();
    return pin.connected() ? pin_index(pin) : -1;
}
}

void periph_tick()
{
    auto& t = tachometer;
    if (t.pwm < 0 || t.feedback < 0) return;
    const double duty = t.inverted ? 1.0 - pwm_duty(t.pwm) : pwm_duty(t.pwm);
    t.rpm += (duty * t.full_rpm - t.rpm) * (1.0 / 300.0); // 1 ms step, 0.3 s time constant
    if (t.rpm < 60.0) return;
    t.pulses += t.rpm / t.ratio / 60000.0 * t.per_motor_rev;
    for (; t.pulses >= 1.0; t.pulses -= 1.0) {
        drive_input(t.feedback, true);
        drive_input(t.feedback, false);
    }
}
// Rests every safety input of the loaded configuration: nothing pressed, no
// alarm, cover closed. The bench overrides the ones its machine model owns.
void periph_start()
{
    struct Input { uint16_t key; const char* fallback; bool active; };
    const Input inputs[] = {
        {CHECKSUM("e_stop_pin"), "0.26!^", false},
        {CHECKSUM("main_button_pin"), "1.16^", false},
        {CHECKSUM("alpha_motor_alarm_pin"), "nc", false},
        {CHECKSUM("beta_motor_alarm_pin"), "nc", false},
        {CHECKSUM("gamma_motor_alarm_pin"), "nc", false},
        {CHECKSUM("cover_endstop"), "1.9^", true},
        {CHECKSUM("cover_endstop2"), "nc", true},
    };
    THEKERNEL->config->config_cache_load();
    for (const auto& input : inputs) {
        Pin pin;
        pin.from_string(THEKERNEL->config->value(input.key)->as_string(input.fallback));
        if (pin.connected()) drive_input(pin_index(pin), input.active != pin.is_inverting());
    }
    Pin spindle_alarm;
    spindle_alarm.from_string(THEKERNEL->config->value(CHECKSUM("spindle"), CHECKSUM("alarm_pin"))->as_string("nc"));
    if (spindle_alarm.connected()) drive_input(pin_index(spindle_alarm), spindle_alarm.is_inverting());
    tachometer.pwm = configured_pin(CHECKSUM("pwm_pin"), &tachometer.inverted);
    tachometer.feedback = configured_pin(CHECKSUM("feedback_pin"));
    tachometer.per_motor_rev = THEKERNEL->config->value(CHECKSUM("spindle"), CHECKSUM("pulses_per_rev"))->as_number(1.0f);
    tachometer.ratio = THEKERNEL->config->value(CHECKSUM("spindle"), CHECKSUM("acc_ratio"))->as_number(1.0f);
    // A tenth above the rated speed at full duty, so the controller has headroom.
    const double rated = THEKERNEL->config->value(CHECKSUM("spindle"), CHECKSUM("max_rpm"))
                             ->as_number(THEKERNEL->factory_set->MachineModel == CARVERA ? 15000.0f : 13000.0f);
    tachometer.full_rpm = 1.1 * rated;
    THEKERNEL->config->config_cache_clear();
}
void serial_sent(int port, uint8_t byte) { if (port == Console) net_send(byte); }
}
