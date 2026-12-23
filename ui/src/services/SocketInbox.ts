// Ours
import type { ServerMessage, WorkpieceChangeEntry } from '@shared-types/generated';
import { has_log_restarted, LOG_LIMIT } from '../format/board_log';

/** A pushed event belongs to one subscription and has a positive sequence number. */
export type TopicPush = Extract<ServerMessage, { subscription_id: string; seq: number }>;

/** A missing part of the subscription's history, observed locally or on the wire. */
export interface TopicGap {
    reason: 'sequence' | 'overflow' | 'reset';
    missed: number;
}

type WorkpiecePush = Extract<TopicPush, { type: 'workpiece_changes' }>;
type BoardLogPush = Extract<TopicPush, { type: 'board_log' }>;
type ChangeFact = Omit<WorkpieceChangeEntry, 'tiles'>;

/** The bounds represent entries retained between its drains, not the stores' longer readback history. */
const TILE_LIMIT = 2048;
const STATUS_LIMIT = 2048;
const ORDERED_LIMIT: Partial<Record<TopicPush['type'], number>> = {
    warning: 500,
    probe_result: 1000,
};

/** Coalesces known board/process ids and complete snapshots, without dropping other boards' state. */
function latest_key(message: TopicPush): string | null {
    switch (message.type) {
        case 'machine_state':
        case 'resolution':
            return message.type;
        case 'board_status':
            return `board:${message.board.definition.board_id}`;
        case 'workshop_changed':
            return `workshop:${message.workshop_id}`;
        case 'process_status':
            return `process:${message.process.process_id}`;
        default:
            return null;
    }
}

/** A bounded inbox of one topic. Versions and tile ids follow the Rust journal contract. */
export class SocketInbox {
    private sequence = 0;
    private gap: TopicGap | null = null;
    private readonly ordered: TopicPush[] = [];
    private readonly latest = new Map<string, TopicPush>();
    private log: BoardLogPush | null = null;
    private workpiece: WorkpiecePush | null = null;
    private last_change: ChangeFact | null = null;
    private readonly tiles = new Map<string, ChangeFact>();

    /** Buffers one message, dropping repeated transport ids and coalescing complete or redundant updates. */
    public push(message: TopicPush): void {
        if (message.seq <= this.sequence) return;
        const key = latest_key(message);
        const skipped = message.seq - this.sequence - 1;
        const is_snapshot = message.type === 'machine_state' || message.type === 'resolution';
        this.sequence = message.seq;
        if (skipped > 0 && !is_snapshot) this.mark_gap('sequence', skipped);
        if (key !== null) {
            if (!this.latest.has(key) && this.latest.size === STATUS_LIMIT) {
                this.latest.clear();
                this.mark_gap('overflow', 1);
            }
            this.latest.set(key, message);
            return;
        }
        if (message.type === 'workpiece_changes') {
            if (this.gap === null) this.push_workpiece(message);
            return;
        }
        if (message.type === 'board_log') {
            this.push_log(message);
            return;
        }
        const limit = ORDERED_LIMIT[message.type] ?? 64;
        if (this.ordered.length >= limit) {
            const evicted = this.ordered.shift();
            this.mark_gap(evicted?.type === 'input_gap' && evicted.dropped === null ? 'reset' : 'overflow', 1);
        }
        this.ordered.push(message);
    }

    /** Updates the maximum known loss class while counting omissions across a burst. */
    private mark_gap(reason: TopicGap['reason'], missed: number): void {
        const previous = this.gap;
        const risk = { sequence: 0, overflow: 1, reset: 2 } as const;
        this.gap = {
            reason: previous === null || risk[reason] > risk[previous.reason] ? reason : previous.reason,
            missed: missed + (previous?.missed ?? 0),
        };
    }

    /** Keeps at most the newest two thousand lines of a firmware log subscription. */
    private push_log(message: BoardLogPush): void {
        if (this.log !== null && has_log_restarted(this.log.lines, message.lines)) {
            this.mark_gap('reset', 0);
            this.log = null;
        }
        // The inbox owns this array until drain hands it to the subscriber.
        const lines = this.log?.lines ?? [];
        const skipped = Math.max(0, lines.length + message.lines.length - LOG_LIMIT);
        if (skipped > 0) lines.splice(0, skipped);
        for (let i = Math.max(0, message.lines.length - LOG_LIMIT); i < message.lines.length; i++) {
            const line = message.lines[i];
            if (line !== undefined) lines.push(line);
        }
        const first_kept = skipped === 0 ? 0 : lines[0]?.seq ?? 0;
        const lost_before = Math.max(first_kept, this.log?.dropped_before_seq ?? 0, message.dropped_before_seq ?? 0);
        if (skipped > 0) this.mark_gap('overflow', skipped);
        this.log = { ...message, lines, dropped_before_seq: lost_before || null };
    }

    /** Retains the latest change per tile, including both old and new levels in a transition. */
    private push_workpiece(message: WorkpiecePush): void {
        if (this.workpiece !== null && message.epoch !== this.workpiece.epoch) {
            this.mark_gap('reset', 0);
            return;
        }
        this.workpiece = { ...message, changes: [] };
        for (const change of message.changes) {
            const { tiles, ...fact } = change;
            if (fact.kind !== 'edit' && fact.kind !== 'level_change' && fact.kind !== 'precision_window_change') {
                this.mark_gap('reset', 0);
                return;
            }
            if (this.last_change === null || fact.version > this.last_change.version) this.last_change = fact;
            for (const tile of tiles) {
                const previous = this.tiles.get(tile);
                if (previous !== undefined && previous.version > fact.version) continue;
                if (previous === undefined && this.tiles.size === TILE_LIMIT) {
                    this.mark_gap('overflow', 1);
                    return;
                }
                this.tiles.set(tile, fact);
            }
        }
    }

    /** Delivers gaps before retained messages. Tile gaps require journal recovery before applying newer changes. */
    public drain(): { gap: TopicGap | null; messages: TopicPush[] } {
        const messages = [...this.latest.values(), ...this.ordered.splice(0)];
        this.latest.clear();
        if (this.log !== null) messages.push(this.log);
        this.log = null;
        const gap = this.gap;
        if (gap === null && this.workpiece !== null) messages.push(this.read_workpiece(this.workpiece));
        this.gap = null;
        this.workpiece = null;
        this.last_change = null;
        this.tiles.clear();
        return { messages: messages.sort((a, b) => a.seq - b.seq), gap };
    }

    /** Restores the retained per-tile facts to journal entries in version order for the store. */
    private read_workpiece(message: WorkpiecePush): WorkpiecePush {
        const changes = new Map<number, WorkpieceChangeEntry>();
        if (this.last_change !== null) changes.set(this.last_change.version, { ...this.last_change, tiles: [] });
        for (const [tile, fact] of this.tiles) {
            const entry = changes.get(fact.version);
            if (entry === undefined) changes.set(fact.version, { ...fact, tiles: [tile] });
            else entry.tiles.push(tile);
        }
        return { ...message, changes: [...changes.values()].sort((a, b) => a.version - b.version) };
    }
}
