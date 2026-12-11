// External
import 'fake-indexeddb/auto';
import { createPinia, setActivePinia } from 'pinia';
import { describe, expect, it, vi } from 'vitest';

// Ours
import type { SessionWarning, Topic } from '@shared-types/generated';
import { DexieWarningAcknowledgements } from '../persistence/ui_preferences';
import type { TopicHandlers, WebSocketService } from '../services/WebSocketService';
import { ok } from '../services/result';
import { WARNING_HISTORY_LIMIT, use_warnings_store } from '../stores/warnings';

/** Synthetic warnings with identical text and independently assigned occurrence ids. */
function warning(id: string): SessionWarning {
    return {
        warning_id: id, sim_time_us: 123000, code: 'test.warning', severity: 'problem',
        subject: 'axis_x', message: 'Synthetic warning',
        context: { board_id: null, axis_id: 'x', tool_id: null, position_mm: null },
        is_unsupported_notice: false,
    };
}

/** The socket records each binding and allows the test to deliver events to the current session. */
function socket(): { ws: WebSocketService; registered: TopicHandlers[]; unsubscribe: ReturnType<typeof vi.fn> } {
    const registered: TopicHandlers[] = [];
    const unsubscribe = vi.fn();
    const ws = {
        subscribe(_topic: Topic, handlers: TopicHandlers) {
            registered.push(handlers);
            return unsubscribe;
        },
    } as unknown as WebSocketService;
    return { ws, registered, unsubscribe };
}

describe('session warning history', () => {
    it('recovers disconnected warnings from pages and ignores journal entries already delivered live', async () => {
        setActivePinia(createPinia());
        const store = use_warnings_store();
        const { ws, registered } = socket();
        const first = warning('earlier-warning');
        const second = warning('newer-warning');
        const api = {
            get_warning_history: vi.fn(() => Promise.resolve(ok({
                generation: 1, dropped: 0, next_index: 2, end_index: 2, items: [second],
            }))).mockResolvedValueOnce(ok({ generation: 1, dropped: 0, next_index: 1, end_index: 2, items: [first] })),
        };
        store.start(ws, 'warning-journal-test', api);
        store.apply_snapshot([], 1);
        store.note_disconnect();
        registered[0]?.on_warning?.(second);
        await store.recover();
        expect(api.get_warning_history).toHaveBeenNthCalledWith(2, expect.objectContaining({ generation: 1, from_index: 1 }));
        expect(store.history.map(item => item.warning_id).sort()).toEqual([first.warning_id, second.warning_id]);
        expect(store.is_disconnect_gap_possible).toBe(false);
        expect(store.history_error).toBeNull();
        store.stop();
    });

    it('updates one occurrence, acknowledges it durably and keeps an identical recurrence visible', async () => {
        setActivePinia(createPinia());
        const store = use_warnings_store();
        const { ws, registered, unsubscribe } = socket();
        const session_id = 'warning-persistence-test';
        const first = warning('first-occurrence');
        const repeated = warning('second-occurrence');
        store.start(ws, session_id);
        store.apply_snapshot([first]);
        registered[0]?.on_warning?.(first);
        store.apply_snapshot([{ ...first, message: 'Updated warning' }]);
        registered[0]?.on_warning?.(first);
        expect(store.history.map(item => item.message)).toEqual(['Updated warning']);
        await store.acknowledge(first.warning_id);
        const storage = new DexieWarningAcknowledgements();
        expect(await storage.load(session_id)).toEqual([first.warning_id]);
        expect(await storage.load('other-session')).toEqual([]);
        expect(store.unacknowledged.problem).toBe(0);

        store.stop();
        expect(unsubscribe).toHaveBeenCalledTimes(1);
        setActivePinia(createPinia());
        const reloaded = use_warnings_store();
        reloaded.start(ws, session_id);
        reloaded.apply_snapshot([first]);
        registered[1]?.on_warning?.(repeated);
        await vi.waitFor(() => expect(reloaded.acknowledged.has(first.warning_id)).toBe(true));
        expect(reloaded.history.map(item => item.warning_id)).toEqual([repeated.warning_id, first.warning_id]);
        expect(reloaded.unacknowledged.problem).toBe(1);
        reloaded.stop();
    });

    it('keeps coverage uncertainty when the simulator replaced its warning journal', async () => {
        setActivePinia(createPinia());
        const store = use_warnings_store();
        const { ws } = socket();
        const api = { get_warning_history: vi.fn()
            .mockResolvedValueOnce(ok({ generation: 1, dropped: 0, next_index: 1, end_index: 1, items: [warning('old')] }))
            .mockResolvedValueOnce(ok({ generation: 2, dropped: 4, next_index: 5, end_index: 5, items: [warning('new')] })) };
        store.start(ws, 'warning-journal-replaced', api);
        store.apply_snapshot([], 1);
        await store.recover();
        store.note_disconnect();
        store.apply_snapshot([], 2);
        await store.recover();
        expect(store.is_disconnect_gap_possible).toBe(true);
        expect(store.journal_dropped).toBe(4);
        expect(store.history.map(item => item.warning_id)).toEqual(['new', 'old']);
        store.stop();
    });

    it('bounds local history and keeps the transport loss count separate from local retention', () => {
        setActivePinia(createPinia());
        const store = use_warnings_store();
        const { ws, registered } = socket();
        store.start(ws, 'warning-retention-test');
        const oldest = warning('oldest');
        store.apply_snapshot([oldest]);
        store.apply_snapshot([oldest, ...Array.from({ length: WARNING_HISTORY_LIMIT }, (_, index) => warning(`warning-${index}`))]);
        expect(store.history).toHaveLength(WARNING_HISTORY_LIMIT);
        expect(store.history.at(-1)?.warning_id).toBe('warning-0');
        store.apply_snapshot([oldest]);
        expect(store.discarded).toBe(1);
        registered[0]?.on_gap?.({ reason: 'sequence', missed: 3 });
        store.note_disconnect();
        expect(store.missed).toBe(3);
        expect(store.is_disconnect_gap_possible).toBe(true);
        store.stop();
    });
});
