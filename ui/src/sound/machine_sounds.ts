// Ours
import type { MachineStateView, PeripheralView } from '@shared-types/generated';
import type { Cue } from './cues';
import type { LoopSpec } from './player';

/** One observation of a running machine. */
export interface MachineSample {
    machine: MachineStateView;
    sim_time_us: number;
}

const loop = (id: string, hz: number, wave: OscillatorType | null, gain: number, hiss_hz: number | null = null, hiss_gain = 0): LoopSpec => ({ id, hz, wave, gain, hiss_hz, hiss_gain });

/** The continuous sound a peripheral makes while it works, or null. */
function peripheral_loop(peripheral: PeripheralView): LoopSpec | null {
    if (!peripheral.is_on) return null;
    const id = peripheral.peripheral_id;
    const value = peripheral.value;
    if (peripheral.kind === 'spindle' && value > 0) return loop(id, Math.min(900, 70 + value / 40), 'sawtooth', 0.025, Math.min(6000, 600 + value / 5), 0.02);
    if (peripheral.kind === 'laser') return loop(id, 1900, 'square', 0.006, 5200, 0.02);
    if (peripheral.kind === 'fan') return loop(id, 90, null, 0, 700 + 900 * Math.min(1, value), 0.012 + 0.014 * Math.min(1, value));
    if (peripheral.kind === 'extruder') return loop(id, 130, 'triangle', 0.025);
    if (peripheral.kind === 'gripper') return loop(id, 110, 'sawtooth', 0.012, 2400, 0.012);
    return null;
}

/** How fast the axes moved between two samples, in machine units per second of simulated time. */
function speed(previous: MachineSample, next: MachineSample): number {
    const seconds = (next.sim_time_us - previous.sim_time_us) / 1e6;
    if (seconds <= 0 || seconds > 2) return 0;
    const before = new Map(previous.machine.axes.map(axis => [axis.axis_id, axis.position]));
    return Math.hypot(...next.machine.axes.map(axis => axis.position - (before.get(axis.axis_id) ?? axis.position))) / seconds;
}

/** The loops that should be audible after this pair of samples. */
export function machine_loops(previous: MachineSample | null, next: MachineSample): LoopSpec[] {
    const loops = next.machine.peripherals.map(peripheral_loop).filter((value): value is LoopSpec => value !== null);
    const moving = previous === null ? 0 : speed(previous, next);
    // Stepper whine: faster travel, higher note.
    if (moving > 0.05) loops.push(loop('motion', Math.min(1100, 110 + moving * 6), 'triangle', 0.035));
    return loops;
}

/** The target temperature of a heater, when its detail states one. */
function target_of(peripheral: PeripheralView): number | null {
    const target = Number(/target=([\d.]+)/.exec(peripheral.detail)?.[1] ?? Number.NaN);
    return Number.isFinite(target) && target > 0 ? target : null;
}

/** The one-off sound of a peripheral changing, or null. */
function change_cue(before: PeripheralView, after: PeripheralView): Cue | null {
    if (after.kind === 'relay' && before.is_on !== after.is_on) return 'relay';
    if (after.kind === 'gripper' && before.is_on !== after.is_on) return 'air';
    if (after.kind === 'tool_changer') {
        if (after.detail.includes('dropped=') && !before.detail.includes('dropped=')) return 'crash';
        return before.is_on !== after.is_on ? 'air' : null;
    }
    if (after.kind === 'servo' && Math.abs(after.value - before.value) > 1) return 'servo';
    if (after.kind === 'feeder' && after.value > before.value) return 'feeder';
    if (after.kind === 'heater') {
        const target = target_of(after);
        return target !== null && before.value < target - 2 && after.value >= target - 2 ? 'temperature' : null;
    }
    return null;
}

/** The one-off sounds of what changed between two samples of the same machine. */
export function machine_events(previous: MachineSample, next: MachineSample): Cue[] {
    const cues = new Set<Cue>();
    const old = previous.machine;
    const now = next.machine;
    const was_triggered = new Set([...old.endstops, ...old.probes].filter(sensor => sensor.triggered).map(sensor => sensor.id));
    if (now.probes.some(sensor => sensor.triggered && !was_triggered.has(sensor.id))) cues.add('probe');
    if (now.endstops.some(sensor => sensor.triggered && !was_triggered.has(sensor.id))) cues.add('endstop');
    const is_homed = (machine: MachineStateView): boolean => machine.axes.length > 0 && machine.axes.every(axis => axis.homed);
    if (is_homed(now) && !is_homed(old)) cues.add('home');
    if (old.tool.active_tool !== now.tool.active_tool) cues.add('tool_change');
    for (const peripheral of now.peripherals) {
        const before = old.peripherals.find(candidate => candidate.peripheral_id === peripheral.peripheral_id);
        const cue = before === undefined ? null : change_cue(before, peripheral);
        if (cue !== null) cues.add(cue);
    }
    return [...cues];
}
