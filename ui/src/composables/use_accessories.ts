// External
import { computed } from 'vue';

// Ours
import { implied_items } from './implied_items';
import type { use_wizard_design } from '../stores/wizard_design';

/** What the generator does with a catalogue accessory of this mapping. */
export function accessory_note(mapping: string): string {
    if (mapping === 'fan' || mapping === 'relay') return 'Wired to a board output.';
    if (mapping === 'changer') return 'Written as a tool changer where the generator supports the mechanism.';
    return 'Drawn only; not wired or simulated.';
}

/** Links of every generated machine that can carry a shape. */
export const ACCESSORY_LINKS = ['frame', 'table', 'head'] as const;

/** Accessories step of the guided wizard (plan 16 S16.13): add, place on a link and remove catalogue accessories. */
export function use_accessories(wizard: ReturnType<typeof use_wizard_design>) {
    const accessory_entries = computed(() => wizard.catalogue?.entries.filter(entry => entry.category === 'accessory') ?? []);
    const placed = computed(() => wizard.request?.design.accessories ?? []);

    /** Accessories the chosen tools usually need and that are not placed yet. */
    const implied = computed(() => implied_items(
        wizard.request?.design.tools.map(row => row.catalogue_id) ?? [], wizard.catalogue?.entries ?? [], placed.value,
    ));

    /** Adds an accessory from the catalogue with a unique instance id, on the frame at the origin. */
    function add_accessory(id: string, parent_link: string): void {
        wizard.edit(next => {
            const taken = new Set(next.design.accessories.map(row => row.instance_id));
            let n = 1;
            while (taken.has(`${id}_${n}`)) n += 1;
            next.design.accessories.push({
                instance_id: `${id}_${n}`, catalogue_id: id, parent_link, params: {},
                transform: { translation: [0, 0, 0], rotation_euler_deg: [0, 0, 0] },
            });
        });
    }

    /** Removes a placed accessory. */
    function remove_accessory(instance: string): void {
        wizard.edit(next => { next.design.accessories = next.design.accessories.filter(row => row.instance_id !== instance); });
    }

    /** Moves a placed accessory to another link. */
    function move_accessory(instance: string, parent_link: string): void {
        wizard.edit(next => {
            const row = next.design.accessories.find(item => item.instance_id === instance);
            if (row !== undefined) row.parent_link = parent_link;
        });
    }

    /** Sets one coordinate (mm, in the link's frame) of a placed accessory. */
    function place_accessory(instance: string, axis: 0 | 1 | 2, value_mm: number): void {
        wizard.edit(next => {
            const row = next.design.accessories.find(item => item.instance_id === instance);
            if (row !== undefined) row.transform.translation[axis] = value_mm;
        });
    }

    return { accessory_entries, placed, implied, add_accessory, remove_accessory, move_accessory, place_accessory };
}
