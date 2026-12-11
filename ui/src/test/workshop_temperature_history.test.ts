import { describe, expect, it } from 'vitest';

import { parse_report } from '../workshop/status_report';
import { HISTORY_LIMIT, MATERIAL_PRESETS, with_report } from '../workshop/temperature_history';

describe('temperature history', () => {
    it('keeps readings per controller and never more than the limit', () => {
        const report = parse_report('<Idle|MPos:0,0,0|WPos:0,0,0|F:0,100|T:21.0,200.0|B:20.0,60.0>');
        let history = {};
        for (let at = 0; at < HISTORY_LIMIT + 10; at += 1) history = with_report(history, report ?? (() => { throw new Error('no report'); })(), at);
        const record = history as Record<string, { at_s: number }[]>;
        expect(Object.keys(record).sort()).toEqual(['B', 'T']);
        expect(record['T']).toHaveLength(HISTORY_LIMIT);
        expect(record['T']?.[0]?.at_s).toBe(10);
    });
    it('offers a cool down that switches both heaters off', () => {
        expect(MATERIAL_PRESETS.find(preset => preset.name === 'Cool down')).toMatchObject({ hotend_c: 0, bed_c: 0 });
    });
});
