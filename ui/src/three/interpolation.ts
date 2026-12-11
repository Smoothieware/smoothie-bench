// Ours
import type { JointDefinition } from '@shared-types/generated';
import { blend_joint_value } from './kinematics';

/** Above this playback speed the view shows the latest snapshot without interpolation (spec 07). */
export const MAX_INTERPOLATED_SPEED = 10;

/** One received sample. */
interface Sample {
    /** Joint values in definition order. */
    values: readonly number[];
    /** Simulated time of the snapshot. */
    sim_time_us: number;
    /** When the UI received it (ms, `performance.now()` clock). */
    received_ms: number;
}

/**
 * Smooths joint values between snapshots for the render loop: the view runs one snapshot interval behind
 * the latest snapshot and blends linearly from the previous to the latest one over that interval
 * (revolute joints along the shortest arc). It snaps to the latest snapshot when simulated time went
 * backwards (reset), when the joint count changed, or when playback is faster than 10x.
 */
export class JointInterpolator {
    private kinds: JointDefinition['kind'][] = [];
    private previous: Sample | null = null;
    private latest: Sample | null = null;
    private speed = 1;

    /** Sets the joint kinds (definition order); clears the history. */
    public set_joints(kinds: readonly JointDefinition['kind'][]): void {
        this.kinds = [...kinds];
        this.previous = null;
        this.latest = null;
    }

    /** Sets the playback speed. */
    public set_speed(speed: number): void {
        this.speed = Number.isFinite(speed) && speed > 0 ? speed : 1;
    }

    /** Records a received snapshot. */
    public push(values: readonly number[], sim_time_us: number, received_ms: number): void {
        const sample: Sample = { values: [...values], sim_time_us, received_ms };
        const latest = this.latest;
        const is_discontinuous = latest === null || sim_time_us < latest.sim_time_us
            || values.length !== latest.values.length;
        this.previous = is_discontinuous ? null : latest;
        this.latest = sample;
    }

    /** Joint values to draw at `now_ms`; empty before the first snapshot. */
    public sample(now_ms: number, target: number[] = []): number[] {
        const latest = this.latest;
        const previous = this.previous;
        target.length = latest?.values.length ?? 0;
        if (latest === null) {
            return target;
        }
        const interval = previous === null ? 0 : latest.received_ms - previous.received_ms;
        if (previous === null || interval <= 0 || this.speed > MAX_INTERPOLATED_SPEED) {
            for (const [index, value] of latest.values.entries()) target[index] = value;
            return target;
        }
        const t = Math.min(1, Math.max(0, (now_ms - latest.received_ms) / interval));
        for (const [index, to] of latest.values.entries()) {
            const from = previous.values[index] ?? to;
            target[index] = blend_joint_value(this.kinds[index] ?? 'prismatic', from, to, t);
        }
        return target;
    }
}
