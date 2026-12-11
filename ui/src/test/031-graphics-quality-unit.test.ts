// External
import { describe, expect, it } from 'vitest';

// Ours
import { capped_pixel_ratio } from '../three/MachineScene';
import { AutomaticGraphicsQuality, QUALITY_PROFILES } from '../three/quality_profiles';

describe('simulation graphics presets', () => {
    it('sets dense-screen, antialiasing and shadow limits independently of stock policy', () => {
        expect(Object.values(QUALITY_PROFILES).map(profile => [
            capped_pixel_ratio(3, profile.pixel_ratio_cap), profile.is_antialiasing_enabled, profile.is_shadow_enabled,
            profile.target_pixels_per_cell, profile.gpu_tile_budget_mb, profile.trail_point_cap,
        ])).toEqual([
            [1, false, false, 3, 192, 20_000],
            [1.5, true, false, 2, 384, 50_000],
            [2, true, true, 1.5, 512, 200_000],
        ]);
        expect(capped_pixel_ratio(1, QUALITY_PROFILES.high.pixel_ratio_cap)).toBe(1);
    });

    it('downgrades after sustained slow frames and waits a minute before increasing', () => {
        const quality = new AutomaticGraphicsQuality();
        expect(quality.observe(0, 'high')).toBeNull();
        for (let ms = 50; ms < 3000; ms += 50) expect(quality.observe(ms, 'high')).toBeNull();
        expect(quality.observe(3000, 'high')).toBe('medium');
        for (let ms = 3015; ms < 63_000; ms += 15) expect(quality.observe(ms, 'medium')).toBeNull();
        expect(quality.observe(63_000, 'medium')).toBe('high');
    });

    it('discards an incomplete performance window when the viewport goes out of sight', () => {
        const quality = new AutomaticGraphicsQuality();
        for (let ms = 0; ms <= 2500; ms += 50) expect(quality.observe(ms, 'high')).toBeNull();
        expect(quality.observe(null, 'high')).toBeNull();
        for (let ms = 81_000; ms < 84_000; ms += 50) expect(quality.observe(ms, 'high')).toBeNull();
        expect(quality.observe(84_000, 'high')).toBe('medium');
    });
});
