import { describe, expect, it } from 'vitest';
import { ABORT, allowed, jog_line, parse_status, play_line } from '../workshop/control_commands';

describe('control commands', () => {
    it('builds jog lines with a sign and a feed', () => {
        expect(jog_line('X', 10, 3000)).toBe('$J -r X10 F3000');
        expect(jog_line('Z', -0.1, 600)).toBe('$J -r Z-0.1 F600');
    });
    it('plays a file by path and aborts with Ctrl+X', () => {
        expect(play_line('/sd/gcode/part.gcode')).toBe('play /sd/gcode/part.gcode');
        expect(ABORT.charCodeAt(0)).toBe(24);
    });
    it('reads the machine state from a status report', () => {
        expect(parse_status('<Idle|MPos:0.000,0.000,0.000|WPos:0,0,0>')).toBe('idle');
        expect(parse_status('<Hold:0|MPos:1,2,3>')).toBe('hold');
        expect(parse_status('<Weird|MPos:1,2,3>')).toBe('unknown');
        expect(parse_status('ok')).toBeNull();
    });
    it('offers only controls that make sense', () => {
        expect(allowed('run')).toMatchObject({ jog: false, hold: true, resume: false, play: false });
        expect(allowed('hold')).toMatchObject({ resume: true, hold: false });
        expect(allowed('alarm')).toMatchObject({ unlock: true, jog: false });
        expect(allowed(null)).toMatchObject({ jog: true, home: true });
    });
});

import { pendant_can_jog } from '../workshop/control_commands';
describe('pendant jog gate', () => {
    it('allows clicks during a jog but not in alarm, hold or homing', () => {
        expect(pendant_can_jog('run')).toBe(true);
        expect(pendant_can_jog('idle')).toBe(true);
        expect(pendant_can_jog(null)).toBe(true);
        for (const state of ['alarm', 'hold', 'home'] as const) expect(pendant_can_jog(state)).toBe(false);
    });
});
