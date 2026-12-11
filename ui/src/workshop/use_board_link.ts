import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { Ref } from 'vue';

import type { BoardView } from '@shared-types/generated';
import { use_services } from '../services';
import type { BoardConnection } from '../services/BoardControlService';
import { use_workshop_store } from '../stores/workshop';
import { held_text, is_pace_view } from './held_simulation';
import type { PaceView } from './held_simulation';
import { parse_report } from './status_report';
import type { StatusReport } from './status_report';
import { ABORT, STATUS, parse_status } from './control_commands';
import type { MachineState } from './control_commands';

/** How often and how many times a failed connection is retried while the firmware's socket comes up. */
const RETRY_MS = 2000;
const MAX_ATTEMPTS = 15;
/** How often the position and the status are read. */
const POLL_MS = 500;

/** The firmware's WebSocket redirect URL among a board's URLs. */
function websocket_url(board: BoardView): string | null {
    const named = board.urls.find(url => /ws|websocket/i.test(url.name));
    return (named ?? board.urls[1] ?? null)?.url ?? null;
}

/** Host names that reach only the computer they are typed on. */
/** A board whose client slots are all taken never answers, so silence this long is explained. */
const ANSWER_MS = 15_000;
const LOOPBACK = ['127.0.0.1', 'localhost', '[::1]'];

/** Says why a board connection ended and what to do about it. */
export function explain_link(url: string, page_host: string, reason: string, was_open: boolean): string {
    if (was_open) return `${reason}: the board closed the connection, which happens when it restarts or the machine is switched off`;
    const board_host = new URL(url).hostname;
    if (LOOPBACK.includes(board_host) && !LOOPBACK.includes(page_host)) {
        return `${reason}: this board's port only answers on the computer that runs the bench, and this page was opened from ${page_host}. Open the page on that computer, or change the board's port settings in Boards`;
    }
    return `${reason}: the board did not accept the connection. It may still be starting, or busy: it serves at most 12 network clients, external software included`;
}

/** One live link from a window of the game to a board: connection state, console, machine state, position. */
export function use_board_link(board: Ref<BoardView | null>) {
    const store = use_workshop_store();
    const control = use_services().board_control;
    const state = ref<'idle' | 'connecting' | 'connected' | 'closed'>('idle');
    const log = ref<string[]>([]);
    const machine_state = ref<MachineState | null>(null);
    const position = ref<[number, number, number] | null>(null);
    const report = ref<StatusReport | null>(null);
    const pace = ref<PaceView | null>(null);
    const held = computed(() => held_text(pace.value));
    const api = use_services().api;
    let ticks = 0;
    let connection: BoardConnection | null = null;
    let poll: ReturnType<typeof setInterval> | null = null;
    let retry_timer: ReturnType<typeof setTimeout> | null = null;
    /** Why there is no connection yet, shown beside the state; empty while all is well. */
    const trouble = ref('');
    let answer_timer: ReturnType<typeof setTimeout> | null = null;
    const session_id = computed(() => board.value?.session_id ?? null);

    function disconnect(): void {
        if (retry_timer !== null) clearTimeout(retry_timer);
        retry_timer = null;
        if (answer_timer !== null) clearTimeout(answer_timer);
        answer_timer = null;
        connection?.close();
        connection = null;
        if (poll !== null) clearInterval(poll);
        poll = null;
        report.value = null;
        pace.value = null;
    }

    async function read_pace(id: string): Promise<void> {
        const answer = await api.request({ method: 'GET', path: `/sessions/${encodeURIComponent(id)}/pace`, guard: is_pace_view });
        pace.value = answer.is_ok ? answer.value : pace.value;
    }

    async function read_position(): Promise<void> {
        const id = session_id.value;
        if (id === null) return;
        ticks += 1;
        if (ticks % 4 === 1) void read_pace(id);
        position.value = await store.read_position(id) ?? position.value;
    }

    function connect(target: BoardView, attempt = 1, on_open?: () => void): void {
        disconnect();
        const url = websocket_url(target);
        if (url === null) { log.value.push('This board has no WebSocket address yet.'); return; }
        state.value = 'connecting';
        let is_open = false;
        answer_timer = setTimeout(() => {
            trouble.value = explain_link(url, window.location.hostname, 'No answer yet, still trying', false);
            log.value.push(`(${trouble.value})`);
        }, ANSWER_MS);
        const answered = (): void => { if (answer_timer !== null) clearTimeout(answer_timer); };
        connection = control.connect(url, {
            on_open: () => { answered(); trouble.value = ''; is_open = true; state.value = 'connected'; on_open?.(); },
            on_text: text => {
                report.value = parse_report(text) ?? report.value;
                const reported = parse_status(text);
                if (reported !== null) { machine_state.value = reported; return; }
                log.value = [...log.value.slice(-200), text.trimEnd()];
            },
            on_close: reason => {
                answered();
                state.value = 'closed';
                if (!is_open && attempt < MAX_ATTEMPTS && board.value !== null) {
                    retry_timer = setTimeout(() => { if (board.value !== null) connect(board.value, attempt + 1, on_open); }, RETRY_MS);
                } else {
                    trouble.value = explain_link(url, window.location.hostname, reason, is_open);
                    log.value.push(`(${trouble.value})`);
                }
            },
        });
        poll = setInterval(() => { void read_position(); if (state.value === 'connected') connection?.send(STATUS); }, POLL_MS);
    }

    /** Sends one line; Ctrl+X is shown as "abort" in the console. */
    function send_line(text: string): void {
        if (connection === null) return;
        if (state.value !== 'connected') { log.value.push(`(not sent, the board is not connected: ${text === ABORT ? '^X' : text})`); return; }
        log.value.push(`> ${text === ABORT ? '^X (abort)' : text}`);
        connection.send(text);
    }

    function start(on_open?: () => void): void {
        watch(() => board.value?.definition.board_id ?? null, () => {
            if (board.value === null) { disconnect(); state.value = 'idle'; trouble.value = ''; } else connect(board.value, 1, on_open);
        }, { immediate: true });
        onBeforeUnmount(disconnect);
    }

    return { state, trouble, log, machine_state, position, report, session_id, held, send_line, start };
}
