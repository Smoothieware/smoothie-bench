// External
import { onBeforeUnmount, watch } from 'vue';

// Ours
import type { BoardView } from '@shared-types/generated';
import type { Services } from '../services';
import type { BoardConnection } from '../services/BoardControlService';
import type { use_workshop_store } from '../stores/workshop';
import type { DialGesture } from '../three/workshop/panel_dial_gesture';
import { board_endpoints, board_instance } from './control_screen';
import { STATUS } from './control_commands';
import { feed_command } from './override_dial';
import { powered_target } from './links';
import { BoardFrames, parse_report } from './status_report';

/** What the feed dial's board traffic needs. */
export interface FeedDialDeps {
    store: ReturnType<typeof use_workshop_store>;
    services: Services;
    board: (item_id: string) => BoardView | undefined;
    focus: () => string | undefined;
    dials: () => DialGesture | null;
}

/** One live transaction per item, including the asynchronous board lookup. */
export function use_feed_dial(deps: FeedDialDeps) {
    const open = new Map<string, () => void>();
    let sequence = 0;

    /** Close the old owner before retiring its socket, even for synchronous close callbacks. */
    function cancel(id: string | null): void {
        if (id !== null) open.get(id)?.();
        else for (const close of open.values()) close();
    }

    /** Retire pending writes too, including sockets still waiting to open. */
    function retire(): void {
        for (const id of open.keys()) {
            cancel(id);
            deps.dials()?.forget(id);
        }
        deps.dials()?.cancel();
    }
    const hide = (): void => { if (document.hidden) retire(); };
    document.addEventListener('visibilitychange', hide);
    watch(deps.focus, retire, { flush: 'sync' });
    onBeforeUnmount(() => {
        document.removeEventListener('visibilitychange', hide);
        retire();
    });

    /** Writes own their readback. A hover cannot supersede a pending write. */
    async function run(id: string, line: string | null): Promise<void> {
        // A deadline retires the write socket before a single read-only resync.
        if (!line && open.has(id) && deps.dials()?.state(id).kind !== 'unconfirmed') return;
        cancel(id);
        const identity = board_instance(deps.board(id));
        const target = powered_target(deps.store.workshop?.items[id] ?? null);
        const dial = deps.dials();
        if (!target || !identity || !dial) { dial?.failed(id); return; }
        let connection: BoardConnection | null = null;
        let sent = false;
        const close = (): void => {
            if (open.get(id) !== close) return;
            open.delete(id);
            clearTimeout(timer);
            connection?.close();
        };
        const active = (): boolean => {
            if (open.get(id) !== close) return false;
            if (board_instance(deps.board(id)) === identity && deps.dials() === dial && !document.hidden) return true;
            close();
            dial.forget(id);
            return false;
        };
        const fail = (): void => {
            if (!active()) return;
            close();
            if (line && !sent) dial.failed(id);
        };
        open.set(id, close);
        const timer = setTimeout(fail, 6000);
        const frames = new BoardFrames();
        try {
            const board = await deps.store.find_board(target.board_id);
            const ws = board && board_endpoints(board).ws;
            if (!active()) return;
            if (!board || !ws || board.status.state !== 'running' || board_instance(board) !== identity) return fail();
            connection = deps.services.board_control.connect(ws, {
                on_open: () => {
                    if (!active() || !connection || sent) return;
                    if (line) {
                        if (dial.state(id).kind !== 'pending') return close();
                        connection.send(line);
                        sent = true;
                        dial.sent(id);
                    }
                    connection.send(STATUS);
                },
                on_text: chunk => {
                    let received = false;
                    for (const frame of frames.take(chunk)) {
                        if (!active()) return;
                        const report = parse_report(frame);
                        if (!report) continue;
                        if (report.state.toLowerCase() === 'alarm') { close(); dial.forget(id); return; }
                        received = true;
                        dial.observe(id, report.override_percent, ++sequence);
                    }
                    if (received && active() && (!line || dial.state(id).kind !== 'pending')) close();
                },
                on_close: fail,
            });
        } catch { fail(); }
    }

    return {
        cancel,
        bridge: {
            request_read: (id: string): void => { void run(id, null); },
            commit: (id: string, percent: number): void => {
                const line = feed_command(percent);
                if (!line) { deps.dials()?.failed(id); return; }
                deps.dials()?.opening(id);
                void run(id, line);
            },
            announce: (text: string): void => { deps.store.announcement = { text }; },
        },
    };
}
