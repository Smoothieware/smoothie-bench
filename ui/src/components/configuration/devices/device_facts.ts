// Ours
import type { SpindleCurveSettings } from './spindle_curve';

/** A member of an object value, or undefined. */
function member(value: unknown, key: string): unknown {
    return typeof value === 'object' && value !== null ? (value as Record<string, unknown>)[key] : undefined;
}

/** A number member, or 0. */
function number_of(value: unknown, key: string): number {
    const found = member(value, key);
    return typeof found === 'number' ? found : 0;
}

/** The speed curve settings of a PWM-driven spindle; null for another speed source. */
export function spindle_curve_settings(device: Record<string, unknown>): SpindleCurveSettings | null {
    const pwm = member(device.speed_source, 'pwm');
    if (pwm === undefined) return null;
    return {
        rpm_at_full_duty: number_of(pwm, 'rpm_at_full_duty'), min_duty: number_of(pwm, 'min_duty'),
        min_rpm: number_of(device, 'min_rpm'), max_rpm: number_of(device, 'max_rpm'),
    };
}

/** The `[pwm1]`/`[pwm2]` section that sets a PWM laser's frequency (pin `PWMt_c`); null for another pin or source. */
export function laser_pwm_setting(device: Record<string, unknown>): { section: string; expected: number | null } | null {
    const pwm = member(device.power_source, 'pwm');
    const pin = member(pwm, 'pin');
    const timer = typeof pin === 'string' ? /^PWM([12])_/.exec(pin)?.[1] : undefined;
    if (timer === undefined) return null;
    const hint = member(pwm, 'frequency_hz_hint');
    return { section: `pwm${timer}`, expected: typeof hint === 'number' ? hint : null };
}
