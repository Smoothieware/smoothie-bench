/**
 * Dynamic resolution, as games do it: while things move and frames come slower than the budget, the room is drawn
 * with fewer pixels (a lower pixel ratio, in steps), and once everything rests it is drawn sharp again. A still
 * picture is therefore always at full resolution; only motion on a slow machine is softened.
 */
export class ResolutionScaler {
    /** Smoothed time between animation frames while moving, in ms. */
    private average_ms = 1000 / 60;
    private last_change_ms = -Infinity;
    private last_moving_ms = -Infinity;
    private moving_scale: number;

    /**
     * @param full - the pixel ratio of a resting picture (device ratio, capped).
     * @param floor - the lowest pixel ratio used while moving.
     */
    public constructor(private full: number, private readonly floor = Math.min(1, full)) {
        this.moving_scale = full;
    }

    /** Changes the full ratio (the window moved to another screen). */
    public set_full(full: number): void { this.full = full; this.moving_scale = Math.min(this.moving_scale, full); }

    /**
     * Reports one animation frame and returns the pixel ratio to draw it with.
     * @param interval_ms - time since the previous animation frame.
     * @param is_moving - whether something moves (camera, machine, animation) in this frame.
     * @param now_ms - current time.
     */
    public step(interval_ms: number, is_moving: boolean, now_ms: number): number {
        if (!is_moving) return now_ms - this.last_moving_ms < REST_MS ? this.moving_scale : this.full;
        this.last_moving_ms = now_ms;
        // Long gaps (a hidden tab, the first frame of a glide) say nothing about drawing cost.
        if (interval_ms > 0 && interval_ms < 200) this.average_ms += (interval_ms - this.average_ms) * SMOOTHING;
        const since = now_ms - this.last_change_ms;
        if (since >= COOLDOWN_MS && this.average_ms > SLOW_MS && this.moving_scale > this.floor) this.change(Math.max(this.floor, this.moving_scale - STEP), now_ms);
        else if (since >= RAISE_COOLDOWN_MS && this.average_ms < FAST_MS && this.moving_scale < this.full) this.change(Math.min(this.full, this.moving_scale + STEP), now_ms);
        return this.moving_scale;
    }

    /** Applies a new moving scale and starts the cooldown. */
    private change(scale: number, now_ms: number): void {
        this.moving_scale = scale;
        this.last_change_ms = now_ms;
    }
}

/** Frames slower than this (under ~45 per second) lower the resolution while moving. */
const SLOW_MS = 22;
/** Frames at the screen's pace (a 60 Hz screen gives 16.7 ms) raise it again, slowly. */
const FAST_MS = 18;
const STEP = 0.25;
const SMOOTHING = 0.15;
/** At most one change this often, so the picture does not pump. */
const COOLDOWN_MS = 500;
/** Raising waits longer than lowering, so a ratio that is just too high does not go up and down. */
const RAISE_COOLDOWN_MS = 2000;
/** After the last moving frame, the picture stays at the moving scale this long before going sharp (a pause in a drag is not a rest). */
const REST_MS = 250;
