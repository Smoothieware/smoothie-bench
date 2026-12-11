// External
import { describe, expect, it } from 'vitest';

// Ours
import type { MachineDefinition, ValidationReport } from '@shared-types/generated';
import { capabilities_of, checklist_of } from '../components/configuration/overview/overview_facts';

const machine = {
    axes: [{ axis_id: 'x' }], probes: [], cameras: [], tools: [],
    peripherals: [{ type: 'spindle', peripheral_id: 'spindle' }, { type: 'tool_changer', peripheral_id: 'atc', slots: [{}, {}] }],
} as unknown as MachineDefinition;
const clean = { errors: [], warnings: [], compatibility: null } as ValidationReport;

describe('overview facts', () => {
    it('counts axes, devices and changer slots', () => {
        const counts = Object.fromEntries(capabilities_of(machine).map(entry => [entry.label, entry.count]));
        expect(counts).toMatchObject({ Axes: 1, Spindles: 1, Lasers: 0, 'Tool changer slots': 2 });
    });

    it('ticks every step of a checked machine and none before a check', () => {
        expect(checklist_of(machine, clean, true).every(item => item.is_done)).toBe(true);
        expect(checklist_of(machine, clean).filter(item => !item.is_done).map(item => item.item_id)).toEqual(['stock']);
        const printer = { ...machine, peripherals: [{ type: 'extruder', peripheral_id: 'e' }] } as unknown as MachineDefinition;
        expect(checklist_of(printer, clean).some(item => item.item_id === 'stock')).toBe(false);
        expect(checklist_of(machine, null).some(item => item.is_done)).toBe(false);
    });

    it('unticks what is missing or has an error', () => {
        const report = { ...clean, errors: [{ path: '/axes/0', severity: 'error', code: 'x', message: 'x' }] } as unknown as ValidationReport;
        const empty = { ...machine, peripherals: [] } as unknown as MachineDefinition;
        const todo = checklist_of(empty, report, true).filter(item => !item.is_done).map(item => item.item_id);
        expect(todo).toEqual(['axes', 'process']);
    });
});
