// External
import { flushPromises, mount } from '@vue/test-utils';
import PrimeVue from 'primevue/config';
import { describe, expect, it } from 'vitest';

// Ours
import type { AccessoryPlacement, CatalogueEntry } from '@shared-types/generated';
import { implied_items } from '../composables/implied_items';
import ImpliedItemsDialog from '../components/wizard/steps/ImpliedItemsDialog.vue';

/** SYNTHETIC catalogue entry. */
function entry(id: string, category: string, maps_to: string): CatalogueEntry {
    return { id, category, name: id, family: 'f', summary: '', maps_to, support: 'partial' } as unknown as CatalogueEntry;
}

const entries = [
    entry('laser_co2_flying_head', 'tool', 'laser'), entry('spindle_water_cooled', 'tool', 'spindle'),
    entry('air_compressor', 'accessory', 'relay'), entry('exhaust_fan', 'accessory', 'fan'),
    entry('power_supplies', 'accessory', 'unmodelled'), entry('chiller', 'accessory', 'unmodelled'),
    entry('water_pump', 'accessory', 'relay'), entry('fdm_direct_drive', 'tool', 'extruder'),
];

describe('implied items', () => {
    it('should propose CO2 laser needs once, skip placed ones and mark what the generator cannot write', () => {
        const placed = [{ instance_id: 'exhaust_fan_1', catalogue_id: 'exhaust_fan' }] as AccessoryPlacement[];
        const items = implied_items(['laser_co2_flying_head', 'laser_co2_flying_head'], entries, placed);
        expect(items.map(item => item.entry.id)).toEqual(['air_compressor', 'power_supplies', 'chiller']);
        expect(items.map(item => item.is_addable)).toEqual([false, true, true]);
    });

    it('should propose a coolant pump and chiller for a water-cooled spindle and nothing for a plain extruder', () => {
        expect(implied_items(['spindle_water_cooled'], entries, []).map(item => item.entry.id)).toEqual(['water_pump', 'chiller']);
        expect(implied_items(['fdm_direct_drive'], entries, [])).toEqual([]);
    });

    it('should add only on a click and offer addable items to Add all', async () => {
        const items = implied_items(['laser_co2_flying_head'], entries, []);
        const wrapper = mount(ImpliedItemsDialog, { attachTo: document.body, props: { visible: true, items, disabled: false }, global: { plugins: [PrimeVue] } });
        await flushPromises();
        expect(wrapper.emitted('add')).toBeUndefined();
        const buttons = Array.from(document.querySelectorAll<HTMLButtonElement>('[data-testid="implied-items"] button'));
        expect(buttons.map(button => button.disabled)).toEqual([true, true, false, false]);
        buttons.find(button => button.textContent?.includes('Add chiller'))?.click();
        expect(wrapper.emitted('add')).toEqual([['chiller']]);
        Array.from(document.querySelectorAll<HTMLButtonElement>('button')).find(button => button.textContent?.includes('Add all'))?.click();
        expect(wrapper.emitted('add')?.slice(1)).toEqual([['power_supplies'], ['chiller']]);
        wrapper.unmount();
    });
});
