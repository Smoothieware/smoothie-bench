/** The laptop's machine monitor: one row per machine, published by the room's own machine reader. It reads nothing by itself. */

// External
import { inject, provide, shallowReactive, shallowRef } from 'vue';
import type { InjectionKey } from 'vue';

// Ours
import type { BoardView, Item, Snapshot, Workshop } from '@shared-types/generated';
import { OBSERVATION_LIFETIME_MS } from './machine_reading';
import type { MachinePhase, MachineReading } from './machine_reading';
import { slot_index } from './links';
import type { StatusReport } from './status_report';

/** Shortest time between two updates of one row. */
const ROW_PERIOD_MS = 250;

/** What the monitor shows of one machine. */
export interface MonitorRow {
    item_id: string;
    name: string;
    bench: string;
    /** Place in the row of benches; machines that stand nowhere come last. */
    bench_index: number;
    phase: MachinePhase;
    label: string;
    detail: string | null;
    /** When the machine last sent anything, in wall-clock milliseconds; null when it has not since it was switched on. */
    updated_at_ms: number | null;
    tool: string | null;
    /** The most useful live number in words: spindle speed or a temperature. */
    quantity: string | null;
    /** Progress the firmware itself reported. */
    job_percent: number | null;
    board_id: string | null;
    board_state: string | null;
    session_id: string | null;
}

/** Everything one row is made of. */
export interface MonitorFacts {
    item: Item;
    workshop: Workshop | null;
    reading: MachineReading;
    board_id: string | null;
    board: BoardView | null;
    snapshot: { value: Snapshot; at_ms: number } | null;
    /** A fresh firmware status report. */
    report: StatusReport | null;
}

const UNHEARD_FIRMWARE = 'Whether a job is on hold is not known: no control app or pendant is connected to this machine.';
const ATTENTION: ReadonlySet<MachinePhase> = new Set(['fault', 'caution', 'no_data']);
const STOPPED_BOARD: ReadonlySet<string> = new Set(['crashed', 'failed', 'stopped']);

/** Whether a machine needs somebody to look at it. */
export function needs_attention(row: MonitorRow): boolean {
    return ATTENTION.has(row.phase) || (row.phase === 'starting' && row.board_state !== null && STOPPED_BOARD.has(row.board_state));
}

/** Why a machine that is switched on has no live data. */
function missing_board(facts: MonitorFacts): string | null {
    if (facts.reading.phase === 'off') return null;
    if (facts.board_id === null) return 'No board is wired to this machine';
    if (facts.board === null) return `Board ${facts.board_id} is not in the board list yet`;
    return facts.board.session_id === null ? `Board ${facts.board_id} is ${facts.board.status.state}, its simulation has not started` : null;
}

/** The number that says most about a machine at work. */
function live_quantity(snapshot: Snapshot, report: StatusReport | null): string | null {
    const peripherals = snapshot.machine?.peripherals ?? [];
    const spindle = peripherals.find(one => one.kind === 'spindle');
    if (spindle !== undefined) return `${Math.round(spindle.value)} rpm`;
    const heat = report?.temperatures[0];
    if (heat !== undefined) return `${heat.name} ${heat.current_c.toFixed(0)} / ${heat.target_c.toFixed(0)} °C`;
    const heater = peripherals.find(one => one.kind === 'heater');
    if (heater?.heater) {
        const { actual_c, target_c } = heater.heater;
        if (actual_c === null) return null;
        return heater.peripheral_id + ' ' + actual_c.toFixed(0) + (target_c === null ? '' : ' / ' + target_c.toFixed(0)) + ' °C';
    }
    return heater === undefined ? null : `${heater.peripheral_id} ${heater.value.toFixed(0)} °C`;
}

/**
 * The state in words. Only an open control app or pendant hears the firmware, so without one a standing machine is not called
 * ready: its job may be on hold. A caution says as well whether the machine moves.
 */
export function state_words(reading: Pick<MachineReading, 'phase' | 'label' | 'detail' | 'is_moving' | 'is_status_fresh'>): Pick<MonitorRow, 'label' | 'detail'> {
    const motion = reading.is_moving ? 'moving' : 'standing still';
    if (reading.phase === 'caution') return { label: `Caution · ${motion}`, detail: reading.detail };
    if (reading.phase === 'ready' && !reading.is_status_fresh) return { label: 'Standing still', detail: UNHEARD_FIRMWARE };
    return { label: reading.label, detail: reading.detail };
}

