// External
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia } from 'pinia';
import { createMemoryHistory, createRouter } from 'vue-router';
import { describe, expect, it } from 'vitest';

// Ours
import SettingsPage from '../pages/SettingsPage.vue';
import { create_services, services_key } from '../services';

describe('settings page', () => {
    it('saves a resolution default and the board restart policy with the changed key only', async () => {
        const settings = {
            api: { allow_shutdown_endpoint: false },
            shutdown: { board_ms: 3000, simulator_ms: 5000 },
            session: { strict_compatibility: false, on_board_restart: 'keep_workpiece' },
            workpiece: { default_pitch_mm: 0.1 },
            pace: { window_us: 100000, probe_window_us: 50, is_auto_resume: true, lag_engage_us: 250000, lag_release_us: 100000 },
            resolution: { default_mode: 'optimized', target_pixels_per_cell: 1.5, memory_budget_mb: 1024, probe_pitch_mm: 0.005 },
            recorder: { auto_start: false },
            sources: {},
        };
        const patches: unknown[] = [];
        const services = create_services({
            base_url: '/api/v1',
            ws_url: 'ws://bench/api/v1/ws',
            socket_factory: () => { throw new Error('test opens no socket'); },
            fetch_impl: (_path, init) => {
                if (init?.method === 'PATCH') {
                    const patch = JSON.parse(String(init.body)) as { resolution?: Record<string, unknown>; session?: Record<string, unknown> };
                    patches.push(patch);
                    Object.assign(settings.resolution, patch.resolution);
                    Object.assign(settings.session, patch.session);
                    Object.assign(settings.pace, (patch as { pace?: object }).pace);
                }
                return Promise.resolve(Response.json(settings));
            },
        });
        const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/', component: { template: '<main />' } }] });
        const wrapper = mount(SettingsPage, { global: { plugins: [createPinia(), router], provide: { [services_key]: services } } });
        await flushPromises();
        await wrapper.get('[data-testid="resolution-mode"]').setValue('full');
        await flushPromises();
        await wrapper.get('[data-testid="on-board-restart"]').setValue('ask');
        await flushPromises();
        await wrapper.get('[data-testid="pace-window_us"]').setValue('2000');
        await flushPromises();
        expect(patches).toEqual([
            { resolution: { default_mode: 'full' } },
            { session: { on_board_restart: 'ask' } },
            { pace: { window_us: 2000 } },
        ]);
        expect((wrapper.get('[data-testid="resolution-mode"]').element as HTMLSelectElement).value).toBe('full');
        wrapper.unmount();
    });
});
