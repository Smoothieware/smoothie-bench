import { describe, expect, it } from 'vitest';

import { bed_confirmed, bed_target, panel_command } from '../workshop/panel_actions';

describe('panel actions', () => {
    it('switches the fan, the bed and the job with board commands', () => {
        expect(panel_command('fan', true)).toBe('M106 S255');
        expect(panel_command('fan', false)).toBe('M107');
        expect(panel_command('bed', true)).toBe('M140 S60');
        expect(panel_command('pause', true)).toBe('!');
        expect(panel_command('pause', false)).toBe('~');
    });
    it('requires a single matching setpoint even when the heater is already hot', () => {
        const bed = { kind: 'heater', peripheral_id: 'bed', is_on: false, value: 65, detail: 'target=60 level=0' };
        expect(bed_confirmed([bed], true)).toBe(true);
        expect(bed_confirmed([{ ...bed, detail: 'target=50 level=0' }], true)).toBe(false);
        expect(bed_confirmed([{ ...bed, detail: 'target=0 level=0' }], false)).toBe(true);
        expect(bed_target([bed, bed])).toBeNull();
        expect(bed_target([{ ...bed, detail: 'target=unknown' }])).toBeNull();
    });
    it('has no command for buttons the simulated board cannot carry out', () => {
        for (const name of ['light', 'vacuum', 'air', 'exhaust', 'laser', 'feeders', 'camera', 'power']) expect(panel_command(name, true)).toBeNull();
    });
});
