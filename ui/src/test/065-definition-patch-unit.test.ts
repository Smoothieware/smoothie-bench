// External
import { describe, expect, it } from 'vitest';

// Ours
import { COALESCE_MS, EMPTY_HISTORY, HISTORY_LIMIT, record } from '../stores/definition_history';
import { apply_patch, apply_patches, merge_patches, read_pointer } from '../stores/definition_patch';
import type { DefinitionPatch } from '../stores/definition_patch';

/** SYNTHETIC document, frozen so any mutation throws. */
function document_(): Record<string, unknown> {
    const freeze = <T>(value: T): T => {
        if (typeof value === 'object' && value !== null) Object.values(value).forEach(freeze);
        return Object.freeze(value);
    };
    return freeze({ name: 'm', axes: [{ id: 'x', max: 300 }, { id: 'y', max: 200 }], inputs: [], 'a/b': 1 });
}

const cases: [string, DefinitionPatch][] = [
    ['set a nested value', { op: 'set', path: '/axes/0/max', value: 320 }],
    ['set a new member', { op: 'set', path: '/description', value: 'd' }],
    ['set the whole document', { op: 'set', path: '', value: { name: 'other' } }],
    ['append', { op: 'add', path: '/inputs/-', value: { input_id: 'probe' } }],
    ['insert', { op: 'add', path: '/axes/1', value: { id: 'z' } }],
    ['remove an item', { op: 'remove', path: '/axes/0' }],
    ['remove a member', { op: 'remove', path: '/name' }],
    ['move an item', { op: 'move', from: '/axes/1', path: '/axes/0' }],
    ['an escaped member', { op: 'set', path: '/a~1b', value: 2 }],
];

describe('definition patches', () => {
    it.each(cases)('should %s and restore the exact document on undo', (_name, patch) => {
        const before = document_();
        const done = apply_patch({ document: before, patch });
        if (!done.is_ok) throw new Error(done.error);
        expect(done.document).not.toEqual(before);
        const back = apply_patch({ document: done.document, patch: done.inverse });
        if (!back.is_ok) throw new Error(back.error);
        expect(back.document).toEqual(before);
        const again = apply_patch({ document: back.document, patch });
        expect(again.is_ok && again.document).toEqual(done.document);
    });

    it.each<DefinitionPatch>([
        { op: 'set', path: '/axes/7/max', value: 1 },
        { op: 'set', path: '/axes/2', value: 1 },
        { op: 'remove', path: '/missing' },
        { op: 'remove', path: '/axes/-' },
        { op: 'add', path: '/axes/5', value: 1 },
        { op: 'set', path: '/name/first', value: 1 },
        { op: 'move', from: '/axes/9', path: '/axes/0' },
        { op: 'set', path: 'name', value: 1 },
    ])('should refuse $op $path without changing anything', patch => {
        expect(apply_patch({ document: document_(), patch }).is_ok).toBe(false);
    });

    it('should apply a group entirely or not at all and undo it in reverse order', () => {
        const before = document_();
        const group: DefinitionPatch[] = [
            { op: 'add', path: '/inputs/-', value: { input_id: 'a' } },
            { op: 'set', path: '/inputs/0/pin', value: 'PD0' },
        ];
        const done = apply_patches({ document: before, patches: group });
        if (!done.is_ok) throw new Error(done.error);
        const back = apply_patches({ document: done.document, patches: done.inverses });
        expect(back.is_ok && back.document).toEqual(before);
        const bad = apply_patches({ document: before, patches: [...group, { op: 'remove', path: '/nope' }] });
        expect(bad.is_ok).toBe(false);
    });

    it('should turn a merge patch into edits', () => {
        const before = { name: 'm', list: [1], nested: { keep: 1, drop: 2 } };
        const patches = merge_patches(before, { list: [2, 3], nested: { drop: null, add: 4 }, absent: null });
        const done = apply_patches({ document: before, patches });
        expect(done.is_ok && done.document).toEqual({ name: 'm', list: [2, 3], nested: { keep: 1, add: 4 } });
        expect(read_pointer(before, '/list/0').value).toBe(1);
    });
});

describe('definition history', () => {
    const step = (field: string | null, at_ms: number, value: number) =>
        ({ field, at_ms, inverses: [{ op: 'set', path: '/x', value } as DefinitionPatch] });

    it('should join quick edits of one field and keep the oldest value', () => {
        let history = record(EMPTY_HISTORY, step('/x', 0, 0));
        history = record(history, step('/x', COALESCE_MS - 1, 1));
        expect(history.undo).toHaveLength(1);
        expect(history.undo[0]?.inverses).toEqual(step('/x', 0, 0).inverses);
        history = record(history, step('/y', COALESCE_MS, 2));
        history = record(history, step('/y', 3 * COALESCE_MS, 3));
        expect(history.undo).toHaveLength(3);
    });

    it('should keep a bounded number of steps', () => {
        let history = EMPTY_HISTORY;
        for (let i = 0; i < HISTORY_LIMIT + 5; i += 1) history = record(history, step(null, i, i));
        expect(history.undo).toHaveLength(HISTORY_LIMIT);
    });
});
