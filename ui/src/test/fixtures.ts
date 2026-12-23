// Ours
import type {
    ExtruderView, FlowCause, FlowStateKind, FlowStatus, KinematicTreeDefinition, MachineDefinition, MachineStateView, ResolutionStats, Snapshot,
    WorkpieceSummary,
} from '@shared-types/generated';

/**
 * SYNTHETIC test fixtures (not production data). The tree copies the kinematic tree of the
 * `mill_3axis_300` template (crates/bench_config/templates/mill_3axis_300/machine.toml), so the expected
 * poses can be compared with the Rust tree tests (bench_machine/tests/tree.rs).
 */
export const MILL_TREE: KinematicTreeDefinition = {
    root: 'frame',
    links: [
        {
            link_id: 'frame', parent_joint: null,
            origin: { translation: [0, 0, 0], rotation_euler_deg: [0, 0, 0] },
            visual: [{ shape: { box: { size: [380, 380, 40] } }, offset: { translation: [150, 150, -120], rotation_euler_deg: [0, 0, 0] }, color: [0.25, 0.27, 0.3, 1], material_name: null }],
            collision: [], attachments: [],
        },
        {
            link_id: 'y_carriage', parent_joint: 'joint_y',
            origin: { translation: [0, 0, 0], rotation_euler_deg: [0, 0, 0] },
            visual: [{ shape: { box: { size: [300, 300, 20] } }, offset: { translation: [150, 150, -110], rotation_euler_deg: [0, 0, 0] }, color: [0.55, 0.57, 0.6, 1], material_name: null }],
            collision: [],
            attachments: [{ workpiece_mount: { mount_id: 'table_mount', offset: { translation: [0, 0, -100], rotation_euler_deg: [0, 0, 0] } } }],
        },
        {
            link_id: 'x_gantry', parent_joint: 'joint_x',
            origin: { translation: [0, 0, 0], rotation_euler_deg: [0, 0, 0] },
            visual: [{ shape: { box: { size: [60, 40, 120] } }, offset: { translation: [0, 0, 40], rotation_euler_deg: [0, 0, 0] }, color: [0.7, 0.7, 0.7, 1], material_name: null }],
            collision: [], attachments: [],
        },
        {
            link_id: 'z_slide', parent_joint: 'joint_z',
            origin: { translation: [0, 0, 0], rotation_euler_deg: [0, 0, 0] },
            visual: [{ shape: { cylinder: { radius: 32, height: 120 } }, offset: { translation: [0, 0, 30], rotation_euler_deg: [0, 0, 0] }, color: [0.85, 0.85, 0.88, 1], material_name: null }],
            collision: [],
            attachments: [{ tool_mount: { mount_id: 'spindle', offset: { translation: [0, 0, -40], rotation_euler_deg: [0, 0, 0] }, tool_axis: [0, 0, -1] } }],
        },
    ],
    joints: [
        { joint_id: 'joint_y', parent_link: 'frame', kind: 'prismatic', axis_in_parent: [0, 1, 0], value_source: { axis: { axis: 'y' } }, limits: [0, 300], scale: 1, offset: 0 },
        { joint_id: 'joint_x', parent_link: 'frame', kind: 'prismatic', axis_in_parent: [1, 0, 0], value_source: { axis: { axis: 'x' } }, limits: [0, 300], scale: 1, offset: 0 },
        { joint_id: 'joint_z', parent_link: 'x_gantry', kind: 'prismatic', axis_in_parent: [0, 0, 1], value_source: { axis: { axis: 'z' } }, limits: [-100, 0], scale: 1, offset: 0 },
    ],
};

/**
 * SYNTHETIC machine definition for store and service tests: only the fields the UI reads are meaningful;
 * the rest of the (large) definition is irrelevant here, hence the cast.
 */
export const MILL_DEFINITION = {
    schema_version: 1, machine_id: 'mill_3axis_300', name: 'Synthetic mill', description: '',
    axes: [], actuators: [], tree: MILL_TREE,
} as unknown as MachineDefinition;

/** Options of `make_snapshot`. */
export interface SnapshotOptions {
    /** Snapshot id. */
    snapshot_id?: number;
    /** Simulated time. */
    sim_time_us?: number;
    /** Axis positions x, y, z (joint values follow the tree order y, x, z). */
    xyz?: [number, number, number];
    /** Paused flag. */
    is_paused?: boolean;
    /** Workpiece summary. */
    workpiece?: WorkpieceSummary | null;
    /** Flow state. */
    flow?: FlowStatus;
    /** Resolution statistics. */
    resolution?: ResolutionStats | null;
    /** Extruders. */
    extruders?: ExtruderView[];
}

