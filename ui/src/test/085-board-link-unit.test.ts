// External
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import PrimeVue from 'primevue/config';
import { describe, expect, it, vi } from 'vitest';
import { createMemoryHistory, createRouter } from 'vue-router';

// Ours
import BoardConfigSection from '../components/configuration/sections/BoardConfigSection.vue';
import { use_compatibility_store } from '../stores/compatibility';

describe('links into the board config page', () => {
    it('selects the named board and marks the named line', async () => {
        const pinia = createPinia();
        setActivePinia(pinia);
        const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:any(.*)', component: { render: () => null } }] });
        await router.push({ path: '/configuration/board-config', query: { board: 'board1', line: '2' } });
        const store = use_compatibility_store();
        const select = vi.spyOn(store, 'select_board').mockResolvedValue();
        store.board_ids = ['board0', 'board1'];
        store.selected_board = 'board0';
        store.files = { config: { text: 'a\nb\n', diagnostics: [], module_policy: [], is_loaded_by_firmware: true } } as never;
        const page = mount(BoardConfigSection, {
            props: { label: 'Board config', icon: { render: () => null } },
            global: { plugins: [pinia, router, PrimeVue], stubs: { BoardPicker: true } },
        });
        await flushPromises();
        expect(select).toHaveBeenCalledWith('board1');
        expect(page.findAll('.config-viewer__line--linked').map(line => line.text())).toEqual(['b']);
    });
});
