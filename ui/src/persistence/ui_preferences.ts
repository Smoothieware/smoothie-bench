// External
import Dexie from 'dexie';
import type { Table } from 'dexie';

// Ours
import { PageDatabase } from './cached_page';
import { is_record } from '../services/guards';

/** Preferences for the shell and presentation. Distances and temperatures in server data stay canonical. */
export interface UiPreferences {
    theme_variant: 'dark' | 'dark-high-contrast';
    density: 'compact' | 'comfortable';
    length_unit: 'mm' | 'inch';
    feed_unit: 'mm/min' | 'mm/s' | 'inch/min';
    temperature_unit: 'C' | 'F';
    viewport_quality: 'low' | 'medium' | 'high' | 'auto';
    is_trail_enabled: boolean;
    trail_length_seconds: number;
    shown_overlays: string[];
    tile_gpu_budget_mb: number;
    geomorph_ms: number;
    is_resolution_map_shown: boolean;
    camera_refresh_fps: 1 | 2 | 5 | 10;
    warnings_toast_min_severity: 'info' | 'warning' | 'error';
    confirm_destructive: boolean;
    developer_mode: boolean;
    selected_session_id: string | null;
}

interface UiPreferencesRecord extends UiPreferences {
    id: 'default';
    updated_at_ms: number;
}

interface WarningAckRecord {
    session_id: string;
    warning_id: string;
    acknowledged_at_ms: number;
}

/** Defaults for a fresh browser and missing legacy fields. */
export function default_ui_preferences(): UiPreferences {
    return {
        theme_variant: 'dark',
        density: 'comfortable',
        length_unit: 'mm',
        feed_unit: 'mm/min',
        temperature_unit: 'C',
        viewport_quality: 'auto',
        is_trail_enabled: true,
        trail_length_seconds: 60,
        shown_overlays: ['axes', 'limits', 'origin'],
        tile_gpu_budget_mb: 512,
        geomorph_ms: 200,
        is_resolution_map_shown: false,
        camera_refresh_fps: 2,
        warnings_toast_min_severity: 'warning',
        confirm_destructive: true,
        developer_mode: false,
        selected_session_id: null,
    };
}

/** Converts reactive preferences to an explicit IndexedDB record. */
export function serialize_ui_preferences(value: UiPreferences): UiPreferencesRecord {
    return JSON.parse(JSON.stringify({
        id: 'default',
        theme_variant: value.theme_variant,
        density: value.density,
        length_unit: value.length_unit,
        feed_unit: value.feed_unit,
        temperature_unit: value.temperature_unit,
        viewport_quality: value.viewport_quality,
        is_trail_enabled: value.is_trail_enabled,
        trail_length_seconds: value.trail_length_seconds,
        shown_overlays: value.shown_overlays,
        tile_gpu_budget_mb: value.tile_gpu_budget_mb,
        geomorph_ms: value.geomorph_ms,
        is_resolution_map_shown: value.is_resolution_map_shown,
        camera_refresh_fps: value.camera_refresh_fps,
        warnings_toast_min_severity: value.warnings_toast_min_severity,
        confirm_destructive: value.confirm_destructive,
        developer_mode: value.developer_mode,
        selected_session_id: value.selected_session_id,
        updated_at_ms: Date.now(),
    })) as UiPreferencesRecord;
}

/** Discards unknown enum values while retaining other valid fields. */
function choice<T>(value: unknown, from: readonly T[], fallback: T): T {
    return from.find(item => item === value) ?? fallback;
}

/** Reads an integer within the bounds of its control. */
function bounded(value: unknown, limits: [number, number], fallback: number): number {
    return typeof value === 'number' && Number.isInteger(value) && value >= limits[0] && value <= limits[1] ? value : fallback;
}

/** Reads a toggle stored by the UI. */
function toggle(value: unknown, fallback: boolean): boolean {
    return typeof value === 'boolean' ? value : fallback;
}