/** SYNTHETIC flow status in `state` with `primary` cause and `suggestions`. */
export function make_flow(state: FlowStateKind, primary: FlowCause | null = null, suggestions: string[] = []): FlowStatus {
    return {
        flow: { state, primary: state === 'running' ? null : (primary ?? 'simulation_lag'), others: [], window_us: state === 'held' ? 0 : 100_000 },
        since_unix_ms: 0, records_in_per_s: 0, processed_per_s: 0, backlog_ms: 120, queue_fill: 0.25, dropped_records: 0, suggestions,
        held_entries_last_minute: 0, resume_automatically: true, override_until_unix_ms: null, first_grant_sent: true,
    };
}

/** SYNTHETIC resolution statistics: Optimized, balanced quality, 512 of 1024 MB, levels 0 and 4. */
export function make_resolution_stats(): ResolutionStats {
    return {
        workpiece_id: 'wp_main',
        policy: {
            mode: 'optimized', full_pitch_mm: 0.1, k_max: 6, background_level: 4, target_pixels_per_cell: 1.5, memory_budget_mb: 1024,
            hysteresis_levels: 0.6, refine_cooldown_ms: 400, coarsen_delay_ms: 5000, probe_pitch_mm: 0.005, probe_window_half_mm: 3, probe_max_window_rays: 8_000_000,
        },
        level_histogram: { 4: 30, 0: 2 },
        default_level: 4,
        cells: [{ cell: { x: 0, y: 0, z: 0 }, level: 0 }, { cell: { x: 1, y: 0, z: 0 }, level: 0 }],
        cell_edge_mm: 25.6,
        origin_mm: [0, 0, 0],
        cell_counts: [4, 4, 2],
        memory_bytes: 512 * 1024 * 1024,
        budget_bytes: 1024 * 1024 * 1024,
        over_budget: false,
        refine_queue: 1,
        refine_running: 1,
        refine_oldest_ms: 20,
        refine_counts: [5, 0, 0],
        interests: { view: 1, tool: 1 },
        pins: [],
        op_log: { ops: 10, mem_bytes: 1000, spilled_bytes: 0, truncated_before: null },
        flow: make_flow('running'),
        flow_history: [],
        precision_window: null,
    };
}

/** SYNTHETIC snapshot of the mill (joint order y, x, z as in `MILL_TREE`). */
export function make_snapshot(options: SnapshotOptions = {}): Snapshot {
    const [x, y, z] = options.xyz ?? [0, 0, 0];
    const machine: MachineStateView = {
        frame_impact_us: null,
        impact_joint: null,
        impact_positive: false,
        impact_servo: false,
        sim_time_us: options.sim_time_us ?? 0,
        epoch: 1,
        axes: [
            { axis_id: 'x', position: x, firmware_position: x, homed: true, min: 0, max: 300 },
            { axis_id: 'y', position: y, firmware_position: y, homed: false, min: 0, max: 300 },
            { axis_id: 'z', position: z, firmware_position: z, homed: true, min: -100, max: 0 },
        ],
        actuators: [],
        joint_values: [y, x, z],
        tool: { tip_mm: [x, 0, z - 40], tip_part_mm: [x, 0, z + 60], rest_tip_part_mm: [150, -150, 10], axis: [0, 0, -1], active_tool: 'endmill_6mm_2f', selected_tool_number: null, loaded_slot: null, assemblies: [] },
        pose_valid: true,
        endstops: [{ id: 'x_min', triggered: true }, { id: 'y_min', triggered: false }],
        probes: [{ id: 'probe', triggered: false }],
        inputs: [],
        parts: { feeders: [], holding: [], placed: [], placed_total: 0 },
        peripherals: [
            { peripheral_id: 'spindle', kind: 'spindle', is_on: true, value: 12000, detail: '' },
            { peripheral_id: 'hotend', kind: 'heater', is_on: true, value: 215.25, detail: '' },
        ],
        last_check: null,
    };
    return {
        recording: null,
        snapshot_id: options.snapshot_id ?? 1,
        generation: 1,
        machine_id: 'mill_3axis_300',
        sim_time_us: options.sim_time_us ?? 0,
        wall_time_ms: 0,
        session: { machine_revision: null, is_unpaced: false, is_answer_required: false, can_step: false, can_seek: false, max_sim_time_us: 0, wall_to_sim_ratio: 0, state: 'running', is_paused: options.is_paused ?? false, playback_speed: 1, hold_causes: [], boards: [] },
        machine,
        counters: { events: 0, batches: 0, dropped: 0, grants: 0, overrides: 0, segments: 0, warnings: 0 },
        warnings: [{
            warning_id: 'synthetic-warning-1', sim_time_us: 0,
            code: 'machine.unhomed_motion', severity: 'caution', subject: 'y', message: 'synthetic warning',
            context: { board_id: 'board0', axis_id: 'y', tool_id: null, position_mm: [10, 20, 30] },
            is_unsupported_notice: false,
        }],
        warning_history_cursor: 1,
        workpiece: options.workpiece ?? null,
        flow: options.flow ?? make_flow('running'),
        resolution: options.resolution ?? null,
        extruders: options.extruders ?? [],
        consumables: [],
        driven_inputs: [],
        input_history_epoch: 0,
        input_revision: 0,
        probe_result_cursor: 0,
        probe_evidence_revision: 0,
    };
}

