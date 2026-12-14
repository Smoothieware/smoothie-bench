// Ours
import type { FocusLevel } from '../../workshop/tuning';

/** What a wheel turn over the room does when nothing is in the hand. */
export type WheelIntent = { kind: 'zoom'; min: number; max: number } | { kind: 'level'; level: 'row' | 'overview' } | { kind: 'none' };

/** Zooms the view in a machine or parcel close-up; otherwise zooms between the standard framing and closer, and from the overview out to the row. */
export function wheel_intent(delta: number, level: FocusLevel, has_close_view: boolean, zoom: number): WheelIntent {
    if (has_close_view) return { kind: 'zoom', min: 0.5, max: 1.4 };
    if (level === 'overview' && delta > 0 && zoom >= 1) return { kind: 'level', level: 'row' };
    if (level === 'row') return delta < 0 ? { kind: 'level', level: 'overview' } : { kind: 'none' };
    // Zoom in and, up to the standard framing, back out (the overview keeps its wheel-out for the row).
    return { kind: 'zoom', min: 0.4, max: 1 };
}