/** Keeps valid fields in an old row and fills absent fields with current defaults. */
export function deserialize_ui_preferences(value: unknown): UiPreferences {
    const defaults = default_ui_preferences();
    if (!is_record(value)) return defaults;
    return {
        theme_variant: choice(value.theme_variant, ['dark', 'dark-high-contrast'], defaults.theme_variant),
        density: choice(value.density, ['compact', 'comfortable'], defaults.density),
        length_unit: choice(value.length_unit, ['mm', 'inch'], defaults.length_unit),
        feed_unit: choice(value.feed_unit, ['mm/min', 'mm/s', 'inch/min'], defaults.feed_unit),
        temperature_unit: choice(value.temperature_unit, ['C', 'F'], defaults.temperature_unit),
        viewport_quality: choice(value.viewport_quality, ['low', 'medium', 'high', 'auto'], defaults.viewport_quality),
        is_trail_enabled: toggle(value.is_trail_enabled, defaults.is_trail_enabled),
        trail_length_seconds: bounded(value.trail_length_seconds, [5, 600], defaults.trail_length_seconds),
        shown_overlays: Array.isArray(value.shown_overlays)
            ? value.shown_overlays.filter((item): item is string => typeof item === 'string')
            : defaults.shown_overlays,
        tile_gpu_budget_mb: bounded(value.tile_gpu_budget_mb, [128, 2048], defaults.tile_gpu_budget_mb),
        geomorph_ms: bounded(value.geomorph_ms, [0, 1000], defaults.geomorph_ms),
        is_resolution_map_shown: toggle(value.is_resolution_map_shown, defaults.is_resolution_map_shown),
        camera_refresh_fps: choice(value.camera_refresh_fps, [1, 2, 5, 10] as const, defaults.camera_refresh_fps),
        warnings_toast_min_severity: choice(value.warnings_toast_min_severity, ['info', 'warning', 'error'], defaults.warnings_toast_min_severity),
        confirm_destructive: toggle(value.confirm_destructive, defaults.confirm_destructive),
        developer_mode: toggle(value.developer_mode, defaults.developer_mode),
        selected_session_id: typeof value.selected_session_id === 'string' ? value.selected_session_id : null,
    };
}

class UiDatabase extends Dexie {
    public ui_preferences!: Table<UiPreferencesRecord, string>;
    public warning_ack!: Table<WarningAckRecord, [string, string]>;

    public constructor(name: string) {
        super(name);
        this.version(1).stores({ ui_preferences: 'id' });
        this.version(2).stores({ ui_preferences: 'id' }).upgrade(transaction =>
            transaction.table('ui_preferences').toCollection().modify(row => {
                Object.assign(row, serialize_ui_preferences(deserialize_ui_preferences(row)));
            }));
        this.version(3).stores({ warning_ack: '[session_id+warning_id], session_id' });
    }
}

/** Stores UI preferences only. A blocked browser database does not prevent editing. */
export class DexieUiPreferences {
    private readonly database: PageDatabase<UiDatabase>;

    /** Uses one browser database in the application and an isolated name in tests. */
    public constructor(name = 'smoothie_bench_ui') {
        this.database = new PageDatabase(() => new UiDatabase(name));
    }

    /** Reads the current preferences, or null if no row has been created. */
    public async load(): Promise<UiPreferences | null> {
        const row = await this.database.run(database => database.ui_preferences.get('default'));
        return row === undefined ? null : deserialize_ui_preferences(row);
    }

    /** Persists a plain validated preference record. */
    public async save(value: UiPreferences): Promise<void> {
        const row = serialize_ui_preferences(value);
        await this.database.run(database => database.ui_preferences.put(row));
    }
}

/** Keeps acknowledgement decisions in this browser, scoped to the session and the warning occurrence. */
export class DexieWarningAcknowledgements {
    private readonly database: PageDatabase<UiDatabase>;

    public constructor(name = 'smoothie_bench_ui') {
        this.database = new PageDatabase(() => new UiDatabase(name));
    }

    /** Lists the warning identities acknowledged in this session. */
    public async load(session_id: string): Promise<string[]> {
        const rows = await this.database.run(database => database.warning_ack.where('session_id').equals(session_id).toArray());
        return rows.filter(row => typeof row.warning_id === 'string').map(row => row.warning_id);
    }

    /** Persists one acknowledgement, replacing the same acknowledgement if retried. */
    public async save(session_id: string, warning_id: string): Promise<void> {
        const row = { session_id, warning_id, acknowledged_at_ms: Date.now() };
        await this.database.run(database => database.warning_ack.put(row));
    }
}
