import { describe, expect, it } from 'vitest';

import type { Item, MachineDefinition } from '@shared-types/generated';
import { apply_feeders, mounted_feeders } from '../workshop/feeders';

const in_lane = (id: string, machine: string, lane: number) => ({ item_id: id, name: id, location: { on_machine: { machine, mount: { feeder: { lane } } } } }) as unknown as Item;
const definition = (min = -50) => ({
    axes: [{ axis_id: 'x', kind: 'linear', min, max: 250 }],
    peripherals: [{ type: 'feeder', peripheral_id: 'tray' }],
}) as unknown as MachineDefinition;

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

    it('rewrites an existing unreachable lane and keeps room for all eight lanes', () => {
        const lanes = Array.from({ length: 8 }, (_, lane) => ({ lane, name: 'Tray feeder', is_tray: true }));
        for (const minimum of [-50, 0]) {
            const machine = definition(minimum);
            apply_feeders(machine, lanes);
            const stored = machine.peripherals.find(entry => entry.peripheral_id === 'workshop_lane_0');
            if (stored?.type !== 'feeder') throw new Error('Missing fitted lane');
            stored.pick_position_mm = [-56, 40, -45];
            expect(apply_feeders(machine, lanes)).toBe(true);
            const positions = machine.peripherals.flatMap(entry =>
                entry.type === 'feeder' && entry.peripheral_id !== 'tray' ? [entry.pick_position_mm] : []);
            expect(positions).toEqual(lanes.map(({ lane }) => [minimum + 1 + 16 * lane, 40, -45]));
            expect(apply_feeders(machine, lanes)).toBe(false);
        }
    });
});
