import { describe, expect, it } from 'vitest';

import type { Item, MachineDefinition } from '@shared-types/generated';
import { apply_feeders, mounted_feeders } from '../workshop/feeders';

const in_lane = (id: string, machine: string, lane: number) => ({ item_id: id, name: id, location: { on_machine: { machine, mount: { feeder: { lane } } } } }) as unknown as Item;
const definition = () => ({ peripherals: [{ type: 'feeder', peripheral_id: 'tray' }] }) as unknown as MachineDefinition;

describe('feeder lanes', () => {
    it('finds the feeders of one machine in lane order', () => {
        const items = [in_lane('b', 'm', 3), in_lane('other', 'n', 0), in_lane('a', 'm', 1), { location: 'trash' } as unknown as Item];
        expect(mounted_feeders('m', items, () => false).map(found => found.lane)).toEqual([1, 3]);
    });
    it('adds, keeps and removes lane feeders without touching the built-in tray', () => {
        const machine = definition();
        const lanes = [{ lane: 0, name: 'Tape feeder 8 mm', is_tray: false }];
        expect(apply_feeders(machine, [])).toBe(false);
        expect(apply_feeders(machine, lanes)).toBe(true);
        expect(apply_feeders(machine, lanes)).toBe(false);
        expect(machine.peripherals.map(entry => entry.peripheral_id)).toEqual(['tray', 'workshop_lane_0']);
        expect(apply_feeders(machine, [])).toBe(true);
        expect(machine.peripherals.map(entry => entry.peripheral_id)).toEqual(['tray']);
    });
});
