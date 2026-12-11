// External
import { createApp } from 'vue';
import { describe, expect, it, vi } from 'vitest';

// Ours
import { ApiService } from '../services/ApiService';
import { DiagnosticsService, install_global_error_handlers } from '../services/diagnostics_service';

describe('application diagnostics', () => {
    it('bounds transport details and releases them when capture is disabled', () => {
        const diagnostics = new DiagnosticsService();
        diagnostics.websocket_frame('not captured');
        diagnostics.enable(true);
        for (let frame = 0; frame < 505; frame += 1) diagnostics.websocket_frame(`frame ${frame}`);
        diagnostics.topic_event('c1', 'warnings');
        diagnostics.topic_event('c1', 'warnings', 2);
        diagnostics.topic_event('c2', 'warnings');
        diagnostics.frame(16);
        diagnostics.worker_decode(3);
        diagnostics.gpu_memory(4096);
        expect(diagnostics.snapshot()).toMatchObject({
            topics: [{ id: 'c1', topic: 'warnings', dropped: 2 }, { id: 'c2', topic: 'warnings', dropped: 0 }],
            frames_ms: [16], worker_decodes_ms: [3], gpu_bytes: 4096,
        });
        expect(diagnostics.snapshot().entries).toHaveLength(500);
        expect(diagnostics.snapshot().entries[0]?.detail).toBe('frame 5');
        diagnostics.remove_subscription('c2');
        expect(diagnostics.snapshot().topics).toHaveLength(1);
        diagnostics.enable(false);
        expect(diagnostics.snapshot()).toMatchObject({ entries: [], frames_ms: [], gpu_bytes: null });
    });

    it('records request IDs and counts rejected HTTP response shapes', async () => {
        const diagnostics = new DiagnosticsService();
        diagnostics.enable(true);
        const api = new ApiService({
            base_url: '/api/v1', diagnostics,
            fetch_impl: async () => new Response('{}', { headers: {
                'Content-Type': 'application/json', 'X-Bench-Api-Version': '1', 'X-Request-Id': 'health-test',
            } }),
        });
        const write = vi.spyOn(console, 'error').mockImplementation(() => undefined);
        try {
            expect(await api.get_health()).toMatchObject({ is_ok: false });
            expect(diagnostics.snapshot()).toMatchObject({ schema_mismatches: 1, entries: [
                { kind: 'http', label: 'GET /api/v1/health', detail: expect.stringContaining('health-test') },
            ] });
        } finally {
            write.mockRestore();
        }
    });

    it('records repeated browser errors, emits one toast and removes its event handlers', () => {
        const diagnostics = new DiagnosticsService();
        const toast = vi.fn();
        const app = createApp({ render: () => null });
        const previous = vi.fn();
        app.config.errorHandler = previous;
        const write = vi.spyOn(console, 'error').mockImplementation(() => undefined);
        const stop_notifying = diagnostics.notify_with(toast);
        const remove = install_global_error_handlers(app, diagnostics, window);
        try {
            window.dispatchEvent(new ErrorEvent('error', { message: 'same failure' }));
            window.dispatchEvent(new ErrorEvent('error', { message: 'same failure' }));
            expect(toast).toHaveBeenCalledExactlyOnceWith('same failure');
            expect(diagnostics.snapshot().entries).toHaveLength(2);
        } finally {
            remove();
            stop_notifying();
            write.mockRestore();
        }
        window.dispatchEvent(new ErrorEvent('error', { message: 'after removal' }));
        expect(diagnostics.snapshot().entries).toHaveLength(2);
        expect(app.config.errorHandler).toBe(previous);
    });
});
