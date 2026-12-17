// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import type { PlaybackSpeed, PlaybackStep, SessionView, Snapshot } from '@shared-types/generated';
import type { Services } from '../services';
import type { ServiceError } from '../services/result';
import type { ConnectionState } from '../services/WebSocketService';
import { format_state } from '../format/format';
import { use_machine_store } from './machine';
import { use_warnings_store } from './warnings';
import { use_workpiece_store } from './workpiece';

/** Shared empty list so a missing field does not yield a fresh array (and a re-render) on every snapshot. */
const NO_ITEMS: never[] = [];

/** Loading phases of the simulation page. */
export type LoadPhase = 'idle' | 'loading' | 'ready' | 'no_session' | 'failed';

/** A UI-side problem shown in the warnings list next to the server's warnings. */
export interface ClientProblem {
    /** Error code. */
    code: string;
    /** Message. */
    message: string;
}

/** Converts a service error for display. */
function problem(error: ServiceError): ClientProblem {
    return { code: error.code, message: error.message };
}

/** Clock for snapshot receive times (`performance.now()` in browsers). */
function now_ms(): number {
    return globalThis.performance?.now() ?? Date.now();
}

/**
 * The live session: discovery (`GET /sessions`), the machine definition, the WebSocket subscriptions that
 * feed `use_machine_store`, and the playback commands. Components call these actions; only the services
 * talk to the server.
 */
