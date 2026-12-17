import { describe, expect, it } from 'vitest';

import { RotorPhase, direction_sign, rim_strength, wrap } from '../workshop/rotor_phase';

describe('rotor phase', () => {
    it('integrates 600 to 1200 rpm over 50 ms as 0.75 revolutions', () => {
        const rotor = new RotorPhase();
        rotor.observe(600, 0);
        rotor.observe(600, 1);
        rotor.observe(1200, 1 + 50_000);
        // 1 µs at 600 rpm is negligible; the 50 ms step advances (600+1200)/2 rpm = 15 rev/s -> 0.75 rev.
        expect(rotor.authoritative_rad / (2 * Math.PI)).toBeCloseTo(0.75, 3);
        expect(rotor.authoritative_rad * 180 / Math.PI).toBeCloseTo(270, 1);
    });
    it('reaches the same endpoint at any frame rate and never stores the display extrapolation', () => {
        const rotor = new RotorPhase();
        rotor.observe(600, 0);
        rotor.observe(600, 100_000);
        const before = rotor.authoritative_rad;
        for (const frame of [1 / 30, 1 / 60, 1 / 144]) rotor.displayed_rad(frame, false);
        expect(rotor.authoritative_rad).toBe(before);
        expect(rotor.displayed_rad(0.1, false)).toBeCloseTo(wrap(before + 600 * 2 * Math.PI / 60 * 0.1), 9);
    });
    it('freezes while paused, caps extrapolation and coasts without an on edge', () => {
        const rotor = new RotorPhase();
        rotor.observe(420, 0);
        rotor.observe(420, 10_000);
        expect(rotor.displayed_rad(5, true)).toBe(rotor.authoritative_rad);
        expect(rotor.displayed_rad(5, false)).toBeCloseTo(rotor.displayed_rad(0.25, false), 9);
    });
    it('discards negative and discontinuous time', () => {
        const rotor = new RotorPhase();
        rotor.observe(600, 1_000_000);
        rotor.observe(600, 1_500_000);
        const phase = rotor.authoritative_rad;
        rotor.observe(600, 400_000);
        expect(rotor.authoritative_rad).toBe(phase);
        rotor.observe(600, 400_000 + 10_000_000);
        expect(rotor.authoritative_rad).toBe(phase);
    });
    it('runs 0, 600, 1200, 600, 0 rpm and reverse direction', () => {
        const rotor = new RotorPhase();
        const sequence = [0, 600, 1200, 600, 0];
        sequence.forEach((rpm, index) => rotor.observe(rpm, index * 100_000));
        // Mean speeds 300, 900, 900, 300 rpm for 0.1 s each: 0.5+1.5+1.5+0.5 = 4 revolutions.
        expect(rotor.authoritative_rad / (2 * Math.PI)).toBeCloseTo(0, 6);
        const reverse = new RotorPhase();
        reverse.observe(-600, 0);
        reverse.observe(-600, 25_000);
        expect(reverse.authoritative_rad).toBeCloseTo(wrap(-600 * 2 * Math.PI / 60 * 0.025), 9);
        expect(direction_sign(true)).toBe(-direction_sign(false));
    });
    it('fades the rim to zero at rest', () => {
        expect(rim_strength(0)).toBe(0);
        expect(rim_strength(-6000)).toBe(1);
    });
});
