// External
import { describe, expect, it } from 'vitest';

// Ours
import { laser_pwm_setting, spindle_curve_settings } from '../components/configuration/devices/device_facts';
import { curve_points, rpm_for_duty } from '../components/configuration/devices/spindle_curve';

const settings = { rpm_at_full_duty: 24000, min_duty: 0.1, min_rpm: 6000, max_rpm: 20000 };

describe('spindle speed curve', () => {
    it('follows the simulator: stopped below the smallest duty, then clamped', () => {
        expect(rpm_for_duty(settings, 0.05)).toBe(0);
        expect(rpm_for_duty(settings, 0.1)).toBe(6000);
        expect(rpm_for_duty(settings, 0.5)).toBe(12000);
        expect(rpm_for_duty(settings, 1)).toBe(20000);
        expect(rpm_for_duty({ ...settings, max_rpm: 0 }, 1)).toBe(24000);
    });

    it('draws from the lower left to the top right', () => {
        const curve = curve_points(settings, 100, 50);
        expect(curve.top_rpm).toBe(20000);
        expect(curve.points.startsWith('0.0,50.0 ')).toBe(true);
        expect(curve.points.endsWith('100.0,0.0')).toBe(true);
    });

    it('exists only for a PWM speed source', () => {
        expect(spindle_curve_settings({ speed_source: { fixed: { rpm: 1 } } })).toBeNull();
        expect(spindle_curve_settings({ speed_source: { pwm: { rpm_at_full_duty: 1000, min_duty: 0 } }, min_rpm: 0, max_rpm: 900 }))
            .toEqual({ rpm_at_full_duty: 1000, min_duty: 0, min_rpm: 0, max_rpm: 900 });
    });
});

describe('laser PWM frequency setting', () => {
    it('is the section of the timer in the pin name', () => {
        expect(laser_pwm_setting({ power_source: { pwm: { pin: 'PWM2_1', frequency_hz_hint: null } } })).toEqual({ section: 'pwm2', expected: null });
        expect(laser_pwm_setting({ power_source: { pwm: { pin: 'PWM1_3', frequency_hz_hint: 5000 } } })).toEqual({ section: 'pwm1', expected: 5000 });
        expect(laser_pwm_setting({ power_source: { pwm: { pin: 'PE0' } } })).toBeNull();
    });
});
