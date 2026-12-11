// External
import { defineStore } from 'pinia';
import { computed, onScopeDispose, shallowRef } from 'vue';

// Ours
import type { MachineDefinition, PeripheralView, SensorView, Snapshot } from '@shared-types/generated';
import { format_axis_positions, format_point, heaters, spindles } from '../format/format';

/** DOM telemetry can update independently of the 30 Hz interpolation stream. */
export const READOUT_INTERVAL_MS = 100;

/** One endstop or probe lamp. */
export interface SensorLamp {
    /** Sensor id. */
    id: string;
    /** `endstop` or `probe`. */
    kind: 'endstop' | 'probe';
    /** Whether it is triggered. */
    is_triggered: boolean;
}

/** One axis row of the position readout. */
export interface AxisRow {
    /** Axis letter. */
    axis_id: string;
    /** Bench position (mm or degrees). */
    position: number;
    /** Firmware position. */
    firmware_position: number;
    /** Whether the axis is homed. */
    is_homed: boolean;
}

/** Endstop and probe lamps of a snapshot. */
export function sensor_lamps(endstops: readonly SensorView[], probes: readonly SensorView[]): SensorLamp[] {
    return [
        ...endstops.map(s => ({ id: s.id, kind: 'endstop' as const, is_triggered: s.triggered })),
        ...probes.map(s => ({ id: s.id, kind: 'probe' as const, is_triggered: s.triggered })),
    ];
}

/**
 * Machine definition and the latest snapshot of the live session. Snapshots are kept in `shallowRef`
 * (replaced whole, never deep-reactive); every view is a `computed`.
 */
export const use_machine_store = defineStore('machine', () => {
    const definition = shallowRef<MachineDefinition | null>(null);
    const snapshot = shallowRef<Snapshot | null>(null);
    const readout_snapshot = shallowRef<Snapshot | null>(null);
    const received_ms = shallowRef<number>(0);
    let readout_timer: ReturnType<typeof setTimeout> | null = null;
    let readout_at_ms = -Infinity;

    const machine = computed(() => snapshot.value?.machine ?? null);
    const readout_machine = computed(() => readout_snapshot.value?.machine ?? null);
    const snapshot_id = computed(() => snapshot.value?.snapshot_id ?? null);
    const axis_rows = computed<AxisRow[]>(() => (readout_machine.value?.axes ?? []).map(axis => ({
        axis_id: axis.axis_id,
        position: axis.position,
        firmware_position: axis.firmware_position,
        is_homed: axis.homed,
    })));
    const axis_positions_text = computed(() => format_axis_positions(readout_machine.value?.axes ?? []));
    const tool_tip = computed<number[] | null>(() => machine.value === null ? null : [...machine.value.tool.tip_mm]);
    const tool_position_text = computed(() => format_point(readout_machine.value?.tool.tip_mm ?? null));
    const active_tool = computed(() => readout_machine.value?.tool.active_tool ?? null);
    const joint_values = computed<number[]>(() => [...(machine.value?.joint_values ?? [])]);
    const is_pose_valid = computed(() => readout_machine.value?.pose_valid ?? true);
    const spindle_views = computed<PeripheralView[]>(() => spindles(readout_machine.value?.peripherals ?? []));
    const heater_views = computed<PeripheralView[]>(() => heaters(readout_machine.value?.peripherals ?? []));
    const lamps = computed(() => sensor_lamps(readout_machine.value?.endstops ?? [], readout_machine.value?.probes ?? []));
    const are_all_homed = computed(() => axis_rows.value.length > 0 && axis_rows.value.every(a => a.is_homed));
    const joint_kinds = computed(() => (definition.value?.tree.joints ?? []).map(j => j.kind));

    /** Replaces the definition (a new machine or a reload). */
    function set_definition(value: MachineDefinition | null): void {
        definition.value = value;
    }

    /** Cancels a trailing display publication when the session changes or the store is disposed. */
    function cancel_readout(): void {
        if (readout_timer !== null) clearTimeout(readout_timer);
        readout_timer = null;
    }

    /** Publishes the current display sample and anchors the time of its next update. */
    function publish_readout(now_ms: number): void {
        cancel_readout();
        readout_snapshot.value = snapshot.value;
        readout_at_ms = now_ms;
    }

    /** Accepts a snapshot; older snapshots of the same generation are ignored. */
    function apply_snapshot(value: Snapshot, now_ms: number, is_authoritative = false): boolean {
        const current = snapshot.value;
        if (!is_authoritative && current !== null && current.generation === value.generation && value.snapshot_id <= current.snapshot_id) {
            return false;
        }
        snapshot.value = value;
        received_ms.value = now_ms;
        const delay = readout_at_ms + READOUT_INTERVAL_MS - now_ms;
        if (is_authoritative || current?.generation !== value.generation || delay <= 0) {
            publish_readout(now_ms);
        } else if (readout_timer === null) {
            readout_timer = setTimeout(() => publish_readout(performance.now()), delay);
        }
        return true;
    }

    /** Forgets everything (session closed). */
    function clear(): void {
        definition.value = null;
        snapshot.value = null;
        received_ms.value = 0;
        publish_readout(-Infinity);
    }

    onScopeDispose(cancel_readout);
    return {
        definition, snapshot, readout_snapshot, received_ms, machine, snapshot_id, axis_rows, axis_positions_text, tool_tip,
        tool_position_text, active_tool, joint_values, is_pose_valid, spindle_views, heater_views, lamps,
        are_all_homed, joint_kinds, set_definition, apply_snapshot, clear,
    };
});
