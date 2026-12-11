// Ours
import type { AccessoryPlacement, CatalogueEntry } from '@shared-types/generated';
import { SHAPE_ONLY_MAPPING } from './use_accessories';

/** One accessory a chosen tool usually needs (plan 16, step 1: implied items). */
export interface ImpliedItem {
    /** Catalogue id of the tool that implies it. */
    tool_id: string;
    /** Name of that tool. */
    tool_name: string;
    /** Catalogue entry of the proposed accessory. */
    entry: CatalogueEntry;
    /** Why the tool needs it, in plain words. */
    reason: string;
    /** True when the generator can draw it today; false when it can only be listed. */
    is_addable: boolean;
}

/** What a tool implies: catalogue ids of accessories, with the reason. Rules match on the tool's id and its mapping. */
interface Rule {
    matches: (tool: CatalogueEntry) => boolean;
    needs: Array<{ accessory_id: string; reason: string }>;
}

const RULES: Rule[] = [
    {
        matches: tool => tool.id.startsWith('laser_co2'),
        needs: [
            { accessory_id: 'air_compressor', reason: 'Air assist blows smoke and flame away from the cut.' },
            { accessory_id: 'exhaust_fan', reason: 'A CO2 laser needs smoke exhaust.' },
            { accessory_id: 'power_supplies', reason: 'A CO2 tube is driven by its own high-voltage power supply.' },
            { accessory_id: 'chiller', reason: 'A CO2 tube needs water cooling.' },
        ],
    },
    {
        matches: tool => tool.id === 'spindle_water_cooled',
        needs: [
            { accessory_id: 'water_pump', reason: 'A water-cooled spindle needs a coolant pump.' },
            { accessory_id: 'chiller', reason: 'The coolant loop needs a chiller or radiator.' },
        ],
    },
    {
        matches: tool => tool.id.startsWith('pnp_') && tool.id.includes('vacuum') || tool.id.startsWith('pnp_dual') || tool.id.startsWith('pnp_quad'),
        needs: [
            { accessory_id: 'vacuum_pump', reason: 'A vacuum nozzle needs a vacuum source.' },
            { accessory_id: 'solenoid_valve_block', reason: 'A valve switches the vacuum on and off.' },
        ],
    },
];

/**
 * Accessories implied by the chosen tools that are in the catalogue and not yet placed.
 * Never adds anything: the caller offers each item with one click.
 */
export function implied_items(
    tool_ids: readonly string[], entries: readonly CatalogueEntry[], placed: readonly AccessoryPlacement[],
): ImpliedItem[] {
    const result: ImpliedItem[] = [];
    const seen = new Set<string>(placed.map(row => row.catalogue_id));
    for (const tool_id of new Set(tool_ids)) {
        const tool = entries.find(entry => entry.id === tool_id);
        if (tool === undefined) continue;
        for (const rule of RULES.filter(candidate => candidate.matches(tool))) {
            for (const need of rule.needs) {
                const entry = entries.find(item => item.id === need.accessory_id && item.category === 'accessory');
                if (entry === undefined || seen.has(entry.id)) continue;
                seen.add(entry.id);
                result.push({ tool_id, tool_name: tool.name, entry, reason: need.reason, is_addable: entry.maps_to === SHAPE_ONLY_MAPPING });
            }
        }
    }
    return result;
}
