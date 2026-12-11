// External
import { describe, expect, it } from 'vitest';

// Ours
import type { Finding, MachineDefinition } from '@shared-types/generated';
import { file_link, machine_link } from '../components/configuration/compatibility/finding_links';

/** SYNTHETIC machine with one laser. */
const definition = { peripherals: [{ type: 'laser', peripheral_id: 'beam' }] } as unknown as MachineDefinition;

/** SYNTHETIC finding: only the members the links read. */
function finding(subject: unknown, config_location: unknown = null): Finding {
    return { board_id: 'board0', subject, config_location } as unknown as Finding;
}

describe('compatibility finding links', () => {
    it('opens the device a finding is about in its section', () => {
        expect(machine_link(finding({ kind: 'peripheral', id: 'beam' }), definition)).toEqual({ path: '/configuration/lasers', query: { device: 'beam', focus: '/peripherals/0' } });
        expect(machine_link(finding({ kind: 'axis', id: 'x' }), definition)).toEqual({ path: '/configuration/axes', query: {} });
        expect(machine_link(finding({ kind: 'file', id: 'config.ini' }), definition)).toBeNull();
    });

    it('points at a config.ini line only when one is named', () => {
        const at = { file: 'config.ini', section: 'laser', key: null, line: 12 };
        expect(file_link(finding({ kind: 'kinematics' }, at), null)).toEqual({ path: '/configuration/board-config', query: { board: 'board0', line: '12' } });
        expect(file_link(finding({ kind: 'kinematics' }, { ...at, line: null }), null)).toBeNull();
        expect(file_link(finding({ kind: 'kinematics' }), 'board0')).toBeNull();
    });
});
