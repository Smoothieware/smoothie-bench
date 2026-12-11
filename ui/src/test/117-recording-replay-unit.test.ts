// External
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import PrimeVue from 'primevue/config';
import { describe, expect, it, vi } from 'vitest';

// Ours
import RecordingDetails from '../components/recordings/RecordingDetails.vue';
import { use_recordings_store } from '../stores/recordings';

const replay = vi.fn();
const push = vi.fn();

const list = vi.fn(async () => ({ is_ok: true, value: { items: [{ id: 'printer', name: 'Printer' }] } }));

vi.mock('../services', () => ({ use_services: () => ({ recordings: { replay }, definitions: { list } }) }));
vi.mock('vue-router', () => ({ useRouter: () => ({ push }) }));

describe('replaying a recording', () => {
    it('opens the new session, or says why it could not start', async () => {
        const pinia = createPinia();
        setActivePinia(pinia);
        use_recordings_store().details = { summary: { id: 'cut', name: 'cut' }, markers: [], generations: [], definition: null, note: '', bench_version: '0' } as never;
        const view = mount(RecordingDetails, { global: { plugins: [pinia, PrimeVue], stubs: { ErrorBoundary: false } } });
        await flushPromises();
        expect(view.find('[data-testid="replay-recording"]').attributes('disabled')).toBeDefined();
        await view.find('select').setValue('printer');
        replay.mockResolvedValueOnce({ is_ok: false, error: { message: 'two boards' } });
        await view.find('[data-testid="replay-recording"]').trigger('click');
        await flushPromises();
        expect(view.find('[role="alert"]').text()).toContain('two boards');
        expect(push).not.toHaveBeenCalled();
        replay.mockResolvedValueOnce({ is_ok: true, value: { id: 'replay_cut' } });
        await view.find('[data-testid="replay-recording"]').trigger('click');
        await flushPromises();
        expect(replay).toHaveBeenLastCalledWith('cut', 'printer');
        expect(push).toHaveBeenCalledWith({ name: 'simulation', params: { session_id: 'replay_cut' } });
    });
});
