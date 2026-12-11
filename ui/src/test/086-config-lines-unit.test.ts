// External
import { describe, expect, it } from 'vitest';

// Ours
import { config_lines, matching_lines } from '../components/configuration/compatibility/config_lines';

describe('config file lines', () => {
    const lines = config_lines('# head\n[laser]\nenable = true # on\npwm_pin = PWM1_1\nodd\n');

    it('splits sections, settings and comments without losing text', () => {
        expect(lines.map(line => line.kind)).toEqual(['comment', 'section', 'setting', 'setting', 'other']);
        expect(lines[2]).toMatchObject({ number: 3, key: 'enable =', value: ' true', comment: ' # on' });
        for (const line of lines) expect(line.key + line.value + line.comment).toBe(line.text);
    });

    it('finds lines ignoring case', () => {
        expect(matching_lines(lines, 'PWM1')).toEqual([4]);
        expect(matching_lines(lines, ' ')).toEqual([]);
    });
});
