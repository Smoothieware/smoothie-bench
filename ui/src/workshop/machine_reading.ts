// Ours
import type { ActuatorView, AxisView, PeripheralView, Snapshot } from '@shared-types/generated';
import type { StatusReport } from './status_report';

/** Live observations older than this (monotonic wall milliseconds) are stale. */
export const OBSERVATION_LIFETIME_MS = 2000;
/** Motion stays "running" this long after the last observed change, so packets arriving between steps do not flicker. */
export const MOTION_QUIET_MS = 250;

/** What the tower and the engraved status show, in the plan's priority order. */
export type MachinePhase = 'off' | 'fault' | 'starting' | 'no_data' | 'waiting' | 'paused' | 'caution' | 'running' | 'ready';

/** Which workshop machine, board and simulator run an observation belongs to. */
export interface ReadingBinding {
    item_id: string;
    board_id: string;
    session_id: string;
}

/** A simulator snapshot with the monotonic time it arrived. */
export interface SnapshotObservation {
    snapshot: Snapshot;
    arrived_ms: number;
}

/** A firmware status report with the monotonic time it arrived and the board connection generation it came from. */
export interface StatusObservation {
    report: StatusReport;
    arrived_ms: number;
    board_id: string;
    generation: number;
}

/** Facts the workshop itself owns. */
export interface ItemFacts {
    /** The switch is confirmed on. */
    is_powered: boolean;
    /** Power was asked for but no live session exists yet. */
    is_power_requested: boolean;
    /** A caution about the item that is not a firmware alarm; an unsupported notice does not count. */
    caution: string | null;
}

/** One control and whether the player may use it now. */
export interface ControlCapability {
    is_available: boolean;
    /** Why not, shown beside the control; null when available. */
    reason: string | null;
}

/** State the reducer carries between calls. It holds numbers only, never scene nodes. */
export interface ReadingMemory {
    identity: string;
    accepted_snapshot_id: number;
    last_sim_time_us: number | null;
    last_joint_values: number[] | null;
    last_motion_ms: number | null;
    last_alarm: { text: string; at_ms: number } | null;
}

/** The one reading every consumer (tower, readouts, sound, laptop monitor) shares. */
export interface MachineReading {
    identity: string;
    phase: MachinePhase;
    /** Short engraved word, for example "Ready". */
    label: string;
    /** Longer explanation shown next to the label, for example the alarm reason. */
    detail: string | null;
    is_snapshot_fresh: boolean;
    is_status_fresh: boolean;
    is_moving: boolean;
    /** Spindle actual speed from the latest accepted snapshot, rpm, per peripheral id. */
    spindle_rpm: Record<string, number>;
    axes: ReadonlyMap<string, AxisView>;
    actuators: ReadonlyMap<string, ActuatorView>;
    peripherals: ReadonlyMap<string, PeripheralView>;
    feed_override: ControlCapability & { percent: number | null };
    spindle_override: ControlCapability;
    memory: ReadingMemory;
}

/** Everything the reducer needs for one evaluation. */
export interface ReadingInput {
    binding: ReadingBinding | null;
    item: ItemFacts;
    snapshot: SnapshotObservation | null;
    status: StatusObservation | null;
    now_ms: number;
    memory: ReadingMemory | null;
}

const SPINDLE_OVERRIDE_UNSUPPORTED: ControlCapability = {
    is_available: false, reason: 'This board has no independent spindle override',
};

/** The identity string an observation must match to be accepted: item, board, session, generation and machine epoch. */
export function reading_identity(binding: ReadingBinding, generation: number, epoch: number): string {
    return [binding.item_id, binding.board_id, binding.session_id, generation, epoch].join('|');
}

/** True while an observation is young enough to describe the machine now. */
function is_fresh(arrived_ms: number | undefined, now_ms: number): boolean {
    return arrived_ms !== undefined && now_ms - arrived_ms >= 0 && now_ms - arrived_ms <= OBSERVATION_LIFETIME_MS;
}

/** True when two joint vectors differ, over positive simulated elapsed time. */
function joints_moved(previous: number[] | null, next: number[], elapsed_us: number | null): boolean {
    if (previous === null || elapsed_us === null || elapsed_us <= 0 || previous.length !== next.length) return false;
    return next.some((value, index) => Number.isFinite(value) && Number.isFinite(previous[index]) && value !== previous[index]);
}

