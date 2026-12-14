// Plan 07 S7.15.2 card image and text editor; S8.12b side-by-side comparison.
import { flushPromises, mount } from '@vue/test-utils';
import PrimeVue from 'primevue/config';
import { describe, expect, it, vi } from 'vitest';
import SdImageCard from '../components/boards/SdImageCard.vue';
import DiffText from '../components/common/DiffText.vue';
import { side_by_side } from '../format/side_by_side';

const calls = vi.hoisted(() => ({ created: [] as number[], refuse: false }));
vi.mock('../services', () => ({ use_services: () => ({ sd_cards: {
    image_info: async () => ({ is_ok: true, value: { backing: { kind: calls.created.length ? 'image' : 'folder', size_mib: calls.created[0] }, last_writeback_at: null, is_recovery_pending: false, free_bytes_estimate: null } }),
    image_create: async (_: string, size: number) => { if (calls.refuse) return { is_ok: false, error: { message: 'refused' } }; calls.created.push(size); return { is_ok: true, value: { job_id: 'j', state: 'done', progress: 1, message: '' } }; },
    image_url: () => '/img',
} }) }));

describe('card backing', () => {
    it('converts a folder to an image and is blocked while the board runs', async () => {
        const wrapper = mount(SdImageCard, { props: { board_id: 'board0', is_running: false }, global: { plugins: [PrimeVue] } });
        await flushPromises();
        expect(wrapper.get('[data-testid="sd-backing"]').text()).toBe('Folder on this computer');
        await wrapper.get('[data-testid="sd-image-create"]').trigger('click');
        await flushPromises();
        expect(calls.created).toEqual([256]);
        expect(wrapper.get('[data-testid="sd-backing"]').text()).toContain('FAT32 image, 256 MiB');
        await wrapper.setProps({ is_running: true } as never);
        expect(wrapper.get('[data-testid="sd-image-create"]').attributes('disabled')).toBeDefined();
    });
});

describe('a refused conversion', () => {
    it('says why and leaves the card usable', async () => {
        calls.refuse = true;
        const wrapper = mount(SdImageCard, { props: { board_id: 'board0', is_running: false }, global: { plugins: [PrimeVue] } });
        await flushPromises();
        await wrapper.get('[data-testid="sd-image-create"]').trigger('click');
        await flushPromises();
        expect(wrapper.get('[data-testid="sd-image-message"]').text()).toBe('refused');
        expect(wrapper.get('[data-testid="sd-image-create"]').attributes('disabled')).toBeUndefined();
        calls.refuse = false;
    });
});

describe('side by side comparison', () => {
    const lines = [{ kind: 'same', text: 'a' }, { kind: 'removed', text: 'b' }, { kind: 'added', text: 'B' }, { kind: 'added', text: 'c' }] as const;

    it('pairs removed lines with the lines that replace them', () => {
        expect(side_by_side(lines).map(row => [row.left?.text ?? null, row.right?.text ?? null])).toEqual([['a', 'a'], ['b', 'B'], [null, 'c']]);
    });

    it('switches from one column to two', async () => {
        const wrapper = mount(DiffText, { props: { lines } });
        expect(wrapper.find('[data-testid="diff-columns"]').exists()).toBe(false);
        await wrapper.get('[data-testid="diff-side-by-side"]').setValue(true);
        expect(wrapper.findAll('tbody tr')).toHaveLength(3);
    });
});