/** Makes a row out of what is known. Nothing is guessed: what is not known stays null. */
export function monitor_row(facts: MonitorFacts): MonitorRow {
    const { item, workshop, reading, board, snapshot, report } = facts;
    const index = workshop === null ? null : slot_index(workshop, item);
    const words = state_words(reading);
    const live = reading.phase === 'off' || board === null ? null : snapshot;
    return {
        item_id: item.item_id, name: item.name,
        bench: index === null ? 'Not on a bench' : workshop?.slots[index]?.label || `Bench ${index + 1}`,
        bench_index: index ?? Number.MAX_SAFE_INTEGER,
        phase: reading.phase, label: words.label, detail: missing_board(facts) ?? words.detail,
        updated_at_ms: live?.at_ms ?? null,
        tool: live?.value.machine?.tool.active_tool ?? null,
        quantity: live === null || !reading.is_snapshot_fresh ? null : live_quantity(live.value, report),
        job_percent: live === null ? null : report?.job?.percent ?? null,
        board_id: facts.board_id, board_state: board?.status.state ?? null, session_id: board?.session_id ?? null,
    };
}

/** Bench, then name, then id: a status change never moves a row. */
export function monitor_order(a: MonitorRow, b: MonitorRow): number {
    return a.bench_index - b.bench_index || a.name.localeCompare(b.name) || a.item_id.localeCompare(b.item_id);
}

/** A row as it stands now: a machine that went silent does not go on running. */
export function current_row(row: MonitorRow, now_ms: number): MonitorRow {
    const is_silent = row.updated_at_ms !== null && now_ms - row.updated_at_ms > OBSERVATION_LIFETIME_MS;
    const is_live = row.phase === 'running' || row.phase === 'ready' || row.phase === 'paused' || row.phase === 'waiting' || row.phase === 'caution';
    return is_silent && is_live ? { ...row, phase: 'no_data', label: 'No live data', quantity: null, job_percent: null } : row;
}

const same_row = (a: MonitorRow, b: MonitorRow): boolean => (Object.keys(a) as (keyof MonitorRow)[]).every(key => a[key] === b[key]);

/** The rows and the state of their source. Only a row that changed wakes the monitor. */
export class MachineMonitorFeed {
    public readonly rows = shallowReactive(new Map<string, MonitorRow>());
    /** When the list of boards was last read, and whether the last try failed. */
    public readonly directory = shallowRef<{ at_ms: number | null; is_stale: boolean }>({ at_ms: null, is_stale: false });
    private readonly published = new Map<string, number>();
    private readonly evaluated = new Map<string, number>();

    /** Starts empty; `clock` is a monotonic millisecond clock. */
    public constructor(private readonly clock: () => number = () => performance.now()) {}

    /** Whether nothing was published about a machine for so long that its row and lamp would go stale. */
    public is_silent(item_id: string): boolean {
        return this.clock() - (this.evaluated.get(item_id) ?? -Infinity) > OBSERVATION_LIFETIME_MS;
    }
    /** Shows a machine as it was just evaluated. */
    public publish(row: MonitorRow): void {
        const now = this.clock();
        this.evaluated.set(row.item_id, now);
        const before = this.rows.get(row.item_id);
        const is_early = now - (this.published.get(row.item_id) ?? -Infinity) < ROW_PERIOD_MS;
        // A change of state is shown at once; numbers wait for their turn.
        if (before !== undefined && (same_row(before, row) || (is_early && before.phase === row.phase))) return;
        this.published.set(row.item_id, now);
        this.rows.set(row.item_id, row);
    }
    /** Drops machines that left the workshop. */
    public keep(present: ReadonlySet<string>): void {
        for (const id of [...this.rows.keys()]) if (!present.has(id)) { this.rows.delete(id); this.published.delete(id); this.evaluated.delete(id); }
    }
    /** The board list was read, or could not be. */
    public note_directory(is_ok: boolean): void {
        this.directory.value = is_ok ? { at_ms: Date.now(), is_stale: false } : { at_ms: this.directory.value.at_ms, is_stale: true };
    }
}

const machine_monitor: InjectionKey<MachineMonitorFeed> = Symbol('machine monitor');

/** Creates the feed for the workshop subtree. */
export function provide_machine_monitor(): MachineMonitorFeed {
    const feed = new MachineMonitorFeed();
    provide(machine_monitor, feed);
    return feed;
}

/** The feed of the room this component is in, or null outside the workshop. */
export function use_machine_monitor(): MachineMonitorFeed | null { return inject(machine_monitor, null); }
