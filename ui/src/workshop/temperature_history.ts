// Ours
import type { StatusReport } from './status_report';

/** One reading of one controller. */
export interface HeatSample {
    /** Seconds since the first sample of this link. */
    at_s: number;
    /** Measured, °C. */
    current_c: number;
    /** Target, °C. */
    target_c: number;
}

/** Readings per controller, in time order. */
export type HeatHistory = Record<string, HeatSample[]>;

/** Samples kept per controller (two a second for two minutes). */
export const HISTORY_LIMIT = 240;

/** A copy of the history with the controllers of a status reply added. */
export function with_report(history: HeatHistory, report: StatusReport, at_s: number): HeatHistory {
    const next: HeatHistory = { ...history };
    for (const heat of report.temperatures) {
        next[heat.name] = [...(next[heat.name] ?? []), { at_s, current_c: heat.current_c, target_c: heat.target_c }].slice(-HISTORY_LIMIT);
    }
    return next;
}

/** Targets that suit a material: the hot end and the bed, °C. */
export interface MaterialPreset { name: string; hotend_c: number; bed_c: number }

/** Common starting points; the player may still type any value. */
export const MATERIAL_PRESETS: readonly MaterialPreset[] = [
    { name: 'PLA', hotend_c: 200, bed_c: 60 },
    { name: 'PETG', hotend_c: 235, bed_c: 80 },
    { name: 'ABS', hotend_c: 245, bed_c: 100 },
    { name: 'Cool down', hotend_c: 0, bed_c: 0 },
];
