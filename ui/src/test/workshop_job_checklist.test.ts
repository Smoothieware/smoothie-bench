import { describe, expect, it } from 'vitest';

import type { Item } from '@shared-types/generated';
import { job_checklist } from '../workshop/job_checklist';

const fitted = (id: string, kind: string, mount: unknown, hold = 'resting'): Item => ({ item_id: id, name: id, kind, state: { hold }, location: { on_machine: { machine: 'm1', mount } } }) as unknown as Item;
const STOCK = fitted('block', 'stock', { work_area: { x_mm: 0, y_mm: 0, yaw_deg: 0 } });

describe('job setup list', () => {
    it('warns about loose stock, a missing tool and an unset zero', () => {
        const lines = job_checklist([STOCK], 'm1', false, false);
        expect(lines.map(line => [line.key, line.is_ok])).toEqual([['stock', false], ['tool', false], ['zero', false]]);
        expect(lines[0]?.text).toContain('only rests');
    });
    it('is satisfied by held stock, a tool and a zero', () => {
        const held = fitted('block', 'stock', { work_area: { x_mm: 0, y_mm: 0, yaw_deg: 0 } }, 'clamped');
        expect(job_checklist([held, fitted('bit', 'tool', 'tool_mount')], 'm1', true, false).every(line => line.is_ok)).toBe(true);
    });
    it('asks a printer only about the zero', () => { expect(job_checklist([], 'm1', false, true).map(line => line.key)).toEqual(['zero']); });
});
