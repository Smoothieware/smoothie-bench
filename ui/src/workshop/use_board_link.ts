import { computed, inject, onUnmounted, ref, watch } from 'vue';
import type { Ref } from 'vue';

import type { BoardView } from '@shared-types/generated';
import { use_services } from '../services';
import type { BoardConnection } from '../services/BoardControlService';
import { use_workshop_store } from '../stores/workshop';
import { room_telemetry } from './room_telemetry';
import { board_endpoints } from './control_screen';
import { held_text, is_pace_view } from './held_simulation';
import type { PaceView } from './held_simulation';
import { BoardFrames, parse_report } from './status_report';
import { status_sink } from './machine_readings';
import type { StatusReport } from './status_report';
import { ABORT, STATUS, STOP_JOG, UNLOCK, parse_status } from './control_commands';
import type { MachineState } from './control_commands';
import { is_acknowledgement } from './console_history';
import type { LinkEvidence, SendResult } from './link_diagnosis';

/** How often and how many times a failed connection is retried while the firmware's socket comes up. */
const RETRY_MS = 2000;
const MAX_ATTEMPTS = 15;
/** How often the position and the status are read. */
const POLL_MS = 500;

/** A board whose client slots are all taken never answers, so silence this long is explained. */
const ANSWER_MS = 15_000;
/**
 * A busy computer slows the simulated board down: its network answers late, not never. Giving up and reconnecting after one
 * silence only queues a second connection behind the first, so the link waits this many silences before it starts over.
 */
const SLOW_ROUNDS = 4;
/** Host names that reach only the computer they are typed on. */
const LOOPBACK = ['127.0.0.1', 'localhost', '[::1]'];

/** Says why a board connection ended and what to do about it. */
export function explain_link(url: string, page_host: string, reason: string, was_open: boolean): string {
    if (was_open) return `${reason}: the board closed the connection, which happens when it restarts or the machine is switched off`;
    let board_host: string;
    try { board_host = new URL(url).hostname; }
    catch { return 'Invalid board address. Check the redirect in Boards and files.'; }
    if (LOOPBACK.includes(board_host) && !LOOPBACK.includes(page_host)) {
        return `${reason}: this board's port only answers on the computer that runs the bench, and this page was opened from ${page_host}. Open the page on that computer, or change the board's port settings in Boards`;
    }
    return `${reason}: the board did not accept the connection. It may still be starting, or busy: it serves at most 12 network clients, external software included`;
}