/** Folds the workshop, simulator and firmware observations into one reading. Pure: the same input gives the same output. */
export function reduce_machine_reading(input: ReadingInput): MachineReading {
    const { binding, item, now_ms } = input;
    const empty_memory: ReadingMemory = {
        identity: '', accepted_snapshot_id: -1, last_sim_time_us: null, last_joint_values: null, last_motion_ms: null, last_alarm: null,
    };
    const snapshot = input.snapshot?.snapshot ?? null;
    const generation = snapshot?.generation ?? 0;
    const epoch = snapshot?.machine?.epoch ?? 0;
    const identity = binding === null ? '' : reading_identity(binding, generation, epoch);
    const previous = input.memory;
    // A different binding, generation or epoch discards motion deltas and the remembered alarm; a late snapshot from the
    // old binding therefore cannot move the new one.
    const same = previous !== null && previous.identity === identity;
    const base = same && previous !== null ? previous : { ...empty_memory, identity };
    const status_ok = input.status !== null && binding !== null && input.status.board_id === binding.board_id
        && (snapshot === null || input.status.generation === snapshot.generation);
    const status = status_ok ? input.status : null;
    const status_fresh = status !== null && is_fresh(status.arrived_ms, now_ms);

    let memory = base;
    const accepted = snapshot !== null && binding !== null && snapshot.snapshot_id > memory.accepted_snapshot_id;
    const snapshot_fresh = snapshot !== null && binding !== null && is_fresh(input.snapshot?.arrived_ms, now_ms)
        && snapshot.snapshot_id >= memory.accepted_snapshot_id;

    let is_moving_now = false;
    const spindle_rpm: Record<string, number> = {};
    if (snapshot !== null && accepted && snapshot.machine !== null) {
        const joints = snapshot.machine.joint_values;
        const elapsed = memory.last_sim_time_us === null ? null : snapshot.machine.sim_time_us - memory.last_sim_time_us;
        is_moving_now = joints_moved(memory.last_joint_values, joints, elapsed);
        memory = {
            ...memory, accepted_snapshot_id: snapshot.snapshot_id, last_sim_time_us: snapshot.machine.sim_time_us,
            last_joint_values: [...joints],
        };
    }
    const machine = snapshot_fresh ? snapshot?.machine : null;
    const axes = new Map(machine?.axes.map(axis => [axis.axis_id, axis]));
    const actuators = new Map(machine?.actuators.map(motor => [JSON.stringify([motor.board_id, motor.actuator]), motor]));
    const peripherals = new Map(machine?.peripherals.map(source => [source.peripheral_id, source]));
    const processing = machine?.peripherals.some(p => p.is_on && ['laser', 'extruder', 'spindle'].includes(p.kind));
    if (snapshot?.machine && snapshot_fresh) {
        for (const peripheral of snapshot.machine.peripherals) {
            if (peripheral.kind !== 'spindle') continue;
            spindle_rpm[peripheral.peripheral_id] = peripheral.value;
            // The simulated coast is exponential. Use the same stopped display threshold as the rotor.
            if (Math.abs(peripheral.value) >= 1 || (peripheral.is_on && peripheral.value !== 0)) is_moving_now = true;
        }
    }
    if (is_moving_now) memory = { ...memory, last_motion_ms: now_ms };
    const is_moving = memory.last_motion_ms !== null && now_ms - memory.last_motion_ms <= MOTION_QUIET_MS;

    // A recorded entry into Held outlives the hold. Live playback state below owns its lamp.
    const warnings = snapshot_fresh ? snapshot?.warnings?.filter(warning => !warning.is_unsupported_notice && warning.code !== 'FLOW_HELD') ?? [] : [];
    const problem = warnings.find(warning => warning.severity === 'problem');
    const caution = item.caution ?? warnings.find(warning => warning.severity === 'caution')?.message;
    const alarm_text = status_fresh && status.report.state === 'Alarm' ? 'Alarm' : null;
    if (alarm_text !== null) memory = { ...memory, last_alarm: { text: alarm_text, at_ms: now_ms } };
    else if (status_fresh && status.report.state !== 'Alarm') memory = { ...memory, last_alarm: null };

    const session_state = snapshot?.session.state ?? null;
    const has_live_data = snapshot_fresh || status_fresh;
    const is_held_by_firmware = status_fresh && /^Hold/.test(status.report.state);
    const is_job_active = status_fresh && status.report.job !== null && status.report.state === 'Run';
    let phase: MachinePhase;
    let label: string;
    let detail: string | null = null;

    if (!item.is_powered && !item.is_power_requested) {
        phase = 'off'; label = 'Off';
    } else if (session_state === 'failed' || alarm_text !== null || problem) {
        phase = 'fault'; label = 'Fault';
        detail = problem?.message ?? alarm_text ?? 'The simulation session failed';
    } else if (binding === null || (session_state === null && !has_live_data && item.is_power_requested)
        || session_state === 'starting' || session_state === 'waiting_for_board'
        || session_state === 'board_restarting' || session_state === 'recovering') {
        phase = 'starting';
        label = session_state === 'board_restarting' || session_state === 'recovering' ? 'Reconnecting' : 'Starting';
    } else if (session_state === 'finished' || !has_live_data || (memory.last_alarm !== null && !status_fresh)) {
        phase = 'no_data'; label = 'No live data';
        if (memory.last_alarm !== null) detail = 'Last alarm · connection lost';
    } else if (snapshot?.session.is_paused === true || is_held_by_firmware || session_state === 'held') {
        const is_explicit = snapshot?.session.is_paused === true || is_held_by_firmware;
        phase = is_explicit ? 'paused' : 'waiting';
        label = is_explicit ? 'Paused' : 'Waiting';
        detail = snapshot?.session.hold_causes.join(', ') || null;
    } else if (caution) {
        phase = 'caution'; label = 'Caution'; detail = caution;
    } else if (is_moving || is_job_active || processing) {
        phase = 'running'; label = 'Running';
    } else {
        phase = 'ready'; label = 'Ready';
    }

    const can_command = (phase === 'ready' || phase === 'running' || phase === 'paused' || phase === 'caution') && status_fresh;
    const percent = status_fresh ? status.report.override_percent : null;
    const feed_override = can_command && percent !== null
        ? { is_available: true, reason: null, percent }
        : { is_available: false, percent, reason: phase === 'off' ? 'Switched off'
            : !status_fresh ? 'No fresh status from the board' : percent === null ? 'The board reported no feed override' : 'The machine is not ready' };

    return {
        identity, phase, label, detail, is_snapshot_fresh: snapshot_fresh, is_status_fresh: status_fresh, is_moving,
        axes, actuators, peripherals, spindle_rpm, feed_override, spindle_override: SPINDLE_OVERRIDE_UNSUPPORTED, memory,
    };
}
