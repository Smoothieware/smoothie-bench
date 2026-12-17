// Ours
import type { Item } from '@shared-types/generated';
import type { Services } from '../services';
import type { BoardConnection } from '../services/BoardControlService';
import type { use_workshop_store } from '../stores/workshop';
import type { DialGesture } from '../three/workshop/panel_dial_gesture';
import { board_endpoints } from './control_screen';
import { STATUS } from './control_commands';
import { feed_command } from './override_dial';
import { powered_target } from './links';
import { parse_report } from './status_report';

/** What the feed dial's board traffic needs. */
export interface FeedDialDeps {
    store: ReturnType<typeof use_workshop_store>;
    services: Services;
    dials: () => DialGesture | null;
}

/** How long one write-and-read-back connection may live once it is open (opening a board's socket can itself take seconds). */
const LIFETIME_MS = 2600;

/** The longest a connection may take to open before it is given up, ms (a board's first connection after boot can take over ten seconds). */
const OPEN_LIMIT_MS = 30000;

/**
 * The only path the feed dial uses to reach a board: one short connection per request that sends `M220 S<n>` when writing,
 * then asks for a status report and hands every answer, numbered in arrival order, to the dial. The dial decides what
 * confirms a write; this file never decides success, and never resends.
 */
export function use_feed_dial(deps: FeedDialDeps) {
    const open = new Map<string, BoardConnection>();
    /** Machines with a read under way, from the request until its connection ends. */
    const reading = new Set<string>();

    async function run(item_id: string, line: string | null): Promise<void> {
        if (line === null && reading.has(item_id)) return;
        if (line === null) reading.add(item_id);
        try { await send(item_id, line); } catch (error) { reading.delete(item_id); throw error; }
    }

    async function send(item_id: string, line: string | null): Promise<void> {
        const item: Item | undefined = deps.store.workshop?.items[item_id];
        const target = item === undefined ? null : powered_target(item);
        if (target === null) { reading.delete(item_id); deps.dials()?.failed(item_id); return; }
        // A write supersedes any older connection, whose answers would arrive out of order.
        open.get(item_id)?.close();
        const board = await deps.store.find_board(target.board_id);
        const ws = board ? board_endpoints(board).ws : null;
        if (!board || !ws || board.status.state !== 'running') { reading.delete(item_id); if (line !== null) deps.dials()?.failed(item_id); return; }
        let sequence = 0;
        let is_closed = false;
        const end = (): void => { if (is_closed) return; is_closed = true; reading.delete(item_id); connection.close(); if (open.get(item_id) === connection) open.delete(item_id); };
        const connection = deps.services.board_control.connect(ws, {
            on_open: () => {
                // A deliberate close makes no callback, so the map entry is dropped here.
                setTimeout(end, LIFETIME_MS);
                if (line !== null) connection.send(line);
                connection.send(STATUS);
            },
            on_text: text => {
                const report = parse_report(text);
                if (report === null) { if (line !== null && /\b(error|alarm)\b/i.test(text)) deps.dials()?.failed(item_id); return; }
                sequence += 1;
                deps.dials()?.observe(item_id, report.override_percent, sequence);
            },
            on_close: () => { is_closed = true; reading.delete(item_id); if (open.get(item_id) === connection) open.delete(item_id); },
        });
        open.set(item_id, connection);
        setTimeout(end, OPEN_LIMIT_MS);
    }

    return {
        bridge: {
            request_read: (item_id: string): void => { void run(item_id, null); },
            commit: (item_id: string, percent: number): void => {
                const line = feed_command(percent);
                if (line === null) { deps.dials()?.failed(item_id); return; }
                void run(item_id, line);
            },
            announce: (text: string): void => { deps.store.announcement = { text }; },
        },
        close_all: (): void => { for (const connection of open.values()) connection.close(); open.clear(); },
    };
}