/** One live link from a window of the game to a board: connection state, console, machine state, position. */
export function use_board_link(board: Ref<BoardView | null>) {
    const store = use_workshop_store();
    const telemetry = inject(room_telemetry, null);
    const readings = inject(status_sink, null);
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
    /** Replies received so far, without acknowledgements; the log itself is bounded. */
    const reply_count = ref(0);
    const attempt_count = ref(1);
    const attempt_at_ms = ref<number | null>(null);
    const retry_at_ms = ref<number | null>(null);
    const report_at_ms = ref<number | null>(null);
    const is_reporting = ref(false);
    const evidence = computed<LinkEvidence>(() => ({
        state: state.value, endpoint: board.value === null ? null : board_endpoints(board.value).ws, attempt: attempt_count.value,
        attempt_at_ms: attempt_at_ms.value, retry_at_ms: retry_at_ms.value, report_at_ms: report_at_ms.value, has_report: is_reporting.value, error: trouble.value,
    }));
    let answer_timer: ReturnType<typeof setTimeout> | null = null;
    const session_id = computed(() => board.value?.session_id ?? null);

    const target_key = computed(() => board.value === null ? null : JSON.stringify([
        board.value.definition.board_id, session_id.value, board.value.status.pid, board.value.status.started_at, board_endpoints(board.value).ws,
    ]));
    let generation = 0;
    let abort_pending = false;
    let continuous = false;

    /** Release the old transport before installing any callbacks for the next board. */
    function disconnect(): void {
        generation += 1;
        if (retry_timer !== null) clearTimeout(retry_timer);
        retry_timer = null;
        retry_at_ms.value = null;
        is_reporting.value = false;
        if (answer_timer !== null) clearTimeout(answer_timer);
        answer_timer = null;
        if (poll !== null) clearInterval(poll);
        poll = null;
        // A target change may precede the child button's release. Stop on the old socket only.
        if (continuous && state.value === 'connected' && !abort_pending && machine_state.value !== 'alarm') {
            connection?.send(STOP_JOG);
        }
        continuous = false;
        connection?.close();
        connection = null;
        ticks = 0;
        abort_pending = false;
        machine_state.value = null;
        position.value = null;
        report.value = null;
        pace.value = null;
    }

    /** At most one outstanding snapshot and pace read per link, even under heavy simulator load. */
    function start_polling(epoch: number): void {
        const id = session_id.value;
        let reading_position = false;
        let reading_pace = false;
        const tick = (): void => {
            if (generation !== epoch) return;
            if (held.value === null || ticks % 4 === 0) connection?.send(STATUS);
            if (id === null || generation !== epoch) return;
            if (telemetry) {
                ticks++;
                const sample = telemetry(id);
                position.value = sample?.position ?? null;
                pace.value = sample?.pace ?? null;
                return;
            }
            if (!reading_position) {
                reading_position = true;
                void store.read_position(id).then(point => {
                    if (generation === epoch) position.value = point ?? null;
                }).catch(() => {
                    if (generation === epoch) position.value = null;
                }).finally(() => { reading_position = false; });
            }
            if (ticks++ % 4 !== 0 || reading_pace) return;
            reading_pace = true;
            void api.request({ method: 'GET', path: `/sessions/${encodeURIComponent(id)}/pace`, guard: is_pace_view }).then(answer => {
                if (generation === epoch) pace.value = answer.is_ok ? answer.value : null;
            }).catch(() => {
                if (generation === epoch) pace.value = null;
            }).finally(() => { reading_pace = false; });
        };
        poll = setInterval(tick, POLL_MS);
        tick();
    }

    /** Keep command history bounded even when the board is silent. */
    function note(text: string): void {
        log.value = [...log.value.slice(-199), text];
    }

    /** Retry a broken link, never a command. An open socket alone does not reset the retry budget. */
    function connect(attempt: number): void {
        disconnect();
        trouble.value = '';
        attempt_count.value = attempt;
        attempt_at_ms.value = Date.now();
        if (board.value === null) { state.value = 'idle'; return; }
        const url = board_endpoints(board.value).ws;
        if (url === null) {
            state.value = 'closed';
            trouble.value = 'This board has no WebSocket address yet.';
            return;
        }
        const epoch = generation;
        state.value = 'connecting';
        let is_open = false;
        let has_report = false;
        let silences = 0;
        const failed = (reason: string): void => {
            if (generation !== epoch) return;
            const lost_jog = continuous;
            state.value = 'closed';
            disconnect();
            const next = has_report ? 1 : attempt + 1;
            const delay = Math.min(10_000, RETRY_MS * 2 ** Math.min(next - 1, 3));
            trouble.value = explain_link(url, window.location.hostname, reason, is_open && has_report);
            if (lost_jog) {
                trouble.value += ' Jog stop unconfirmed. Check the original machine.';
                store.announcement = { text: trouble.value };
            }
            let plan = '';
            if (next <= MAX_ATTEMPTS && board.value !== null) {
                plan = `. Retrying in ${delay / 1000} s (${next}/${MAX_ATTEMPTS}).`;
                attempt_count.value = next - 1;
                retry_at_ms.value = Date.now() + delay;
                retry_timer = setTimeout(() => connect(next), delay);
            }
            note(`(${trouble.value}${plan})`);
        };
        // The simulator deliberately stops the firmware clock during a hold. Silence then is expected.
        const expect_report = (): void => {
            if (answer_timer !== null) clearTimeout(answer_timer);
            answer_timer = setTimeout(() => {
                if (epoch !== generation) return;
                if (is_open && (held.value !== null || document.hidden)) { expect_report(); return; }
                if (++silences < SLOW_ROUNDS) {
                    trouble.value = `The board is slow to answer (${silences * ANSWER_MS / 1000} s so far). The computer is probably busy, which slows the simulated board down; still waiting on the same connection`;
                    expect_report();
                    return;
                }
                failed(has_report ? 'Status reports stopped' : 'Connection timed out');
            }, ANSWER_MS);
        };
        expect_report();
        const frames = new BoardFrames();
        const receive = (text: string): void => {
                if (generation !== epoch) return;
                const reported = parse_status(text);
                if (reported === null) {
                    note(text.trimEnd());
                    if (!is_acknowledgement(text)) reply_count.value += 1;
                    return;
                }
                has_report = true;
                is_reporting.value = true;
                report_at_ms.value = Date.now();
                if (silences > 0) { silences = 0; trouble.value = ''; }
                if (reported === 'alarm') { abort_pending = false; continuous = false; }
                expect_report();
                const parsed = parse_report(text);
                report.value = parsed ?? report.value;
                if (parsed !== null && board.value !== null && session_id.value !== null) {
                    readings?.observe_status({ board_id: board.value.definition.board_id, session_id: session_id.value, report: parsed });
                }
                machine_state.value = reported;
            };
        connection = control.connect(url, {
            on_open: () => {
                if (generation !== epoch) return;
                is_open = true;
                state.value = 'connected';
                start_polling(epoch);
            },
            on_text: chunk => { for (const frame of frames.take(chunk)) receive(frame); },
            on_close: failed,
        });
    }

    /** Hands one line to the board. A detached UI must never enqueue work on the next board, so a refused line is gone from here. */
    function submit_line(text: string): SendResult {
        const refuse = (kind: 'rejected' | 'disconnected', reason: string): SendResult => ({ kind, reason });
        if (state.value !== 'connected' || connection === null) {
            note(`(not sent, the board is not connected: ${text === ABORT ? '^X' : text})`);
            return refuse('disconnected', 'Not sent: the board is not connected.');
        }
        // Ctrl-Y has a second meaning after a halt. Never issue it from a delayed release.
        if (text === STOP_JOG && (abort_pending || machine_state.value === 'alarm' || (!continuous && !machine_state.value))) {
            return refuse('rejected', 'Not sent: after a halt this would unlock the machine.');
        }
        if (text.startsWith('$J') && (abort_pending || !machine_state.value || machine_state.value === 'alarm')) {
            note('(jog unavailable until the board reports its state after startup or unlock)');
            return refuse('rejected', 'Not sent: the board has not reported that it can jog.');
        }
        if (text === ABORT || text === STOP_JOG) continuous = false;
        if (text.startsWith('$J -c ')) continuous = true;
        if (text === ABORT) abort_pending = true;
        if (text === UNLOCK) abort_pending = false;
        connection.send(text);
        if (state.value !== 'connected') return refuse('disconnected', 'The connection broke while sending. Check the machine before sending it again.');
        note(`> ${text === ABORT ? '^X (abort)' : text}`);
        return { kind: 'accepted' };
    }
    /** Sends one line; answers whether the connection took it. */
    function send_line(text: string): boolean { return submit_line(text).kind === 'accepted'; }

    /** Retry immediately, cancelling a scheduled attempt. */
    function reconnect(): void { connect(1); }

    /** Children release held controls before the parent's socket is torn down. */
    function start(): void {
        watch(target_key, () => { log.value = []; report_at_ms.value = null; reconnect(); }, { immediate: true, flush: 'sync' });
        onUnmounted(disconnect);
    }

    return { state, trouble, log, machine_state, position, report, session_id, held, evidence, reply_count, submit_line, send_line, start, reconnect, note };
}
