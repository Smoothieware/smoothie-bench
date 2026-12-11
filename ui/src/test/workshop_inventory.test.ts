import { describe, expect, it } from 'vitest';
import type { Location, Workshop } from '@shared-types/generated';
import { describe_location } from '../workshop/inventory';

const shop = { slots: [{ slot_id: 'slot_1', label: 'Bench 1' }] } as unknown as Workshop;
const at = (location: unknown): string => describe_location(location as Location, shop);

describe('describe_location', () => {
    it('names the bench and the place', () => {
        expect(at({ surface: { slot: 'slot_1' } })).toBe('On Bench 1');
        expect(at({ wall: { slot: 'slot_1' } })).toBe('On the pegboard of Bench 1');
        expect(at({ drawer: { slot: 'slot_1', drawer: 1 } })).toBe('In drawer 2 of Bench 1');
        expect(at('trash')).toBe('In the trash');
    });
});

import { focus_for } from '../workshop/inventory';
describe('focus_for', () => {
    it('picks the bench and level, or nothing', () => {
        const two = { slots: [{ slot_id: 'a' }, { slot_id: 'b' }] } as unknown as Workshop;
        expect(focus_for({ wall: { slot: 'b' } } as unknown as Location, two)).toEqual({ bench_index: 1, level: 'wall' });
        expect(focus_for({ drawer: { slot: 'a' } } as unknown as Location, two)).toEqual({ bench_index: 0, level: 'drawers' });
        expect(focus_for('trash', two)).toBeNull();
        expect(focus_for({ surface: { slot: 'zzz' } } as unknown as Location, two)).toBeNull();
    });
});
