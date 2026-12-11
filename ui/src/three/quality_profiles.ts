/** The three measurable graphics presets for the simulation viewport. */
export interface QualityProfile {
    quality_id: 'low' | 'medium' | 'high';
    pixel_ratio_cap: number;
    is_antialiasing_enabled: boolean;
    is_shadow_enabled: boolean;
    target_pixels_per_cell: number;
    gpu_tile_budget_mb: number;
    trail_point_cap: number;
}

export const QUALITY_PROFILES: Record<QualityProfile['quality_id'], QualityProfile> = {
    low: { quality_id: 'low', pixel_ratio_cap: 1, is_antialiasing_enabled: false, is_shadow_enabled: false,
        target_pixels_per_cell: 3, gpu_tile_budget_mb: 192, trail_point_cap: 20_000 },
    medium: { quality_id: 'medium', pixel_ratio_cap: 1.5, is_antialiasing_enabled: true, is_shadow_enabled: false,
        target_pixels_per_cell: 2, gpu_tile_budget_mb: 384, trail_point_cap: 50_000 },
    high: { quality_id: 'high', pixel_ratio_cap: 2, is_antialiasing_enabled: true, is_shadow_enabled: true,
        target_pixels_per_cell: 1.5, gpu_tile_budget_mb: 512, trail_point_cap: 200_000 },
};

const WINDOW_MS = 3000;
const UPGRADE_INTERVAL_MS = 60_000;

/** Evaluates only visible animation windows and changes at most one preset at a time. */
export class AutomaticGraphicsQuality {
    private elapsed_ms = 0;
    private frames = 0;
    private last_decision_ms: number | null = null;
    private previous_frame_ms: number | null = null;

    /** A new level when the current quality should change. Use null when the view is out of sight. */
    public observe(now_ms: number | null, level: QualityProfile['quality_id']): QualityProfile['quality_id'] | null {
        const previous_ms = this.previous_frame_ms;
        this.previous_frame_ms = now_ms;
        if (now_ms === null || previous_ms === null || now_ms - previous_ms > 500) {
            this.elapsed_ms = 0;
            this.frames = 0;
            return null;
        }
        this.last_decision_ms ??= previous_ms;
        this.elapsed_ms += now_ms - previous_ms;
        this.frames += 1;
        if (this.elapsed_ms < WINDOW_MS) return null;
        const fps = this.frames * 1000 / this.elapsed_ms;
        this.elapsed_ms = 0;
        this.frames = 0;
        if (fps < 30 && level !== 'low') {
            this.last_decision_ms = now_ms;
            return level === 'high' ? 'medium' : 'low';
        }
        if (fps >= 55 && level !== 'high' && now_ms - this.last_decision_ms >= UPGRADE_INTERVAL_MS) {
            this.last_decision_ms = now_ms;
            return level === 'low' ? 'medium' : 'high';
        }
        return null;
    }
}
