// External
import { defineStore } from 'pinia';
import { computed, onScopeDispose, ref, shallowRef } from 'vue';

// Ours
import type { SessionWarning, WarningSeverity } from '@shared-types/generated';
import { DexieWarningAcknowledgements } from '../persistence/ui_preferences';
import type { ApiService } from '../services/ApiService';
import type { WebSocketService } from '../services/WebSocketService';

export const WARNING_HISTORY_LIMIT = 5000;

interface WarningBinding {
    session_id: string;
    unsubscribe: () => void;
    request: AbortController;
    api: Pick<ApiService, 'get_warning_history'> | null;
}

/** Keeps the observed warning history for the selected session and its browser-local acknowledgements. */
export const use_warnings_store = defineStore('warnings', () => {
    const history = shallowRef<readonly SessionWarning[]>([]);
    const acknowledged = shallowRef<ReadonlySet<string>>(new Set());
    const pending = shallowRef<ReadonlySet<string>>(new Set());
    const missed = ref(0);
    const discarded = ref(0);
    const journal_dropped = ref(0);
    const is_recovering = ref(false);
    const is_disconnect_gap_possible = ref(false);
    const error = ref<string | null>(null);
    const history_error = ref<string | null>(null);
    const acknowledgements = new DexieWarningAcknowledgements();
    const by_id = new Map<string, SessionWarning>();
    let active_ids = new Set<string>();
    let binding: WarningBinding | null = null;
    let journal_generation: number | null = null;
    let journal_cursor = 0;
    let seen_generation: number | null = null;
    let has_generation_gap = false;
    const unacknowledged = computed(() => {
        const counts: Record<WarningSeverity, number> = { info: 0, caution: 0, problem: 0 };
        for (const warning of history.value) {
            if (!acknowledged.value.has(warning.warning_id)) counts[warning.severity] += 1;
        }
        return counts;
    });

    /** Merges observed warnings by occurrence, with bounded retention in order of observation. */
    function add(warnings: readonly SessionWarning[], is_snapshot: boolean): void {
        let changed = false;
        for (const warning of warnings) {
            const previous = by_id.get(warning.warning_id);
            if (!is_snapshot && (previous !== undefined || active_ids.has(warning.warning_id))) continue;
            if (previous?.message === warning.message && previous.severity === warning.severity) continue;
            by_id.set(warning.warning_id, warning);
            changed = true;
        }
        while (by_id.size > WARNING_HISTORY_LIMIT) {
            const oldest = by_id.keys().next().value;
            if (oldest === undefined) break;
            by_id.delete(oldest);
            discarded.value += 1;
        }
        if (changed) history.value = [...by_id.values()].reverse().sort((a, b) => b.sim_time_us - a.sim_time_us);
    }

    /** Applies the latest full snapshot, skipping discarded warnings continuously present on the server. */
    function apply_snapshot(warnings: readonly SessionWarning[], generation?: number): void {
        if (binding === null) return;
        if (generation !== undefined) {
            if (seen_generation !== null && seen_generation !== generation) {
                has_generation_gap = true;
                is_disconnect_gap_possible.value = true;
            }
            seen_generation = generation;
        }
        // Most snapshots carry no warnings: skip the filter and Set allocations at the snapshot rate.
        if (warnings.length === 0 && active_ids.size === 0) return;
        add(warnings.filter(warning => by_id.has(warning.warning_id) || !active_ids.has(warning.warning_id)), true);
        active_ids = new Set(warnings.map(warning => warning.warning_id));
    }

    /** Loads persisted decisions and merges any acknowledgement made during startup. */
    async function read_acknowledgements(current: WarningBinding): Promise<void> {
        try {
            const entries = await acknowledgements.load(current.session_id);
            if (binding === current) acknowledged.value = new Set([...acknowledged.value, ...entries]);
        } catch {
            if (binding === current) error.value = 'Warning acknowledgements could not be loaded.';
        }
    }

    /** Starts observing a selected session. The socket registry handles resubscription. */
    function start(ws: WebSocketService, session_id: string, api: WarningBinding['api'] = null): void {
        if (binding?.session_id === session_id) return;
        stop();
        binding = {
            session_id,
            api,
            request: new AbortController(),
            unsubscribe: ws.subscribe({ kind: 'warnings', session_id }, {
                on_warning: warning => add([warning], false),
                on_gap: gap => {
                    missed.value += gap.missed;
                    void recover();
                },
            }),
        };
        void read_acknowledgements(binding);
    }

    /** Remembers unknown coverage after a connection loss. Current warnings are recovered from snapshots. */
    function note_disconnect(): void {
        if (binding !== null) is_disconnect_gap_possible.value = true;
    }

    /** Fills a socket gap from the simulator without disturbing the current warning list. */
    async function recover(): Promise<void> {
        const current = binding;
        if (current === null || current.api === null || is_recovering.value) return;
        const { session_id, request, api } = current;
        const started_generation = seen_generation;
        is_recovering.value = true;
        history_error.value = null;
        try {
            let end_index: number | null = null;
            do {
                const result = await api.get_warning_history({
                    session_id, generation: journal_generation, from_index: journal_cursor, signal: request.signal,
                });
                if (binding !== current) return;
                if (!result.is_ok) {
                    history_error.value = result.error.message;
                    return;
                }
                const page = result.value;
                if (journal_generation === page.generation && (page.next_index < journal_cursor
                    || (page.next_index === journal_cursor && page.next_index < page.end_index))) {
                    history_error.value = 'The simulator warning cursor did not advance.';
                    return;
                }
                if (journal_generation !== null && journal_generation !== page.generation) {
                    has_generation_gap = true;
                    is_disconnect_gap_possible.value = true;
                }
                if (journal_generation !== page.generation) end_index = page.end_index;
                journal_generation = page.generation;
                journal_cursor = page.next_index;
                journal_dropped.value += page.dropped;
                end_index ??= page.end_index;
                add(page.items, false);
            } while (end_index !== null && journal_cursor < end_index);
            if (started_generation === null || started_generation === journal_generation) {
                is_disconnect_gap_possible.value = has_generation_gap;
            }
        } catch {
            if (binding === current) history_error.value = 'The simulator warning history could not be read.';
        } finally {
            if (binding === current) is_recovering.value = false;
        }
    }

    /** Acknowledges one existing occurrence only after IndexedDB accepts the write. */
    async function acknowledge(warning_id: string): Promise<void> {
        const current = binding;
        if (current === null || !by_id.has(warning_id) || pending.value.has(warning_id) || acknowledged.value.has(warning_id)) return;
        pending.value = new Set([...pending.value, warning_id]);
        error.value = null;
        try {
            await acknowledgements.save(current.session_id, warning_id);
            if (binding === current) acknowledged.value = new Set([...acknowledged.value, warning_id]);
        } catch {
            if (binding === current) error.value = 'The warning acknowledgement could not be saved.';
        } finally {
            if (binding === current) pending.value = new Set([...pending.value].filter(id => id !== warning_id));
        }
    }

    /** Releases the subscription and all in-memory data for the previous session. */
    function stop(): void {
        binding?.unsubscribe();
        binding?.request.abort();
        binding = null;
        by_id.clear();
        active_ids.clear();
        history.value = [];
        acknowledged.value = new Set();
        pending.value = new Set();
        missed.value = 0;
        discarded.value = 0;
        journal_dropped.value = 0;
        is_recovering.value = false;
        is_disconnect_gap_possible.value = false;
        error.value = null;
        history_error.value = null;
        journal_generation = null;
        journal_cursor = 0;
        seen_generation = null;
        has_generation_gap = false;
    }

    onScopeDispose(stop);

    return { history, acknowledged, pending, missed, discarded, journal_dropped, is_recovering, is_disconnect_gap_possible,
        error, history_error, unacknowledged, start, apply_snapshot, note_disconnect, recover, acknowledge, stop };
});
