// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import type { FlowCause, FlowStatus, PinRequest, ResolutionMode, ResolutionStats } from '@shared-types/generated';
import type { ResolutionService } from '../services/ResolutionService';
import type { ServiceError } from '../services/result';
import { read_preference, write_preference } from '../services/local_preferences';
import { use_machine_store } from './machine';

/** Shared empty list so a missing pins field does not yield a fresh array on every stats update. */
const NO_PINS: never[] = [];

/** Quality presets: screen pixels per ray spacing (spec 12 section 12.6). */
export const QUALITY_PRESETS = { draft: 3, balanced: 1.5, sharp: 0.75 } as const;
/** A quality preset name. */
export type QualityPreset = keyof typeof QUALITY_PRESETS;
/** Delay before a slider value is sent, ms (ui-design.md auto-save rule). */
export const SLIDER_SAVE_DELAY_MS = 600;

/** UI-only resolution preferences (kept in `localStorage`). */
export interface ResolutionPreferences {
    /** Tint cells by level. */
    show_resolution_map: boolean;
}

/** Serializes the preferences, listing every field explicitly. */
export function serialize_preferences(value: ResolutionPreferences): ResolutionPreferences {
    return { show_resolution_map: value.show_resolution_map };
}

/** Guard of stored preferences. */
export function is_resolution_preferences(value: unknown): value is ResolutionPreferences {
    return typeof value === 'object' && value !== null && typeof (value as Record<string, unknown>).show_resolution_map === 'boolean';
}

const PREFERENCES_KEY = 'resolution.preferences';

/** The quality preset closest to a `target_pixels_per_cell` value. */
export function quality_of(target_pixels_per_cell: number): QualityPreset {
    let best: QualityPreset = 'balanced';
    let distance = Infinity;
    for (const [name, value] of Object.entries(QUALITY_PRESETS) as [QualityPreset, number][]) {
        const d = Math.abs(Math.log(value / target_pixels_per_cell));
        if (d < distance) {
            best = name;
            distance = d;
        }
    }
    return best;
}

/** Plain-language text of a flow cause (spec 12 section 12.11). */
export const FLOW_CAUSE_TEXT: Record<FlowCause, string> = {
    queue_high_water: 'The board sends records faster than the bench can process them.',
    simulation_lag: 'The simulation is behind the board.',
    memory_budget: 'The workpiece needs more memory than the budget allows.',
    refinement_backlog: 'Detail around the tool is not ready yet.',
    probe_pending: 'Waiting for an exact probe contact.',
    user_pause: 'Paused by you.',
    simulator_recovering: 'The simulator is restarting; the board is frozen at its last grant and will continue.',
    compatibility_blocked: 'The machine definition and the board configuration do not match.',
};

/** Button text of each suggestion code (spec 12 section 12.11). */
export const SUGGESTION_TEXT: Record<string, string> = {
    switch_to_optimized: 'Switch to Optimized',
    coarser_pitch: 'Use a coarser pitch',
    coarsen_workpiece: 'Use a coarser pitch',
    lower_playback_speed: 'Lower playback speed',
    reduce_cameras: 'Close render cameras',
    close_cameras: 'Close render cameras',
    raise_memory_budget: 'Raise memory budget',
    probe_pacing_lookahead: 'Wait for probe detail',
    lower_probe_feed: 'Lower the probe feed',
    resume: 'Resume',
    resume_now: 'Resume now',
    fix_compatibility: 'Open the compatibility report',
};

/**
 * Adaptive resolution and flow control as the UI sees them (plan 12 AR-21): statistics and flow state come from
 * the session snapshots (derived with `computed`), changes go through `ResolutionService`. Slider changes are sent
 * 600 ms after the last move; toggles at once.
 */
