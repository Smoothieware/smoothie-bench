// External
import { provide, type InjectionKey } from 'vue';

// Ours
import type { JointKind, Snapshot } from '@shared-types/generated';
import type { Cue } from '../sound/cues';
import type { MachineSample } from '../sound/machine_sounds';
import { HOLD_MS, machine_events, machine_loops } from '../sound/machine_sounds';
import type { LoopSpec } from '../sound/player';
import { live_pace, type PaceView } from './held_simulation';

interface Reading {
    at: number;
    /** When the machine's own clock last moved. */
    advanced_at: number;
    session: string;
    previous: MachineSample | null;
    generation: number;
    position: [number, number, number] | null;
    pace: PaceView;
    loops: LoopSpec[];
}

/** Children can read the latest matching session without retaining the room or firing another request. */
export const room_telemetry: InjectionKey<(session: string) => Pick<Reading, 'position' | 'pace'> | null> = Symbol('room telemetry');

/** A delayed reply should never leave a motor sounding indefinitely. */
export function provide_room_telemetry() {
    const samples = new Map<string, Reading>();
    provide(room_telemetry, session => {
        for (const sample of samples.values()) if (sample.session === session) return sample;
        return null;
    });

    /** Keep the previous pose only within one simulator generation. */
    function record(item: string, observation: { session: string; snapshot: Snapshot }, joint_kinds?: readonly JointKind[]): Cue[] {
        const { session, snapshot } = observation;
        const { machine, sim_time_us, generation } = snapshot;
        const old = samples.get(item);
        const running = !snapshot.session.is_paused && snapshot.session.state === 'running';
        const previous = running && old?.session === session && old.generation === generation ? old.previous : null;
        const next = machine ? { machine, sim_time_us, joint_kinds } : null;
        const axes = machine?.axes ?? [];
        const now = performance.now();
        const is_still = previous !== null && previous.sim_time_us === sim_time_us;
        const advanced_at = is_still ? old!.advanced_at : now;
        const audible = (next: MachineSample): LoopSpec[] => {
            if (is_still && now - advanced_at < HOLD_MS) return old!.loops;
            return (previous === null ? [] : machine_loops(previous, next)).map(loop => ({ ...loop, id: `${item}:${loop.id}` }));
        };
        samples.set(item, {
            at: now, advanced_at, session, generation, previous: running ? next : null,
            position: axes[0] && axes[1] && axes[2] ? [axes[0].position, axes[1].position, axes[2].position] : null,
            pace: live_pace(snapshot),
            loops: next && running
                ? audible(next) : [],
        });
        const delta = sim_time_us - (previous?.sim_time_us ?? sim_time_us);
        return previous && next && delta > 0 && delta <= 2_000_000 ? machine_events(previous, next) : [];
    }

    /** Retire removed and disconnected sessions, and return the next live-reading deadline. */
    function live(sessions: ReadonlyMap<string, string>, now: number): { readings: Map<string, LoopSpec[]>; expires_at: number } {
        const readings = new Map<string, LoopSpec[]>();
        let expires_at = Infinity;
        for (const [id, sample] of samples) {
            const expires = sample.at + 2000;
            if (sessions.get(id) !== sample.session || expires <= now) samples.delete(id);
            else {
                readings.set(id, sample.loops);
                expires_at = Math.min(expires_at, expires);
            }
        }
        return { readings, expires_at };
    }

    return { record, live, drop: (item: string) => samples.delete(item), clear: () => samples.clear() };
}
