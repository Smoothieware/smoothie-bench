/** Longest simulated gap between two samples that still counts as continuous; a larger one is a discontinuity. */
export const MAX_CONTINUOUS_GAP_US = 2_000_000;
/** Display extrapolation never runs further than this beyond the newest sample (wall seconds). */
export const MAX_EXTRAPOLATION_S = 0.25;

const TWO_PI = Math.PI * 2;

/**
 * Phase of one rotating part, driven by the speed the simulation reports.
 *
 * The authoritative phase advances once per accepted sample by the mean of consecutive speeds over the simulated
 * time between them. The displayed phase adds a bounded extrapolation at the newest speed that is recomputed from the
 * authoritative phase every frame and never stored, so the frame rate cannot change where the rotor ends up.
 */
export class RotorPhase {
    private phase_rad = 0;
    private rpm = 0;
    private last_sim_us: number | null = null;

    /** Signed speed of the newest accepted sample, rpm (positive is the model's declared forward direction). */
    public get speed_rpm(): number { return this.rpm; }

    /** The authoritative phase in [0, 2π). */
    public get authoritative_rad(): number { return this.phase_rad; }

    /** Folds in one sample. Negative or discontinuous time resets the baseline without advancing. */
    public observe(signed_rpm: number, sim_time_us: number): void {
        const previous = this.last_sim_us;
        this.last_sim_us = sim_time_us;
        if (!Number.isFinite(signed_rpm)) return;
        if (previous !== null) {
            const gap_us = sim_time_us - previous;
            if (gap_us > 0 && gap_us <= MAX_CONTINUOUS_GAP_US) {
                const mean_rpm = (this.rpm + signed_rpm) / 2;
                this.phase_rad = wrap(this.phase_rad + mean_rpm * TWO_PI / 60 * (gap_us / 1e6));
            }
        }
        this.rpm = signed_rpm;
    }

    /** Phase to draw now, `wall_s_since_sample` after the newest sample; frozen when paused. */
    public displayed_rad(wall_s_since_sample: number, is_paused: boolean): number {
        if (is_paused) return this.phase_rad;
        const ahead = Math.min(Math.max(wall_s_since_sample, 0), MAX_EXTRAPOLATION_S);
        return wrap(this.phase_rad + this.rpm * TWO_PI / 60 * ahead);
    }

    /** Forget the baseline, for example after a generation change; the angle stays. */
    public reset_baseline(): void {
        this.last_sim_us = null;
        this.rpm = 0;
    }
}

/** Fraction of full strength of the translucent rim: 0 at rest, 1 from `full_rpm`, to avoid aliasing implying reverse. */
export function rim_strength(rpm: number, full_rpm = 3000): number {
    return Math.min(1, Math.abs(rpm) / full_rpm);
}

/** Wraps an angle to [0, 2π). */
export function wrap(angle: number): number {
    const wrapped = angle % TWO_PI;
    return wrapped < 0 ? wrapped + TWO_PI : wrapped;
}

/** Sign of rotation given a clockwise flag and the model's viewing convention (+1 when clockwise is positive about its axis). */
export function direction_sign(is_clockwise: boolean, clockwise_sign = -1): number {
    return is_clockwise ? clockwise_sign : -clockwise_sign;
}