/** SYNTHETIC extruder: a 1 kg PLA spool (330 m) with `remaining_mm` left, printing 0.2 mm layers at 205 °C. */
export function make_extruder(options: Partial<ExtruderView> = {}): ExtruderView {
    return {
        id: options.id ?? 'hotend',
        material: options.material ?? 'pla',
        filament_remaining_mm: options.filament_remaining_mm ?? 300_000,
        filament_initial_mm: options.filament_initial_mm ?? 330_000,
        filament_remaining_g: options.filament_remaining_g ?? 909,
        runout: options.runout ?? false,
        filament_used_mm: options.filament_used_mm ?? 8.1,
        deposited_mm3: options.deposited_mm3 ?? 19.2,
        commanded_mm3: options.commanded_mm3 ?? 19.5,
        beads: options.beads ?? 80,
        layer_height_mm: options.layer_height_mm ?? 0.2,
        hotend_c: options.hotend_c ?? 205,
        bed_c: options.bed_c ?? 55,
    };
}

/** SYNTHETIC workpiece summary: a 10 x 10 x 5 mm aluminium block at pitch 0.1. */
export function make_summary(options: Partial<WorkpieceSummary> = {}): WorkpieceSummary {
    return {
        id: 'wp_main', name: 'Stock', full_pitch_mm: 0.1, mode: 'full', bounds_min_mm: [0, 0, 0], bounds_max_mm: [10, 10, 5], origin_in_machine_mm: [0, 0, 0],
        cell_edge_mm: 25.6, tile_edge_nominal: 256, tile_count_allocated: 1, memory_bytes: 4096,
        materials_present: ['aluminium_6061'], epoch: 1, version: 0, volume_mm3: 500, removed_mm3: 0, added_mm3: null,
        milling_removed_mm3: null, milling_tip_part_mm: null,
        checksum: '0000000000000000', frame: 'part', notes: [], ...options,
    };
}

/** Options of `make_sbhf`. */
export interface SbhfOptions {
    /** Samples along u. */
    width: number;
    /** Samples along v. */
    height: number;
    /** Top surface (row-major); NaN means no material. */
    top: number[];
    /** Bottom surface; omitted means the bottom layer flag is off. */
    bottom?: number[];
    /** Material bytes; omitted means the material flag is off. */
    material?: number[];
    /** Version byte (default 2). */
    format_version?: number;
    /** Magic (default `SBHF`). */
    magic?: string;
    /** Level byte (default 0). */
    level?: number;
    /** Epoch (default 1). */
    epoch?: number;
    /** Version of the tile (default 7). */
    version?: number;
}

/** SYNTHETIC `SBHF` bytes laid out exactly as `Heightfield::encode` in the Rust reference (little-endian). */
export function make_sbhf(options: SbhfOptions): ArrayBuffer {
    const n = options.width * options.height;
    const bottom = options.bottom;
    const material = options.material;
    const size = 64 + 4 * n * (bottom === undefined ? 1 : 2) + (material === undefined ? 0 : n);
    const buffer = new ArrayBuffer(size);
    const view = new DataView(buffer);
    for (const [i, ch] of [...(options.magic ?? 'SBHF')].entries()) {
        view.setUint8(i, ch.charCodeAt(0));
    }
    view.setUint8(4, options.format_version ?? 2);
    view.setUint8(5, (material === undefined ? 0 : 1) | (bottom === undefined ? 0 : 2));
    view.setUint8(6, (options.level ?? 0) & 0xff);
    view.setUint32(8, options.width, true);
    view.setUint32(12, options.height, true);
    view.setUint32(16, options.epoch ?? 1, true);
    view.setBigUint64(24, BigInt(options.version ?? 7), true);
    view.setFloat64(32, 0.1, true);
    view.setFloat64(40, 12.5, true);
    view.setFloat64(48, -3.25, true);
    let at = 64;
    for (const value of [...options.top, ...(bottom ?? [])]) {
        view.setFloat32(at, value, true);
        at += 4;
    }
    for (const value of material ?? []) {
        view.setUint8(at, value);
        at += 1;
    }
    return buffer;
}
