/** The settings the commanded speed depends on. */
export interface SpindleCurveSettings {
    rpm_at_full_duty: number;
    min_duty: number;
    min_rpm: number;
    max_rpm: number;
}

/** Commanded speed for a PWM duty, as the simulator's spindle computes it (`rpm_for_duty`). */
export function rpm_for_duty(settings: SpindleCurveSettings, duty: number): number {
    if (duty <= 0 || duty < settings.min_duty) return 0;
    const max = settings.max_rpm > 0 ? settings.max_rpm : settings.rpm_at_full_duty;
    return Math.min(max, Math.max(Math.min(settings.min_rpm, max), duty * settings.rpm_at_full_duty));
}

/** SVG points of the curve in a box of `width` by `height`, and the speed at its top. */
export function curve_points(settings: SpindleCurveSettings, width: number, height: number): { points: string; top_rpm: number } {
    const steps = 100;
    const speeds = Array.from({ length: steps + 1 }, (_, index) => rpm_for_duty(settings, index / steps));
    const top_rpm = Math.max(1, ...speeds);
    const points = speeds.map((rpm, index) => `${(index / steps * width).toFixed(1)},${(height - rpm / top_rpm * height).toFixed(1)}`);
    return { points: points.join(' '), top_rpm };
}
