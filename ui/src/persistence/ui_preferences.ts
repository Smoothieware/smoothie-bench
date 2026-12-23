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
    /** The machine view frames the workpiece by itself. */
    is_auto_camera: boolean;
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
    panel_widths?: Record<string, number>;
    workshop_screen?: { item: string; size: string } | null;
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
        is_auto_camera: true,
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
        panel_widths: {},
        workshop_screen: null,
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
        is_auto_camera: value.is_auto_camera,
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
        panel_widths: panel_widths(value.panel_widths),
        workshop_screen: value.workshop_screen ? { item: value.workshop_screen.item, size: value.workshop_screen.size } : null,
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

function panel_widths(value: unknown): Record<string, number> {
    if (!is_record(value)) return {};
    return Object.fromEntries(Object.entries(value).filter((entry): entry is [string, number] => {
        const [id, width] = entry;
        return !!id && typeof width === 'number' && Number.isFinite(width) && width > 0;
    }));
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
        is_auto_camera: toggle(value.is_auto_camera, defaults.is_auto_camera),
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
        panel_widths: panel_widths(value.panel_widths),
        workshop_screen: is_record(value.workshop_screen) && typeof value.workshop_screen.item === 'string'
            && typeof value.workshop_screen.size === 'string'
            ? { item: value.workshop_screen.item, size: value.workshop_screen.size } : null,
    };
}

export interface MachineBookmark {
    schema: 1;
    workshop: string;
    item: string;
    definition: string;
    yaw: number;
    pitch: number;
    ratio: number;
    pivot_kind: 'fit' | 'explicit';
    pivot: [number, number, number];
    diagonal: number;
}

/** Tuple encoding keeps workshop and item names containing delimiters distinct. */
export function machine_key(workshop: string, item: string): string {
    return JSON.stringify(['machine_view', workshop, item]);
}

export interface WorkshopPresentation {
    focus: { slot: string; level: 'row' | 'overview' | 'surface' | 'wall' | 'drawers' } | null;
    drawers: Record<string, number>;
}

/** Read the room state from a plain record, validating individual entries. */
function workshop_presentation(value: unknown): WorkshopPresentation {
    if (!is_record(value)) return { focus: null, drawers: {} };
    const drawers = Object.fromEntries(is_record(value.drawers) ? Object.entries(value.drawers).flatMap(
        ([id, index]) => typeof index === 'number' && Number.isSafeInteger(index) && index >= 0 ? [[id, index] as const] : [],
    ) : []);
    const levels = ['row', 'overview', 'surface', 'wall', 'drawers'] as const;
    const focus = is_record(value.focus) && typeof value.focus.slot === 'string'
        ? { slot: value.focus.slot, level: choice(value.focus.level, levels, 'overview') }
        : null;
    return { focus, drawers };
}

class UiDatabase extends Dexie {
    public tray_positions!: Table<[number, number], string>;
    public work_lights!: Table<boolean, string>;
    public chip_residue!: Table<ChipResidue, string>;
    public workshop_views!: Table<WorkshopPresentation, string>;
    public machine_views!: Table<MachineBookmark, string>;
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
        this.version(4).stores({ machine_views: '' });
        this.version(5).stores({ workshop_views: '' });
        this.version(6).stores({ chip_residue: '' });
        this.version(7).stores({ work_lights: '' });
        this.version(8).stores({ tray_positions: '' });
    }
}

/** Stores UI preferences only. A blocked browser database does not prevent editing. */
export class DexieUiPreferences {
    private readonly database: PageDatabase<UiDatabase>;

    /** Uses one browser database in the application and an isolated name in tests. */
    public constructor(name = 'smoothie_bench_ui') {
        this.database = new PageDatabase(() => new UiDatabase(name));
    }

    private readonly writes = new Map<string, Promise<void>>();

    /** Wait for any outstanding Home or gesture on this machine. */
    public async read_machine_view(key: string): Promise<MachineBookmark | undefined> {
        await this.writes.get(key);
        return this.database.run(database => database.machine_views.get(key));
    }

