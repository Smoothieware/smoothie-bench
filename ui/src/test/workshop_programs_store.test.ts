// External
import 'fake-indexeddb/auto';
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createApp } from 'vue';

// Ours
import { services_key } from '../services';
import { UNASSIGNED, use_workshop_programs } from '../stores/workshop_programs';
import { draft_content, is_dirty } from '../workshop/program_draft';
import { FakeCard, card_services } from './workshop_fake_card';

let serial = 0;
let card: FakeCard;
let storage: string;

/** A browser tab: its own store over the same browser storage and card. */
function tab() {
    const app = createApp({});
    const pinia = createPinia();
    app.use(pinia);
    app.provide(services_key, card_services(card, storage));
    setActivePinia(pinia);
    return app.runWithContext(() => use_workshop_programs());
}
type Programs = ReturnType<typeof tab>;
async function edited(programs: Programs, name: string, text: string) {
    await programs.open('b1', { name, edit: true });
    const draft = programs.card('b1').drafts.get(programs.card('b1').editing ?? '');
    if (draft === undefined) throw new Error('no editor');
    programs.edit(draft, text);
    return draft;
}

beforeEach(() => { card = new FakeCard(); storage = String(++serial); });

describe('program drafts and card files', () => {
    it('replaces exactly the version that was opened, keeping mark and line endings', async () => {
        card.put('a.nc', '﻿G0 X1\r\nG0 X2\r\n');
        const programs = tab();
        const draft = await edited(programs, 'a.nc', 'G0 X1\nG0 X3\n');
        expect(await programs.save('b1', draft.key)).toBe(true);
        expect(card.text('a.nc')).toBe('﻿G0 X1\r\nG0 X3\r\n');
        expect(is_dirty(draft)).toBe(false);
    });

    it('uploads a file chosen while the card is being read, instead of dropping it', async () => {
        const programs = tab();
        const reading = programs.refresh('b1');
        expect(programs.card('b1').busy).toBe(true);
        const both = [new File(['G0 X1\n'], 'a.nc'), new File(['G0 X2\n'], 'b.nc')].map(file => programs.upload('b1', file));
        expect(await Promise.all([reading, ...both])).toEqual([true, true, true]);
        expect([card.text('a.nc'), card.text('b.nc')]).toEqual(['G0 X1\n', 'G0 X2\n']);
    });

    it('never overwrites an outside edit of the same length, and saves a copy instead', async () => {
        card.put('a.nc', 'G0 X1\n');
        const programs = tab();
        const draft = await edited(programs, 'a.nc', 'G0 X2\n');
        card.before_change = () => card.put('a.nc', 'G0 X9\n');
        expect(await programs.save('b1', draft.key)).toBe(false);
        expect([card.text('a.nc'), draft.conflict, draft.text, card.changes]).toEqual(['G0 X9\n', 'changed', 'G0 X2\n', []]);
        expect(await programs.save_copy('b1', draft.key, 'a-2.nc')).toBe(true);
        expect([card.text('a.nc'), card.text('a-2.nc')]).toEqual(['G0 X9\n', 'G0 X2\n']);
    });

    it('recognises a save whose answer was lost, without writing twice', async () => {
        card.put('a.nc', 'G0 X1\n');
        const programs = tab();
        const draft = await edited(programs, 'a.nc', 'G0 X2\n');
        card.is_answer_lost = true;
        expect(await programs.save('b1', draft.key)).toBe(true);
        expect([card.changes, is_dirty(draft)]).toEqual([['replace a.nc'], false]);
    });

    it('keeps the text when the card cannot be reached', async () => {
        card.put('a.nc', 'G0 X1\n');
        const programs = tab();
        const draft = await edited(programs, 'a.nc', 'G0 X2\n');
        card.is_offline = true;
        expect(await programs.save('b1', draft.key)).toBe(false);
        expect([draft.text, draft.conflict, programs.card('b1').error !== '']).toEqual(['G0 X2\n', 'unverified', true]);
        card.is_offline = false;
        expect(await programs.save('b1', draft.key)).toBe(true);
        expect(card.text('a.nc')).toBe('G0 X2\n');
    });

    it('brings unsaved text back after a reload, offline too, and on no other board', async () => {
        card.put('a.nc', 'G0 X1\n');
        const before = tab();
        await edited(before, 'a.nc', 'G0 X2\n');
        await before.flush_all();
        card.is_offline = true;
        const after = tab();
        await after.hydrate();
        const draft = after.dirty_draft('b1', 'a.nc');
        expect(draft && draft_content(draft)).toBe('G0 X2\n');
        expect(after.card('b2').drafts.size).toBe(0);
        expect(card.changes).toEqual([]);
        if (draft === undefined) return;
        card.is_offline = false;
        card.put('a.nc', 'G0 X5\n');
        await after.open_draft('b1', draft.key);
        expect([draft.conflict, draft.text]).toEqual(['changed', 'G0 X2\n']);
    });

    it('keeps both texts when two tabs edit one recovered draft', async () => {
        const first = tab();
        const draft = first.import_program({ board_id: 'b1', name: 'a.nc', raw: 'G0\n', source: 'dropped' });
        await first.flush_all();
        const second = tab();
        await second.hydrate();
        const other = second.dirty_draft('b1', 'a.nc');
        if (other === undefined) throw new Error('not recovered');
        second.edit(other, 'second\n');
        await second.flush_all();
        first.edit(draft, 'first\n');
        await first.flush_all();
        await vi.waitFor(async () => {
            const reader = tab();
            await reader.hydrate();
            expect([...reader.card('b1').drafts.values()].map(row => row.text).sort()).toEqual(['first\n', 'second\n']);
        });
    });

    it('warns about a taken name after the first save, when the card could not be listed before', async () => {
        const programs = tab();
        card.is_offline = true;
        expect(await programs.refresh('b1').then(() => programs.card('b1').is_listed)).toBe(false);
        const first = programs.import_program({ board_id: 'b1', name: 'a.nc', raw: 'G0 X1\n', source: 'dropped' });
        card.is_offline = false;
        expect(await programs.save('b1', first.key)).toBe(true);
        programs.close_editor('b1');
        const again = programs.import_program({ board_id: 'b1', name: 'a.nc', raw: 'G0 X2\n', source: 'dropped' });
        expect([again.conflict, card.text('a.nc')]).toEqual(['exists', 'G0 X1\n']);
    });

    it('opens an imported file without touching the card and asks for another name when it is taken', async () => {
        card.put('a.nc', 'G0 X1\n');
        const programs = tab();
        await programs.refresh('b1');
        const draft = programs.import_program({ board_id: 'b1', name: 'A.nc', raw: 'G0 X2\n', source: 'dropped' });
        expect([draft.conflict, card.changes]).toEqual(['exists', []]);
        expect(await programs.save('b1', draft.key)).toBe(false);
        expect(card.text('a.nc')).toBe('G0 X1\n');
    });

    it('gives a draft without a machine a destination, still without writing', async () => {
        const programs = tab();
        const draft = programs.import_program({ board_id: UNASSIGNED, name: 'a.nc', raw: 'G0 X2\n', source: 'dropped' });
        const placed = programs.assign(draft, 'b1');
        // The original goes only once its copy is safely stored.
        await vi.waitFor(() => expect(programs.card(UNASSIGNED).drafts.size).toBe(0));
        expect([placed.board_id, card.changes]).toEqual(['b1', []]);
        expect(await programs.save('b1', placed.key)).toBe(true);
        expect(card.text('a.nc')).toBe('G0 X2\n');
    });

    it('deletes only the version the first press saw', async () => {
        card.put('a.nc', 'G0 X1\n');
        const programs = tab();
        await programs.refresh('b1');
        await programs.doom('b1', 'a.nc');
        card.before_change = () => card.put('a.nc', 'G0 X9\n');
        await programs.remove('b1');
        expect(card.text('a.nc')).toBe('G0 X9\n');
        await programs.doom('b1', 'a.nc');
        await programs.remove('b1');
        expect(card.files.size).toBe(0);
    });

    it('replaces an upload only on the version that was asked about', async () => {
        card.put('a.nc', 'G0 X1\n');
        const programs = tab();
        await programs.upload('b1', new File(['new'], 'a.nc'));
        expect(programs.card('b1').replacement).not.toBeNull();
        card.put('a.nc', 'G0 X9\n');
        await programs.replace('b1');
        expect(card.text('a.nc')).toBe('G0 X9\n');
        await programs.upload('b1', new File(['new'], 'a.nc'));
        await programs.replace('b1');
        expect(card.text('a.nc')).toBe('new');
    });
});