export const use_session_store = defineStore('session', () => {
    const machine_store = use_machine_store();
    const warnings_store = use_warnings_store();
    const workpiece_store = use_workpiece_store();
    const services = shallowRef<Services | null>(null);
    const connection_state = ref<ConnectionState>('idle');
    const phase = ref<LoadPhase>('idle');
    const session = shallowRef<SessionView | null>(null);
    const sessions = shallowRef<SessionView[]>([]);
    const last_problem = shallowRef<ClientProblem | null>(null);
    const pending_command = ref<string | null>(null);
    const seek_preview_us = ref<number | null>(null);
    const cleanups: (() => void)[] = [];
    let unsubscribe_machine: (() => void) | null = null;
    let load_request: AbortController | null = null;
    let definition_request: AbortController | null = null;
    let expected_revision: number | null = null;
    let queued_seek_us: number | null = null;
    let selected_session_id: string | null = null;
    let tracked_workpiece_session_id: string | null = null;

    const is_connected = computed(() => connection_state.value === 'open');
    const summary = computed(() => machine_store.snapshot?.session ?? null);
    const session_state = computed(() => summary.value?.state ?? session.value?.state ?? null);
    const session_state_text = computed(() => format_state(session_state.value));
    const is_paused = computed(() => summary.value?.is_paused ?? false);
    const playback_speed = computed(() => summary.value?.playback_speed ?? 1);
    const is_unpaced = computed(() => summary.value?.is_unpaced ?? false);
    const can_step = computed(() => summary.value?.can_step ?? false);
    const is_answer_required = computed(() => summary.value?.is_answer_required ?? false);
    const hold_causes = computed(() => summary.value?.hold_causes ?? NO_ITEMS);
    const warnings = computed(() => machine_store.snapshot?.warnings ?? NO_ITEMS);
    const can_command = computed(() => session.value !== null && pending_command.value === null);

    /** Connects and loads the first session; safe to call again after `stop()`. */
    async function start(value: Services, selection?: { session_id: string | null; preferred_id?: string | null }): Promise<void> {
        stop();
        services.value = value;
        let has_opened = value.ws.connection_state === 'open';
        cleanups.push(value.ws.on_state(state => {
            connection_state.value = state;
            if (state === 'reconnecting' && has_opened) warnings_store.note_disconnect();
            if (state !== 'open') return;
            if (has_opened && warnings_store.is_disconnect_gap_possible) void warnings_store.recover();
            // An HTTP load that failed while the server was down cannot receive a live snapshot.
            if (has_opened || phase.value === 'failed' || phase.value === 'no_session') void load();
            has_opened = true;
        }));
        connection_state.value = value.ws.connection_state;
        value.ws.connect();
        await load(selection?.session_id ?? null, selection?.preferred_id);
    }

    /** (Re)loads the session list, the definition and the first snapshot, then subscribes. */
    async function load(session_id: string | null = selected_session_id, preferred_id: string | null = session.value?.id ?? null): Promise<void> {
        const current = services.value;
        if (current === null) {
            return;
        }
        selected_session_id = session_id;
        cancel_seek();
        load_request?.abort();
        definition_request?.abort();
        const request = new AbortController();
        load_request = request;
        unsubscribe_machine?.();
        unsubscribe_machine = null;
        phase.value = 'loading';
        last_problem.value = null;
        const listed = await current.api.list_sessions(request.signal);
        if (request.signal.aborted) return;
        if (!listed.is_ok) {
            last_problem.value = problem(listed.error);
            phase.value = 'failed';
            return;
        }
        sessions.value = listed.value.items;
        const first = session_id === null
            ? sessions.value.find(item => item.id === preferred_id) ?? sessions.value[0] ?? null
            : sessions.value.find(item => item.id === session_id) ?? null;
        const is_session_changed = session.value?.id !== first?.id;
        if (is_session_changed) {
            machine_store.clear();
            workpiece_store.stop();
            warnings_store.stop();
            tracked_workpiece_session_id = null;
        }
        session.value = first;
        if (first === null) {
            workpiece_store.stop();
            if (session_id !== null) last_problem.value = { code: 'session_not_found', message: `Session ${session_id} was not found.` };
            phase.value = 'no_session';
            return;
        }
        const definition = await current.api.get_session_definition(first.id, request.signal);
        if (request.signal.aborted) return;
        if (!definition.is_ok) {
            last_problem.value = problem(definition.error);
            phase.value = 'failed';
            return;
        }
        expected_revision = first.machine_revision ?? null;
        machine_store.set_definition(definition.value);
        if (tracked_workpiece_session_id !== first.id) {
            workpiece_store.start(current, first.id);
            tracked_workpiece_session_id = first.id;
        }
        warnings_store.start(current.ws, first.id, current.api);
        const state = await current.api.get_state(first.id, request.signal);
        if (request.signal.aborted) return;
        if (state.is_ok) {
            apply_snapshot(state.value, true);
        } else if (state.error.code !== 'simulator_unavailable') {
            last_problem.value = problem(state.error);
        }
        subscribe(current, first.id);
        phase.value = 'ready';
    }

    /** Refreshes geometry when the simulator reports a different loaded revision. */
    async function refresh_definition(revision: number | null): Promise<void> {
        const current = services.value;
        const id = session.value?.id;
        if (current === null || id === undefined || expected_revision === revision) return;
        expected_revision = revision;
        definition_request?.abort();
        const request = new AbortController();
        definition_request = request;
        const result = await current.api.get_session_definition(id, request.signal);
        if (request.signal.aborted) return;
        if (result.is_ok) machine_store.set_definition(result.value);
        else last_problem.value = problem(result.error);
    }

    /** Hands a snapshot to the machine store and its workpiece summary to the workpiece store. */
    function apply_snapshot(snapshot: Snapshot, is_authoritative = false): void {
        if (machine_store.apply_snapshot(snapshot, now_ms(), is_authoritative)) {
            workpiece_store.apply_summary(snapshot.workpiece ?? null, 'snapshot');
            warnings_store.apply_snapshot(snapshot.warnings, snapshot.generation);
            void refresh_definition(snapshot.session.machine_revision ?? null);
        }
    }

    /** Subscribes to the session's machine state (one topic per subscription, so replies map one to one). */
    function subscribe(current: Services, session_id: string): void {
        unsubscribe_machine?.();
        unsubscribe_machine = current.ws.subscribe({ kind: 'machine_state', session_id, hz: null }, {
            on_snapshot: snapshot => { apply_snapshot(snapshot); },
            on_error: (code, message) => { last_problem.value = { code, message }; },
        });
    }

    /** Pauses or resumes the session. */
    async function set_paused(value: boolean): Promise<void> {
        await command(value ? 'pause' : 'resume', (api, id) => api.set_playback(id, { is_paused: value, speed: null }));
    }

    /** Changes the playback speed (Held-banner suggestion). */
    async function set_playback_speed(speed: PlaybackSpeed): Promise<void> {
        await command('set_speed', (api, id) => api.set_playback(id, { is_paused: null, speed }));
    }

    /** Advances a paused session without resuming playback. */
    async function step(step: PlaybackStep): Promise<void> {
        await command('step', (api, id) => api.set_playback(id, { is_paused: null, speed: null, step }));
    }

    /** Coalesces scrubs to the latest position while a seek is in flight. */
    async function seek(sim_time_us: number): Promise<void> {
        const current = services.value;
        const selected = session.value;
        if (current === null || selected?.kind !== 'replay' || !summary.value?.can_seek
            || (pending_command.value !== null && pending_command.value !== 'seek')) return;
        queued_seek_us = sim_time_us;
        seek_preview_us.value = sim_time_us;
        if (pending_command.value === 'seek') return;
        pending_command.value = 'seek';
        try {
            while (session.value === selected && queued_seek_us !== null) {
                const target = queued_seek_us;
                queued_seek_us = null;
                const result = await current.api.set_playback(selected.id, {
                    is_paused: null, speed: null, seek_sim_time_us: target,
                });
                if (session.value !== selected) return;
                if (queued_seek_us === null) {
                    last_problem.value = result.is_ok ? null : problem(result.error);
                }
            }
        } finally {
            if (session.value === selected) cancel_seek();
        }
    }

    function cancel_seek(): void {
        queued_seek_us = null;
        seek_preview_us.value = null;
        if (pending_command.value === 'seek') pending_command.value = null;
    }

    /** Resets machine state and restores the session's initial stock. */
    async function reset(): Promise<void> {
        await command('reset', (api, id) => api.reset(id, { keep_workpieces: false }));
    }

    /** Answers the board restart question by keeping the workpiece. */
    async function keep_workpiece(): Promise<void> {
        await command('keep_workpiece', (api, id) => api.keep_workpiece(id));
    }

    /** Loads a new spool on an extruder. */
    async function replace_spool(extruder_id: string): Promise<void> {
        await command('replace_spool', (api, id) => api.replace_spool(id, extruder_id));
    }

    /** Runs one command, at most one at a time. */
    async function command(
        name: string,
        run: (api: Services['api'], session_id: string) => Promise<{ is_ok: boolean; error?: ServiceError }>,
    ): Promise<void> {
        const current = services.value;
        const id = session.value?.id;
        if (current === null || id === undefined || pending_command.value !== null) {
            return;
        }
        pending_command.value = name;
        try {
            const result = await run(current.api, id);
            last_problem.value = result.is_ok || result.error === undefined ? null : problem(result.error);
        } finally {
            pending_command.value = null;
        }
    }

    /** Unsubscribes. The app shell owns the shared transport. */
    function stop(): void {
        load_request?.abort();
        definition_request?.abort();
        load_request = null;
        definition_request = null;
        expected_revision = null;
        selected_session_id = null;
        unsubscribe_machine?.();
        unsubscribe_machine = null;
        workpiece_store.stop();
        warnings_store.stop();
        tracked_workpiece_session_id = null;
        for (const cleanup of cleanups.splice(0)) {
            cleanup();
        }
        services.value = null;
        connection_state.value = 'closed';
        session.value = null;
        sessions.value = [];
        cancel_seek();
        phase.value = 'idle';
        machine_store.clear();
    }

    return {
        connection_state, phase, session, sessions, last_problem, pending_command, is_connected, summary, session_state,
        session_state_text, is_paused, playback_speed, is_unpaced, is_answer_required, hold_causes, warnings, can_command, can_step,
        seek_preview_us, start, load, set_paused, set_playback_speed, step, seek, reset, keep_workpiece, replace_spool, stop,
    };
});
