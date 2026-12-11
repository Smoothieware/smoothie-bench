import { describe, expect, it } from 'vitest';

import type { Item, MachineSummary } from '@shared-types/generated';
import { design_family, waiting_designs } from '../workshop/designs';

const summary = (id: string, error: string | null = null): MachineSummary => ({ id, name: id, kinematics: 'cartesian', board_ids: [], family_tags: [], axis_count: 3, revision: 1, updated_at: '', template_of: null, error });

describe('wizard designs in the shop', () => {
    it('picks the family from the declared processes', () => {
        expect(design_family(['extrusion'])).toBe('printer');
        expect(design_family(['milling', 'extrusion'])).toBe('mill');
        expect(design_family(['pick_and_place'])).toBe('pnp');
        expect(design_family(['milling'])).toBe('mill');
        expect(design_family([])).toBeNull();
    });
    it('lists only loadable designs that are not in the workshop or in a parcel', () => {
        const owned = { kind: { machine: { machine_id: 'a', board_ids: [] } }, state: {} } as unknown as Item;
        const parcel = { kind: 'parcel', state: { parcel_design: { machine_id: 'b', name: 'b' } } } as unknown as Item;
        expect(waiting_designs([summary('a'), summary('b'), summary('c'), summary('d', 'broken')], [owned, parcel]).map(found => found.id)).toEqual(['c']);
    });
});
