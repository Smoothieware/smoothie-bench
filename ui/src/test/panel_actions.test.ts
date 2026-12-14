import { describe, expect, it } from 'vitest';

import { panel_command } from '../workshop/panel_actions';

describe('panel actions', () => {
    it('switches the fan, the bed and the job with board commands', () => {
        expect(panel_command('fan', true)).toBe('M106 S255');
        expect(panel_command('fan', false)).toBe('M107');
        expect(panel_command('bed', true)).toBe('M140 S60');
        expect(panel_command('pause', true)).toBe('!');
        expect(panel_command('pause', false)).toBe('~');
    });
    it('has no command for buttons the simulated board cannot carry out', () => {
        for (const name of ['light', 'vacuum', 'air', 'exhaust', 'laser', 'feeders', 'camera', 'power']) expect(panel_command(name, true)).toBeNull();
    });
});