export const use_resolution_store = defineStore('resolution', () => {
    const machine_store = use_machine_store();
    const service = shallowRef<ResolutionService | null>(null);
    const session_id = ref<string | null>(null);
    const saving = ref(false);
    const last_error = shallowRef<ServiceError | null>(null);
    const stored = read_preference(PREFERENCES_KEY, is_resolution_preferences);
    const show_resolution_map = ref(stored?.show_resolution_map ?? false);
    let slider_timer: ReturnType<typeof setTimeout> | null = null;

    const stats = computed<ResolutionStats | null>(() => machine_store.snapshot?.resolution ?? null);
    const flow = computed<FlowStatus | null>(() => machine_store.snapshot?.flow ?? stats.value?.flow ?? null);
    const flow_state = computed(() => flow.value?.flow.state ?? 'running');
    const flow_cause = computed<FlowCause | null>(() => flow.value?.flow.primary ?? null);
    const mode = computed<ResolutionMode>(() => stats.value?.policy.mode ?? 'optimized');
    const quality = computed<QualityPreset>(() => quality_of(stats.value?.policy.target_pixels_per_cell ?? 1.5));
    const memory_budget_mb = computed(() => stats.value?.policy.memory_budget_mb ?? 0);
    const memory_mb = computed(() => (stats.value?.memory_bytes ?? 0) / 1e6);
    const memory_ratio = computed(() => {
        const budget = stats.value?.budget_bytes ?? 0;
        return budget > 0 ? (stats.value?.memory_bytes ?? 0) / budget : 0;
    });
    const refine_queue = computed(() => (stats.value?.refine_queue ?? 0) + (stats.value?.refine_running ?? 0));
    const pins = computed(() => stats.value?.pins ?? NO_PINS);
    const histogram = computed(() => Object.entries(stats.value?.level_histogram ?? {})
        .map(([level, count]) => ({ level: Number(level), count: Number(count) }))
        .sort((a, b) => a.level - b.level));
    const pitch_mm = computed(() => stats.value?.policy.full_pitch_mm ?? null);
    const is_held = computed(() => flow_state.value === 'held');
    const is_throttled = computed(() => flow_state.value === 'throttled');

    /** Binds the store to a session's services. */
    function bind(value: ResolutionService, session: string): void {
        service.value = value;
        session_id.value = session;
    }

    /** Runs one service call with the saving flag and error capture. */
    async function call<T>(work: (svc: ResolutionService, session: string, workpiece: string) => Promise<{ is_ok: boolean; error?: ServiceError; value?: T }>): Promise<boolean> {
        const svc = service.value;
        const session = session_id.value;
        const workpiece = stats.value?.workpiece_id ?? null;
        if (svc === null || session === null || workpiece === null) {
            return false;
        }
        saving.value = true;
        const result = await work(svc, session, workpiece);
        saving.value = false;
        last_error.value = result.is_ok ? null : (result.error ?? null);
        return result.is_ok;
    }

    /** Switches between Optimized and Full. */
    function set_mode(value: ResolutionMode): Promise<boolean> {
        return call((svc, s, w) => svc.set_policy(s, w, { mode: value }));
    }

    /** Sets the display quality preset. */
    function set_quality(value: QualityPreset): Promise<boolean> {
        return call((svc, s, w) => svc.set_policy(s, w, { target_pixels_per_cell: QUALITY_PRESETS[value] }));
    }

    /** Sets the memory budget 600 ms after the last call (slider). */
    function set_memory_budget_debounced(value_mb: number): void {
        if (slider_timer !== null) {
            clearTimeout(slider_timer);
        }
        saving.value = true;
        slider_timer = setTimeout(() => {
            slider_timer = null;
            void call((svc, s, w) => svc.set_policy(s, w, { memory_budget_mb: Math.max(0, Math.round(value_mb)) }));
        }, SLIDER_SAVE_DELAY_MS);
    }

    /** Toggles the level overlay (a UI preference). */
    function set_show_resolution_map(value: boolean): void {
        show_resolution_map.value = value;
        write_preference(PREFERENCES_KEY, serialize_preferences({ show_resolution_map: value }));
    }

    /** Keeps a region at full resolution. */
    function pin_region(request: PinRequest): Promise<boolean> {
        return call((svc, s, w) => svc.pin_region(s, w, request));
    }

    /** Removes a pin. */
    function unpin_region(pin_id: string): Promise<boolean> {
        return call((svc, s, w) => svc.unpin_region(s, w, pin_id));
    }

    /** Rebuilds the workpiece at a new pitch. */
    function resample(new_pitch_mm: number): Promise<boolean> {
        return call((svc, s, w) => svc.resample(s, w, new_pitch_mm));
    }

    /** "Resume now". */
    async function resume_now(): Promise<boolean> {
        const svc = service.value;
        const session = session_id.value;
        if (svc === null || session === null) {
            return false;
        }
        const result = await svc.resume_now(session);
        last_error.value = result.is_ok ? null : result.error;
        return result.is_ok;
    }

    /** The "Resume automatically" toggle. */
    async function set_resume_automatically(on: boolean): Promise<boolean> {
        const svc = service.value;
        const session = session_id.value;
        if (svc === null || session === null) {
            return false;
        }
        const result = await svc.set_resume_automatically(session, on);
        last_error.value = result.is_ok ? null : result.error;
        return result.is_ok;
    }

    return {
        stats, flow, flow_state, flow_cause, mode, quality, memory_budget_mb, memory_mb, memory_ratio, refine_queue, pins,
        histogram, pitch_mm, is_held, is_throttled, saving, last_error, show_resolution_map,
        bind, set_mode, set_quality, set_memory_budget_debounced, set_show_resolution_map, pin_region, unpin_region,
        resample, resume_now, set_resume_automatically,
    };
});
