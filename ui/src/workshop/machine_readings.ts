// External
import { provide, type InjectionKey } from 'vue';

// Ours
import type { Snapshot } from '@shared-types/generated';
import {
    OBSERVATION_LIFETIME_MS, reduce_machine_reading, type ItemFacts, type MachineReading, type ReadingBinding, type ReadingMemory, type SnapshotObservation,
    type StatusObservation,
} from './machine_reading';
import type { StatusReport } from './status_report';

/** Sink the board links use to report what the firmware said. Absent outside the workshop, so a link works without it. */
export interface StatusSink {
    observe_status(input: { board_id: string; session_id: string; report: StatusReport }): void;
}

export const status_sink: InjectionKey<StatusSink> = Symbol('machine status sink');

interface Latest {
    snapshot: SnapshotObservation | null;
    status: { observation: StatusObservation; session_id: string } | null;
    memory: ReadingMemory | null;
}

/**
 * Holds the newest simulator snapshot and firmware status per workshop machine and evaluates the one shared reading.
 * It stores numbers and plain objects only; the scene, the sound mixer and the laptop monitor read from it.
 */
export class MachineReadings implements StatusSink {
    private readonly latest = new Map<string, Latest>();
    /** Newest firmware status per board, with the snapshot generation that was current when it arrived. */
    private readonly statuses = new Map<string, { observation: StatusObservation; session_id: string }>();
    private readonly generations = new Map<string, number>();

    public constructor(private readonly clock: () => number = () => performance.now()) {}

    /** The firmware answered a status request on this board's link. */
    public observe_status(input: { board_id: string; session_id: string; report: StatusReport }): void {
        const generation = this.generations.get(input.session_id) ?? 0;
        this.statuses.set(input.board_id, {
            session_id: input.session_id, observation: { report: input.report, arrived_ms: this.clock(), board_id: input.board_id, generation },
        });
    }

    /** A snapshot arrived for the machine item. */
    public observe_snapshot(item_id: string, session_id: string, snapshot: Snapshot): void {
        this.generations.set(session_id, snapshot.generation);
        const entry = this.latest.get(item_id) ?? { snapshot: null, status: null, memory: null };
        entry.snapshot = { snapshot, arrived_ms: this.clock() };
        this.latest.set(item_id, entry);
    }

    /** What the monitor shows besides the reading: the newest snapshot of this session with its age, and a fresh firmware report. */
    public live(item_id: string, binding: ReadingBinding | null): { snapshot: { value: Snapshot; age_ms: number } | null; report: StatusReport | null } {
        if (binding === null) return { snapshot: null, report: null };
        const seen = this.generations.has(binding.session_id) ? this.latest.get(item_id)?.snapshot ?? null : null;
        const status = this.statuses.get(binding.board_id);
        const is_fresh = status !== undefined && status.session_id === binding.session_id && this.clock() - status.observation.arrived_ms <= OBSERVATION_LIFETIME_MS;
        return {
            snapshot: seen === null ? null : { value: seen.snapshot, age_ms: this.clock() - seen.arrived_ms },
            report: is_fresh ? status.observation.report : null,
        };
    }

    /** Evaluates the reading now. With no binding (no session yet) only the workshop facts speak. */
    public evaluate(item_id: string, binding: ReadingBinding | null, item: ItemFacts): MachineReading {
        const entry = this.latest.get(item_id) ?? { snapshot: null, status: null, memory: null };
        const bound = binding !== null && entry.snapshot !== null && this.generations.has(binding.session_id);
        const status = binding === null ? null : this.statuses.get(binding.board_id);
        const reading = reduce_machine_reading({
            binding, item, now_ms: this.clock(), memory: entry.memory,
            snapshot: bound ? entry.snapshot : null,
            status: status !== undefined && status !== null && status.session_id === binding?.session_id ? status.observation : null,
        });
        entry.memory = reading.memory;
        this.latest.set(item_id, entry);
        return reading;
    }

    /** Forget a machine that was removed or whose board changed. */
    public drop(item_id: string): void {
        this.latest.delete(item_id);
    }
}

/** Provides one registry to the workshop subtree and returns it. */
export function provide_machine_readings(): MachineReadings {
    const readings = new MachineReadings();
    provide(status_sink, readings);
    return readings;
}
