// External
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia } from 'pinia';
import { createMemoryHistory, createRouter } from 'vue-router';
import { describe, expect, it } from 'vitest';

// Ours
import ShellBanners from '../components/shell/ShellBanners.vue';
import { create_services, services_key } from '../services';
import { use_boards_store } from '../stores/boards';
import { use_machine_store } from '../stores/machine';
import { make_snapshot } from './fixtures';

describe('app shell', () => {
    it('links each network-exposed board to its port settings, then clears the banner after readback', async () => {
        const board = {
            definition: { board_id: 'board7', machine_id: 'mill', name: 'Mill', ports: { bind: '0.0.0.0', redirects: [] } },
            status: { state: 'running' }, urls: [], is_lan_exposed: true, session_id: null,
        };
        const services = create_services({
            base_url: '/api/v1',
            ws_url: 'ws://bench/api/v1/ws',
            socket_factory: () => { throw new Error('test opens no socket'); },
            fetch_impl: path => Promise.resolve(path.endsWith('/boards') ? Response.json({ items: [board] }) : Response.json({ code: 'not_found', message: 'No firmware info' }, { status: 404 })),
        });
        const pinia = createPinia();
        const router = createRouter({
            history: createMemoryHistory(),
            routes: [{ path: '/boards/:board_id', name: 'board_detail', component: { template: '<main />' } }],
        });
        await router.push('/boards/board7');
        const wrapper = mount(ShellBanners, {
            global: { plugins: [pinia, router], provide: { [services_key]: services } },
        });
        const boards = use_boards_store(pinia);
        await boards.load();
        await flushPromises();
        const banner = wrapper.get('[data-testid="lan-exposure"]');
        expect(banner.text()).toContain('Board board7');
        expect(banner.text()).toContain('0.0.0.0');
        expect(banner.get('a').attributes('href')).toBe('/boards/board7?tab=ports');
        board.is_lan_exposed = false;
        await boards.load();
        await flushPromises();
        expect(wrapper.find('[data-testid="lan-exposure"]').exists()).toBe(false);
        wrapper.unmount();
    });

    it('asks what to do with the workpiece after a board restart under the ask policy', async () => {
        const services = create_services({
            base_url: '/api/v1',
            ws_url: 'ws://bench/api/v1/ws',
            socket_factory: () => { throw new Error('test opens no socket'); },
            fetch_impl: () => Promise.resolve(Response.json({ code: 'not_found', message: 'none' }, { status: 404 })),
        });
        const pinia = createPinia();
        const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/', component: { template: '<main />' } }] });
        const wrapper = mount(ShellBanners, { global: { plugins: [pinia, router], provide: { [services_key]: services } } });
        const machine = use_machine_store(pinia);
        expect(wrapper.find('[data-testid="restart-question"]').exists()).toBe(false);
        const snapshot = make_snapshot();
        machine.apply_snapshot({ ...snapshot, session: { ...snapshot.session, is_answer_required: true } }, 0, true);
        await flushPromises();
        const question = wrapper.get('[data-testid="restart-question"]');
        expect(question.text()).toContain('Keep workpiece');
        expect(question.text()).toContain('Reset workpiece');
        wrapper.unmount();
    });
});
