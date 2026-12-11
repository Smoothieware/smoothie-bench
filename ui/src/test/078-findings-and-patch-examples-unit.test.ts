// External
import { describe, expect, it } from 'vitest';

// Ours
import type { MachineDefinition, ValidationReport } from '@shared-types/generated';
import { findings_by_section, findings_for_path } from '../stores/definition_findings';
import { apply_patches } from '../stores/definition_patch';
import type { DefinitionPatch } from '../stores/definition_patch';

const report = {
    errors: [{ code: 'a', severity: 'error', path: '/axes/0/max', message: 'm', suggestion: null }],
    warnings: [{ code: 'b', severity: 'warning', path: '/nowhere', message: 'm', suggestion: null }],
    compatibility: { findings: [{ code: 'c', severity: 'error', subject: { kind: 'kinematics' } }] },
} as unknown as ValidationReport;

describe('finding helpers', () => {
    it('matches the exact path and children, not lookalikes', () => {
        expect(findings_for_path({ report, path: '/axes/0/max' })).toHaveLength(1);
        expect(findings_for_path({ report, path: '/axes' })).toHaveLength(1);
        expect(findings_for_path({ report, path: '/axe' })).toHaveLength(0);
        expect(findings_for_path({ report: null, path: '/axes' })).toHaveLength(0);
    });

    it('groups by section, unknown paths under the overview', () => {
        const grouped = findings_by_section({ report, definition: { peripherals: [] } as unknown as MachineDefinition });
        expect(grouped.get('axes')?.definition).toHaveLength(1);
        expect(grouped.get('overview')?.definition).toHaveLength(1);
        expect(grouped.get('kinematics')?.compatibility).toHaveLength(1);
    });
});

/** Freezes every object so that a patch mutating its input throws. */
function frozen<T>(value: T): T {
    if (typeof value === 'object' && value !== null) {
        Object.values(value).forEach(frozen);
        Object.freeze(value);
    }
    return value;
}

const base = frozen({
    axes: [{ max: 300, steps: 80 }, { max: 200, steps: 100 }], inputs: [], endstops: [], actuators: [], kinematics: { type: 'cartesian' },
    peripherals: [{ type: 'tool_changer', slots: [1, 2, 3] }],
});

/** One row of plan 08 S8.19. */
const rows: [string, DefinitionPatch[]][] = [
    ['set X travel', [{ op: 'set', path: '/axes/0/max', value: 320 }]],
    ['add a spindle', [{ op: 'add', path: '/peripherals/-', value: { type: 'spindle' } }]],
    ['add a laser', [{ op: 'add', path: '/peripherals/-', value: { type: 'laser' } }]],
    ['add an endstop', [{ op: 'add', path: '/inputs/-', value: { input_id: 'i' } }, { op: 'add', path: '/endstops/-', value: { endstop_id: 'e' } }]],
    ['switch kinematics', [{ op: 'set', path: '/kinematics', value: { type: 'delta' } }, { op: 'set', path: '/axes', value: [] }, { op: 'set', path: '/actuators', value: [1] }]],
    ['copy steps', [{ op: 'set', path: '/axes/1/steps', value: 80 }]],
    ['reorder slots', [{ op: 'move', from: '/peripherals/0/slots/2', path: '/peripherals/0/slots/0' }]],
    ['apply a definition suggestion', [{ op: 'set', path: '', value: { axes: [] } }]],
];

describe('patch examples', () => {
    it.each(rows)('%s: undo restores the exact object and redo the change', (_name, patches) => {
        const done = apply_patches({ document: base, patches });
        if (!done.is_ok) throw new Error(done.error);
        const undone = apply_patches({ document: done.document, patches: done.inverses });
        if (!undone.is_ok) throw new Error(undone.error);
        expect(undone.document).toEqual(base);
        const redone = apply_patches({ document: undone.document, patches });
        expect(redone.is_ok && redone.document).toEqual(done.document);
    });

    it('fails on a removed path with a message and leaves the document alone', () => {
        const result = apply_patches({ document: base, patches: [{ op: 'set', path: '/axes/7/max', value: 1 }] });
        expect(result.is_ok).toBe(false);
        expect(base.axes[0]?.max).toBe(300);
    });
});
