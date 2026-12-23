// Ours
import type { MachineSample } from './machine_sounds';
import type { BodyResonance, LoopSpec, PartialStack } from './player';

/*
 * The sound of a stepper on a Trinamic driver in spreadCycle mode, which is how Smoothie runs its TMC2660 and TMC2590.
 * Levels come from spectra of three public recordings (youtube.com/watch?v=ID): kPX6UlxPLYU, a bare motor on a TMC2660;
 * VBkWPap7X8k, a printer on TMC2209 drivers, second half; A7GWkTTyzW0, another one stepping through nine speeds. They
 * show tones locked to the full-step rate, weaker ones between, and fixed frame resonances that the tones pass through
 * as the speed changes. Where the machines disagree (the fourth multiple is loud on one only) the level is a compromise.
 */

/** Pulses per full step. Machine definitions use the usual 1/16 steps per unit (80 for a belt), and snapshots do not carry the setting. */
export const MICROSTEPS = 16;
/** The tones sit on eighths of the full-step rate, so the waveform repeats once every eight full steps. */
export const STEPS_PER_CYCLE = 8;

/** Level in dB of each tone, by its multiple of the full-step rate, before the frame colours it. */
const MEASURED_DB: readonly (readonly [number, number])[] = [
    [0.25, -13], [0.5, -13], [0.75, -9], [1, 0], [1.25, -18], [1.5, -13], [1.75, -19], [2, -13], [2.25, -13],
    [2.5, -22], [3, -14], [3.5, -24], [4, -5], [5, -20], [6, -21], [8, -15],
    // The microstep rate itself, heard as a faint pair either side of it.
    [MICROSTEPS - 1 / STEPS_PER_CYCLE, -16], [MICROSTEPS + 1 / STEPS_PER_CYCLE, -16],
];

/** The motor's waveform, scaled to an RMS of one. */
export const STEPPER_PARTIALS: PartialStack = (() => {
    const amplitudes = MEASURED_DB.map(([multiple, level]) => ({ order: Math.round(multiple * STEPS_PER_CYCLE), amplitude: 10 ** (level / 20) }));
    const rms = Math.sqrt(amplitudes.reduce((sum, { amplitude }) => sum + amplitude ** 2 / 2, 0));
    return amplitudes.map(({ order, amplitude }) => ({ order, amplitude: amplitude / rms }));
})();

/** Where the frame rings, whatever the speed. */
export const FRAME_BODY: readonly BodyResonance[] = [{ hz: 312, gain_db: 8, q: 2.2 }, { hz: 2385, gain_db: 7.7, q: 1.5 }];

/** Below this many full steps per second a steady motor is not heard. */
const SLOWEST_HZ = 4;
/** From this rate on a motor is at full loudness. */
const FULL_LOUDNESS_HZ = 200;
/** Beyond this rate the motor loses torque, and loudness with it. */
const FADING_HZ = 1000;
/** Full steps per second of an ordinary jog, for a move too short for its speed to be measured. */
const SHORT_MOVE_HZ = 250;
const SHORTEST_BURST_S = 0.025;
const GAIN = 0.011;

/** How loud a motor is at this rate. */
function loudness(full_step_hz: number): number {
    return GAIN * (0.4 + 0.6 * Math.min(1, full_step_hz / FULL_LOUDNESS_HZ)) * Math.min(1, FADING_HZ / full_step_hz);
}

/** A motor turning at this many full steps per second. */
export function motor_loop(id: string, full_step_hz: number): LoopSpec {
    return {
        id, group: 'motors', hz: full_step_hz / STEPS_PER_CYCLE, wave: STEPPER_PARTIALS,
        gain: full_step_hz < SLOWEST_HZ ? 0 : loudness(full_step_hz),
        hiss_hz: 450, hiss_gain: 0.006, body: FRAME_BODY, ramp: { glide_s: 0.07, rest_ratio: 0.3 },
    };
}

/** One voice per motor that stepped between two samples, pitched by its own pulse rate. */
export function stepper_loops(previous: MachineSample, next: MachineSample): LoopSpec[] {
    const seconds = (next.sim_time_us - previous.sim_time_us) / 1e6;
    if (!Number.isFinite(seconds) || seconds <= 0 || seconds > 2) return [];
    const key = (motor: { board_id: string; actuator: number }): string => `${motor.board_id}:${motor.actuator}`;
    const before = new Map((previous.machine.actuators ?? []).map(motor => [key(motor), motor]));
    return (next.machine.actuators ?? []).flatMap(motor => {
        const last = before.get(key(motor));
        if (!last) return [];
        // Check each counter: a reset in one direction must not be masked by travel in the other.
        const forward = motor.forward_total - last.forward_total;
        const backward = motor.backward_total - last.backward_total;
        if (forward < 0 || backward < 0) return [];
        const full_step_hz = (forward + backward) / seconds / MICROSTEPS;
        if (!Number.isFinite(full_step_hz) || full_step_hz <= 0) return [];
        // A step of the pendant is over long before the next sample. Its average rate would be a rumble, so a motor that
        // was at rest runs its steps at jog speed and then stops; if it is still moving, the next sample tells its speed.
        const onset = full_step_hz < SHORT_MOVE_HZ
            ? { onset: { hz: SHORT_MOVE_HZ / STEPS_PER_CYCLE, gain: loudness(SHORT_MOVE_HZ), seconds: Math.max(SHORTEST_BURST_S, full_step_hz * seconds / SHORT_MOVE_HZ) } }
            : {};
        return [{ ...motor_loop(`motor-${key(motor)}`, full_step_hz), ...onset }];
    });
}
