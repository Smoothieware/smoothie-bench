import { mount } from '@vue/test-utils';
import PrimeVue from 'primevue/config';
import { describe, expect, it } from 'vitest';
import type { ShopEntry } from '@shared-types/generated';
import ShopPanel from '../components/workshop/ShopPanel.vue';

function entry(id: string, name: string, category: string): ShopEntry {
    return {
        id, name, category, subcategory: '', blurb: 'A thing.', tags: [], kind: 'tool', size_mm: [10, 20, 30], mass_g: 100,
        allowed: { surface: true, wall: false, drawer: true, floor: false, machine: false }, support: 'simulated', warning: null, compat: [], machine: null,
        material: null, visual: { shape: 'box', color: '#888888', accent: '#444444' }, for_sale: true, stackable: false, bundle: [], is_machine: false, is_computer: false,
    } as unknown as ShopEntry;
}

describe('ShopPanel', () => {
    const entries = [entry('vise_a', 'Vise A', 'holding'), entry('mill_b', 'End mill B', 'cutters')];
    it('lists products as cards with a pre-rendered picture and no browser bar', () => {
        const wrapper = mount(ShopPanel, { props: { entries }, global: { plugins: [PrimeVue] } });
        expect(wrapper.find('[data-testid=shop-item-vise_a] img').attributes('src')).toContain('shop-thumbs/vise_a.webp');
        expect(wrapper.find('[data-testid=browser-address]').exists()).toBe(false);
        expect(wrapper.find('[data-testid=shop-count]').text()).toBe('2 items');
    });
    it('opens a product page and goes back', async () => {
        const wrapper = mount(ShopPanel, { props: { entries }, global: { plugins: [PrimeVue] } });
        await wrapper.find('[data-testid=product-mill_b]').trigger('click');
        expect(wrapper.find('[data-testid=shop-product]').text()).toContain('End mill B');
        await wrapper.find('[data-testid=shop-product-back]').trigger('click');
        expect(wrapper.find('[data-testid=shop-product]').exists()).toBe(false);
    });
    it('orders and adds to the basket from a card', async () => {
        const wrapper = mount(ShopPanel, { props: { entries }, global: { plugins: [PrimeVue] } });
        await wrapper.find('[data-testid=order-vise_a]').trigger('click');
        await wrapper.find('[data-testid=basket-add-vise_a]').trigger('click');
        expect(wrapper.emitted('order')?.[0]).toEqual(['vise_a']);
        expect(wrapper.emitted('add')?.[0]).toEqual(['vise_a']);
    });
});
