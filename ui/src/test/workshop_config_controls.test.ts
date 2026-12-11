import { describe, expect, it } from 'vitest';

import { config_controls, laser_scale_line, switch_on_line } from '../workshop/config_controls';
import { explain_link } from '../workshop/use_board_link';

const MILL = `[switch]
spindle.enable = true
spindle.input_on_command = M3
spindle.input_off_command = M5
spindle.output_type = digital
spindle_pwm.enable = true
spindle_pwm.input_on_command = M3
spindle_pwm.input_off_command = M5
spindle_pwm.output_type = hwpwm   # comment
fan.enable = false
fan.input_on_command = M106
fan.input_off_command = M107
[pwm1]
`;

describe('outputs from the configuration', () => {
    it('offers one control per pair of codes, only for enabled switches', () => {
        const found = config_controls(MILL);
        expect(found.switches).toEqual([{ name: 'spindle, spindle_pwm', on: 'M3', off: 'M5', max_level: 100 }]);
        expect(found.has_laser).toBe(false);
        expect(config_controls('[laser]\nenable = true\n').has_laser).toBe(true);
    });
    it('writes the lines, keeping the level in range', () => {
        const [spindle] = config_controls(MILL).switches;
        expect(spindle === undefined ? '' : switch_on_line(spindle, 140)).toBe('M3 S100');
        expect(spindle === undefined ? '' : switch_on_line(spindle, null)).toBe('M3');
        expect(laser_scale_line(50)).toBe('M221 S50');
    });
});

describe('why a board link failed', () => {
    it('names the loopback restriction only from another host', () => {
        expect(explain_link('ws://127.0.0.1:9015/command', '192.168.1.5', 'connection failed', false)).toContain('only answers on the computer');
        expect(explain_link('ws://127.0.0.1:9015/command', 'localhost', 'connection failed', false)).toContain('12 network clients');
        expect(explain_link('ws://127.0.0.1:9015/command', 'localhost', 'closed', true)).toContain('restarts');
    });
});
