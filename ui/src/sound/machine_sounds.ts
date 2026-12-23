// Ours
import type { JointKind, MachineStateView, PeripheralView } from '@shared-types/generated';
import type { Cue, SoundGroup } from './cues';
import type { LoopSpec } from './player';
import { motor_loop, stepper_loops } from './stepper_voice';

/** One observation of a running machine. */
export interface MachineSample {
    machine: MachineStateView;
    sim_time_us: number;
    joint_kinds?: readonly JointKind[];
}

/** How long a machine whose clock stands still keeps its sound: the simulator pauses for a moment whenever it waits for its turn. */
export const HOLD_MS = 700;

const loop = (id: string, hz: number, wave: OscillatorType | null, gain: number, hiss_hz: number | null = null, hiss_gain = 0, group: SoundGroup = 'impacts'): LoopSpec => ({ id, group, hz, wave, gain, hiss_hz, hiss_gain });

/** The continuous sound a peripheral makes while it works, or null. */
function peripheral_loop({ is_on, peripheral_id: id, kind, value }: Pick<PeripheralView, 'is_on' | 'peripheral_id' | 'kind' | 'value'>): LoopSpec | null {
    if (!Number.isFinite(value)) return null;
    if (kind === 'spindle' && value >= 1) {
        const coast_gain = Math.min(1, value / 600);
        return loop(id, Math.min(900, 70 + value / 40), 'sawtooth', 0.025 * coast_gain, Math.min(6000, 600 + value / 5), 0.02 * coast_gain, 'tools');
    }
    if (!is_on) return null;
    if (kind === 'laser') return loop(id, 1900, 'square', 0.006, 5200, 0.02, 'tools');
    if (kind === 'fan') return loop(id, 90, null, 0, 700 + 900 * Math.min(1, value), 0.012 + 0.014 * Math.min(1, value), 'fans');
    if (kind === 'extruder') return loop(id, 130, 'triangle', 0.025, null, 0, 'tools');
    if (kind === 'gripper') return loop(id, 110, 'sawtooth', 0.012, 2400, 0.012, 'tools');
    return null;
}

const working = (kind: PeripheralView['kind'], value: number): LoopSpec[] => [peripheral_loop({ is_on: true, peripheral_id: `sample-${kind}`, kind, value })].filter(found => found !== null);

/** What each kind of continuous sound is like, for trying its volume without a running machine. */
export const LOOP_SAMPLES: Partial<Record<SoundGroup, readonly LoopSpec[]>> = {
    motors: [motor_loop('sample-motor', 400)],
    tools: working('spindle', 12_000),
    fans: working('fan', 1),
    impacts: [loop('sample-rattle', 130, 'sawtooth', 0.07, 1950, 0.05)],
};

/** The loops that should be audible after this pair of samples. */
export function machine_loops(previous: MachineSample | null, next: MachineSample): LoopSpec[] {
    const loops = next.machine.peripherals.map(peripheral_loop).filter((value): value is LoopSpec => value !== null);
    const impact = next.machine.frame_impact_us;
    if (impact != null && next.sim_time_us >= impact && next.sim_time_us - impact < 320_000) {
        const { peripherals, axes, impact_servo } = next.machine;
        const has = (kind: string): boolean => peripherals.some(p => p.kind === kind);
        // Synthetic resonance: a heavy screw table knocks lower than a light belt carriage.
        const resonance = has('spindle') ? 65 : has('extruder') ? 137 : has('laser') ? 162 : has('gripper') ? 184 : 119;
        const span = Math.max(100, ...axes.map(a => a.max - a.min));
        const fundamental = resonance * Math.pow(300 / span, 0.18);
        const age = (next.sim_time_us - impact) / 1e6;
        const onset = previous?.machine.frame_impact_us;
        const strike = onset == null || impact - onset > 320_000 || previous?.machine.impact_joint !== next.machine.impact_joint;
        if (strike || impact_servo) {
            const decay = Math.exp(-age * 20);
            loops.push(loop('frame-knock', fundamental * 1.6, 'triangle', 0.15 * decay, fundamental * 14, 0.09 * decay));
            loops.push(loop('frame-ring', fundamental * 6.3, 'sine', 0.04 * decay));
        }
        // Only open-loop motors continue chattering. Blocked commands still increment pulse counters.
        if (!impact_servo) {
            const dt = previous ? (next.sim_time_us - previous.sim_time_us) / 1e6 : 0;
            const pulses = next.machine.actuators?.reduce((sum, a, i) => {
                const before = previous?.machine.actuators?.[i];
                return sum + (before ? Math.abs(a.steps - before.steps) : 0);
            }, 0) ?? 0;
            const rate = dt > 0 ? Math.min(1, pulses / dt / 12000) : 0;
            const hz = fundamental * (1 + rate * 0.45);
            const gain = Math.exp(-age * 11);
            loops.push(loop('frame-rattle', hz, 'sawtooth', 0.07 * gain, hz * 15, (0.03 + rate * 0.04) * gain));
            loops.push(loop('frame-buzz', hz * 1.16, 'sawtooth', 0.055 * gain));
        }
    }
    if (previous !== null && previous.machine.pose_valid !== false && next.machine.pose_valid !== false) {
        loops.push(...stepper_loops(previous, next));
        if ((next.machine.actuators?.length ?? 0) === 0) {
            const seconds = (next.sim_time_us - previous.sim_time_us) / 1e6;
            if (Number.isFinite(seconds) && seconds > 0 && seconds <= 2) {
                for (const [index, kind] of (next.joint_kinds ?? []).entries()) {
                    if (kind === 'fixed') continue;
                    const speed = Math.abs((next.machine.joint_values[index] ?? NaN) - (previous.machine.joint_values[index] ?? NaN)) / seconds;
                    if (Number.isFinite(speed) && speed > 0) loops.push(motor_loop(`joint-${kind}-${index}`, speed * (kind === 'revolute' ? 200 / 360 : 5)));
                }
            }
        }
    }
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
    const was_triggered = new Set([...(old.endstops ?? []), ...(old.probes ?? [])].filter(sensor => sensor.triggered).map(sensor => sensor.id));
    if (now.probes?.some(sensor => sensor.triggered && !was_triggered.has(sensor.id))) cues.add('probe');
    if (now.endstops?.some(sensor => sensor.triggered && !was_triggered.has(sensor.id))) cues.add('endstop');
    const is_homed = (machine: MachineStateView): boolean => machine.axes.length > 0 && machine.axes.every(axis => axis.homed);
    if (is_homed(now) && !is_homed(old)) cues.add('home');
    if (old.tool?.active_tool !== now.tool?.active_tool) cues.add('tool_change');
    for (const peripheral of now.peripherals) {
        const before = old.peripherals.find(candidate => candidate.peripheral_id === peripheral.peripheral_id);
        const cue = before === undefined ? null : change_cue(before, peripheral);
        if (cue !== null) cues.add(cue);
    }
    return [...cues];
}
