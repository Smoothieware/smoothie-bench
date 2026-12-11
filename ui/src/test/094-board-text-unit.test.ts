// External
import 'fake-indexeddb/auto';
import { describe, expect, it } from 'vitest';

// Ours
import { line_diff } from '../format/line_diff';
import { DexieTextDrafts, is_text_draft } from '../persistence/text_drafts';

describe('board file editing', () => {
    it('compares texts line by line', () => {
        expect(line_diff('a\nb\nc', 'a\nx\nc').map(line => `${line.kind}:${line.text}`))
            .toEqual(['same:a', 'removed:b', 'added:x', 'same:c']);
        expect(line_diff('a', 'a\nb').at(-1)).toEqual({ kind: 'added', text: 'b' });
    });

    it('keeps one draft per board and file and forgets it', async () => {
        const drafts = new DexieTextDrafts('test-text-drafts');
        const draft = { board_id: 'board0', file: 'config', text: 'one', base_etag: 'e', saved_at_ms: 1 };
        await drafts.save(draft);
        await drafts.save({ ...draft, text: 'two' });
        await drafts.save({ ...draft, file: 'simulation_ini' });
        expect((await drafts.load('board0', 'config'))?.text).toBe('two');
        await drafts.remove('board0', 'config');
        expect(await drafts.load('board0', 'config')).toBeNull();
        expect(await drafts.load('board0', 'simulation_ini')).not.toBeNull();
        expect(is_text_draft({ board_id: 'b' })).toBe(false);
    });
});