    /** Serialize per key so a delayed write cannot resurrect a cleared viewpoint. */
    public async save_machine_view(key: string, value: MachineBookmark | null): Promise<void> {
        const row: MachineBookmark | null = value && JSON.parse(JSON.stringify({
            schema: 1, workshop: value.workshop, item: value.item, definition: value.definition,
            yaw: value.yaw, pitch: value.pitch, ratio: value.ratio, pivot_kind: value.pivot_kind,
            pivot: value.pivot, diagonal: value.diagonal,
        }));
        const previous = this.writes.get(key) ?? Promise.resolve();
        const write = previous.catch(() => undefined).then(() => this.database.run(async database => {
            if (row) await database.machine_views.put(row, key);
            else await database.machine_views.delete(key);
        }));
        this.writes.set(key, write);
        try { await write; }
        finally { if (this.writes.get(key) === write) this.writes.delete(key); }
    }

    /** Reads the saved focus and drawers of one workshop. */
    public async read_workshop_view(workshop: string): Promise<WorkshopPresentation> {
        await this.writes.get(JSON.stringify(['workshop_view', workshop]));
        return workshop_presentation(await this.database.run(database => database.workshop_views.get(workshop)));
    }

    /** Serialize writes so a delayed open cannot overwrite a more recent close. */
    public async save_workshop_view(workshop: string, value: WorkshopPresentation): Promise<void> {
        const key = JSON.stringify(['workshop_view', workshop]);
        const plain = JSON.parse(JSON.stringify(workshop_presentation(value))) as WorkshopPresentation;
        const previous = this.writes.get(key) ?? Promise.resolve();
        const write = previous.catch(() => undefined).then(() => this.database.run(async database => {
            await database.workshop_views.put(plain, workshop);
        }));
        this.writes.set(key, write);
        try { await write; }
        finally { if (this.writes.get(key) === write) this.writes.delete(key); }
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

export interface ChipResidue {
    geometry: string;
    chips: readonly { x: number; z: number; angle: number; color: number }[];
}

/** Machine lighting is a browser-only preference scoped to the workshop and item. */
export async function read_work_light(key: string): Promise<boolean> {
    let legacy: string | null = null;
    try { legacy = localStorage.getItem(key); } catch { /* Storage can be restricted. */ }
    try {
        return await presentation_database.run(database => database.transaction('rw', database.work_lights, async () => {
            const value = await database.work_lights.get(key);
            if (typeof value === 'boolean') return value;
            if (legacy === 'true' || legacy === 'false') await database.work_lights.put(legacy === 'true', key);
            return legacy === 'true';
        }));
    } catch { return legacy === 'true'; }
}

/** Save the requested light without touching the machine's power state. */
export async function save_work_light(key: string, enabled: boolean): Promise<void> {
    try { await presentation_database.run(database => database.work_lights.put(enabled, key)); }
    catch { /* The in-memory preference remains available for this visit. */ }
}

/** Browser storage for the per-item presentation records. */
const presentation_database = new PageDatabase(() => new UiDatabase('smoothie_bench_ui'));

/** Reads the small, presentation-only residue record of one machine. */
export async function read_chip_residue(key: string): Promise<ChipResidue | null> {
    try {
        const value: unknown = await presentation_database.run(database => database.chip_residue.get(key));
        if (!is_record(value) || typeof value.geometry !== 'string' || !Array.isArray(value.chips)) return null;
        return {
            geometry: value.geometry,
            chips: value.chips.slice(0, 128).flatMap(chip => {
                if (!is_record(chip) || typeof chip.x !== 'number' || typeof chip.z !== 'number'
                    || typeof chip.angle !== 'number' || typeof chip.color !== 'number') return [];
                return [{ x: chip.x, z: chip.z, angle: chip.angle, color: chip.color }];
            }),
        };
    } catch { return null; }
}

/** Writes one immutable snapshot so a sweep immediately replaces saved residue. */
export async function save_chip_residue(key: string, value: ChipResidue | null): Promise<void> {
    try {
        if (value === null) await presentation_database.run(database => database.chip_residue.delete(key));
        else await presentation_database.run(database => database.chip_residue.put({
            geometry: value.geometry,
            chips: value.chips.slice(0, 128).map(({ x, z, angle, color }) => ({ x, z, angle, color })),
        }, key));
    } catch { /* The in-memory catcher remains usable if browser storage is unavailable. */ }
}

/** Fractions of the usable tray, independent of the workshop engine's item location. */
export async function tray_position(key: string, write?: [number, number]): Promise<[number, number] | undefined> {
    try {
        return await presentation_database.run(async database => {
            if (write) await database.tray_positions.put([write[0], write[1]], key);
            return write ?? await database.tray_positions.get(key);
        });
    } catch { return undefined; }
}
