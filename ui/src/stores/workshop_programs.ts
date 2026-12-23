// External
import { defineStore } from 'pinia';
import { onScopeDispose, reactive, ref, watch } from 'vue';

// Ours
import type { SdEntry } from '@shared-types/generated';
import { unique_id } from '../format/unique_id';
import type { DraftSource } from '../persistence/program_drafts';
import { use_services } from '../services';
import { create_file, delete_file, replace_file } from '../workshop/card_writer';
import type { CardWrite } from '../workshop/card_writer';
import { DraftSaver } from '../workshop/draft_saver';
import { DEFAULT_WORKSHOP_ID } from '../workshop/machine_contents';
import { GCODE_DIR, UNASSIGNED, create_draft, draft_content, draft_path, is_dirty, recover_draft } from '../workshop/program_draft';
import type { ProgramDraft } from '../workshop/program_draft';
import { free_name, name_problem, program_bytes, same_name } from '../workshop/program_text';
import { use_workshop_recents } from './workshop_recents';

export { GCODE_DIR, UNASSIGNED };

/** A file the player reviewed: what is on the card under this name, at this version. */
export interface ReviewedFile { name: string; text: string; etag: string | null }

/** Programs of one board's card, and the documents bound for it. */
export interface ProgramCard {
    files: SdEntry[];
    /** Whether `files` is a successful listing (an unread card is not an empty one). */
    is_listed: boolean;
    drafts: Map<string, ProgramDraft>;
    /** Key of the document in the editor. */
    editing: string | null;
    preview: ReviewedFile | null;
    /** A file waiting for its second Delete press, with the version that press may delete. */
    doomed: { name: string; etag: string } | null;
    /** An upload waiting for Replace, with the version it may replace. */
    replacement: { file: File; etag: string } | null;
    busy: boolean;
    notice: string;
    error: string;
}

const UNCONFIRMED = 'The card did not answer. Refresh to see what it holds; your draft is kept.';

/** One board owns each document, even if its window closes while a write is in flight. */
export const use_workshop_programs = defineStore('workshop_programs', () => {
    const cards = reactive(new Map<string, ProgramCard>());
    /** Key of the document the laptop should bring into view, after a drop. */
    const spotlight = ref<string | null>(null);
    /** False once the browser refused to keep drafts. */
    const is_storage_ok = ref(true);
    const { sd_cards: sd, program_drafts: storage } = use_services();
    const recents = use_workshop_recents();
    const tab_id = unique_id();
    const saver = new DraftSaver({
        storage, workshop_id: DEFAULT_WORKSHOP_ID, tab_id,
        on_branch(draft, other) {
            if (!known(other.draft_id)) add(recover_draft(other));
            const times = [draft.saved_at_ms, other.saved_at_ms].map(at => at === null ? 'just now' : new Date(at).toLocaleTimeString('en-GB'));
            card(draft.board_id).notice = `${draft.name} was also edited in another tab (${times[1]}). Both versions are kept; this one was last saved at ${times[0]}.`;
        },
    });

    /** The state of one card; `UNASSIGNED` holds the documents without a destination. */
    function card(id: string): ProgramCard {
        const existing = cards.get(id);
        if (existing !== undefined) return existing;
        const created: ProgramCard = reactive({
            files: [], is_listed: false, drafts: new Map(), editing: null, preview: null, doomed: null, replacement: null, busy: false, notice: '', error: '',
        });
        cards.set(id, created);
        return created;
    }

    /** Files a document under its board and answers the reactive one. */
    function add(draft: ProgramDraft): ProgramDraft {
        const { drafts } = card(draft.board_id);
        drafts.set(draft.key, draft);
        return drafts.get(draft.key) ?? draft;
    }

    /** Whether a recovery row is already open in this tab. */
    function known(draft_id: string): ProgramDraft | undefined {
        for (const state of cards.values()) for (const draft of state.drafts.values()) if (draft.draft_id === draft_id) return draft;
        return undefined;
    }

    let hydration: Promise<void> | null = null;
    /** Brings back the documents kept by the browser. What is already open in this tab stays as it is. */
    function hydrate(): Promise<void> {
        hydration ??= (async () => {
            const rows = await storage.list(DEFAULT_WORKSHOP_ID);
            is_storage_ok.value = rows !== null;
            const present = new Set(rows?.map(row => row.draft_id));
            for (const state of cards.values()) for (const draft of state.drafts.values()) {
                // Another tab removed the row: this text is now held here alone.
                if (rows !== null && draft.local === 'saved' && !present.has(draft.draft_id)) draft.local = 'failed';
            }
            for (const row of rows ?? []) if (!known(row.draft_id)) add(recover_draft(row));
        })().finally(() => { hydration = null; });
        return hydration;
    }

    /** Resolves when the running card operation ends. */
    function idle(state: ProgramCard): Promise<void> {
        return new Promise(resolve => { watch(() => state.busy, () => resolve(), { once: true, flush: 'sync' }); });
    }

    /** One card operation at a time, also across laptop close and reopen. Answers false when the card is busy. */
    async function run(id: string, operation: (state: ProgramCard) => Promise<void>): Promise<boolean> {
        const state = card(id);
        if (state.busy) return false;
        state.busy = true;
        state.error = '';
        state.notice = '';
        try { await operation(state); }
        catch (error) { state.error = error instanceof Error ? error.message : 'Card operation failed.'; }
        finally { state.busy = false; }
        return true;
    }

    /** Absence of the folder is normal on a fresh card. A failed listing is not an empty folder. */
    async function list(id: string, state: ProgramCard): Promise<boolean> {
        const root = await sd.list(id, '');
        if (!root.is_ok) { state.error = root.error.message; return false; }
        if (root.value.items.some(entry => entry.kind !== 'file' && same_name(entry.name, GCODE_DIR))) {
            const result = await sd.list(id, GCODE_DIR);
            if (!result.is_ok) { state.error = result.error.message; return false; }
            state.files = result.value.items.filter(entry => entry.kind === 'file');
        } else {
            state.files = [];
        }
        state.is_listed = true;
        // A new document learns of a file with its name before anybody presses Save.
        for (const draft of state.drafts.values()) {
            if (draft.original === null && draft.conflict !== 'unverified') {
                draft.conflict = state.files.some(file => same_name(file.name, draft.name)) ? 'exists' : null;
            }
        }
        return true;
    }

    /** Reads the directory again. Open documents keep their text. */
    function refresh(id: string): Promise<boolean> {
        return run(id, async state => { state.preview = state.doomed = state.replacement = null; await list(id, state); });
    }

    /** The newest document with unsaved changes for a card file, if any. */
    function dirty_draft(id: string, name: string): ProgramDraft | undefined {
        return [...card(id).drafts.values()].filter(draft => same_name(draft.name, name) && is_dirty(draft)).at(-1);
    }

    /** Puts a document in the editor. A document equal to its card file is not kept behind it. */
    function select(state: ProgramCard, key: string | null): void {
        const previous = state.drafts.get(state.editing ?? '');
        if (previous !== undefined && previous.key !== key) {
            if (is_dirty(previous)) void saver.flush(previous);
            else state.drafts.delete(previous.key);
        }
        state.editing = key;
    }

    /** Names already used on a card or by its documents. */
    function taken_names(id: string): string[] {
        const state = card(id);
        return [...state.files.map(file => file.name), ...[...state.drafts.values()].map(draft => draft.name)];
    }

    /** Opens an empty, named document without touching the board. */
    function begin(id: string, name: string): boolean {
        const state = card(id);
        state.notice = '';
        state.error = name_problem(name) ?? (taken_names(id).some(used => same_name(used, name))
            ? 'A file or draft already has this name. Open it or choose another name.' : '');
        if (state.error) return false;
        import_program({ board_id: id, name, raw: '', source: 'new' });
        return true;
    }

    /** Opens text from outside the card as a new document. Nothing is written to a card, and no open document is replaced. */
    function import_program(parameters: { board_id: string; name: string; raw: string; source: DraftSource }): ProgramDraft {
        const { board_id, name, raw, source } = parameters;
        const state = card(board_id);
        const draft = create_draft({ board_id, name, source, imported: source === 'new' ? null : raw });
        if (taken_names(board_id).some(used => same_name(used, name))) draft.conflict = 'exists';
        const opened = add(draft);
        select(state, opened.key);
        state.preview = null;
        saver.touch(opened);
        void saver.flush(opened);
        return opened;
    }

    /** Takes an edit of the text. It counts as unsaved at once. */
    function edit(draft: ProgramDraft, text: string): void {
        if (draft.text === text) return;
        draft.text = text;
        draft.revision += 1;
        saver.touch(draft);
    }

    /** Compares a document's baseline with the card. Only a matching card file may be replaced. */
    async function verify(id: string, state: ProgramCard, draft: ProgramDraft): Promise<void> {
        if (draft.original === null) {
            if (!await list(id, state)) return;
            const existing = state.files.find(file => same_name(file.name, draft.name));
            draft.conflict = existing === undefined ? null : 'exists';
            if (existing === undefined || existing.name !== draft.name) return;
        }
        const current = await sd.read_program(id, draft_path(draft));
        // An earlier save whose answer was lost may have reached the card after all.
        if (current.is_ok && current.value.etag !== null && is_dirty(draft) && current.value.text === draft_content(draft)) {
            state.notice = `${draft.name} is already on the card exactly as edited.`;
            await settle(state, draft, { name: draft.name, content: current.value.text, etag: current.value.etag });
            return;
        }
        if (draft.original === null) return;
        if (!current.is_ok) {
            draft.conflict = current.error.code === 'sd_file_not_found' ? 'missing' : current.error.code === 'invalid_request' ? 'changed' : 'unverified';
            return;
        }
        // The same name is no evidence. The same tag or the same characters are.
        const is_same = current.value.etag !== null && (current.value.etag === draft.base_etag || current.value.text === draft.original);
        draft.conflict = is_same ? null : 'changed';
        if (is_same) draft.base_etag = current.value.etag;
    }

    /** Shows a document's local text at once, then compares it with the card. */
    async function open_draft(id: string, key: string): Promise<void> {
        const state = card(id);
        const draft = state.drafts.get(key);
        if (draft === undefined) return;
        select(state, key);
        state.preview = null;
        if (id !== UNASSIGNED) await run(id, () => verify(id, state, draft));
    }

    /** Opens a card file for editing, or its unsaved document when there is one. A preview always reads the card. */
    async function open(id: string, request: { name: string; edit: boolean }): Promise<void> {
        const { name } = request;
        const local = request.edit ? dirty_draft(id, name) : undefined;
        if (local !== undefined) { await open_draft(id, local.key); return; }
        await run(id, async state => {
            state.preview = null;
            const result = await sd.read_program(id, `${GCODE_DIR}/${name}`);
            if (!result.is_ok) {
                state.error = `Cannot read ${name}. ${result.error.message}`;
                if (result.error.code === 'sd_file_not_found') await list(id, state);
                return;
            }
            recents.note_program(id, name);
            const { text, etag } = result.value;
            if (!request.edit) { state.preview = { name, text, etag }; return; }
            const opened = add(create_draft({ board_id: id, name, source: 'card', original: text, base_etag: etag }));
            if (etag === null) opened.conflict = 'unverified';
            select(state, opened.key);
        });
    }

    /** Moves a document onto the version now on the card. Text typed since the save was started stays unsaved, on the new baseline. */
    async function settle(state: ProgramCard, draft: ProgramDraft, saved: { name: string; content: string; etag: string }): Promise<void> {
        Object.assign(draft, { name: saved.name, source: 'card', original: saved.content, imported: null, base_etag: saved.etag, conflict: null });
        recents.note_program(draft.board_id, saved.name);
        if (is_dirty(draft)) {
            draft.revision += 1;
            saver.touch(draft);
            await saver.flush(draft);
            return;
        }
        if (await saver.forget(draft)) { if (!is_dirty(draft)) draft.local = 'unchanged'; return; }
        state.notice += ' Another tab has newer unsaved text for this program; it is kept in the drafts.';
        await hydrate();
    }

    /** Explains a write that did not end with the file on the card. */
    function report(state: ProgramCard, name: string, result: Exclude<CardWrite, { kind: 'done' | 'pending' }>): void {
        state.error = result.kind === 'conflict'
            ? (result.is_missing ? `${name} is no longer on the card. Nothing was written.` : `${name} changed on the card. Nothing was overwritten.`)
            : result.kind === 'uncertain' ? `${UNCONFIRMED} ${result.message}` : `${name} was not changed. ${result.message}`;
    }

    /** Saves a document: an edited card file replaces exactly the version it started from; anything else becomes a new file. */
    async function save(id: string, key: string): Promise<boolean> {
        let is_saved = false;
        const started = await run(id, async state => {
            const draft = state.drafts.get(key);
            if (draft === undefined || !is_dirty(draft)) return;
            // The edit survives a crash of the page during the save.
            void saver.flush(draft);
            if (draft.conflict !== null) await verify(id, state, draft);
            if (!is_dirty(draft)) { is_saved = true; return; }
            if (draft.conflict !== null || (draft.original !== null && draft.base_etag === null)) {
                state.error = 'Not saved. Resolve the note above the editor first.';
                return;
            }
            is_saved = draft.original === null ? await store_new(id, state, { draft, name: draft.name }) : await store_edit(id, state, draft);
            // A save reached the card, so it can be listed now even when an earlier listing failed.
            if (is_saved || state.is_listed) { const { error } = state; await list(id, state); state.error = error || state.error; }
        });
        if (!started) card(id).notice = 'The card is still busy with the previous operation. Save again when it has finished.';
        return is_saved;
    }

    /** Replaces the card file a document was read from. */
    async function store_edit(id: string, state: ProgramCard, draft: ProgramDraft): Promise<boolean> {
        const sent = { name: draft.name, content: draft_content(draft) };
        const result = await replace_file(sd, { board_id: id, name: sent.name, content: new Blob([program_bytes(sent.content)]), etag: draft.base_etag ?? '' });
        if (result.kind === 'done') {
            state.notice = `Saved ${sent.name} to the card.`;
            if (state.preview !== null && same_name(state.preview.name, sent.name)) state.preview = { name: sent.name, text: sent.content, etag: result.etag };
            await settle(state, draft, { ...sent, etag: result.etag });
            return true;
        }
        if (result.kind === 'conflict') draft.conflict = result.is_missing ? 'missing' : 'changed';
        if (result.kind === 'uncertain' || result.kind === 'pending') draft.conflict = 'unverified';
        if (result.kind === 'pending') state.notice = `${sent.name} was written · verification pending`;
        else report(state, sent.name, result);
        return false;
    }

    /** Writes a document as a new file and binds it there. The recovery row goes only after the card's bytes were compared. */
    async function store_new(id: string, state: ProgramCard, target: { draft: ProgramDraft; name: string }): Promise<boolean> {
        const { draft, name } = target;
        const problem = name_problem(name);
        if (problem !== null) { state.error = problem; return false; }
        const content = draft_content(draft);
        const result = await create_file(sd, { board_id: id, name, content: new Blob([program_bytes(content)]) });
        if (result.kind === 'done') {
            state.notice = `Saved ${name} to the card.`;
            await settle(state, draft, { name, content, etag: result.etag });
            return true;
        }
        if (result.kind === 'pending') { state.notice = `Copy created · verification pending. ${name} is on the card; your draft is kept.`; return false; }
        if (result.kind === 'conflict') {
            if (same_name(name, draft.name) && draft.original === null) draft.conflict = 'exists';
            state.error = `The card already has a file named ${name}. Nothing was overwritten. Choose another name.`;
        } else report(state, name, result);
        return false;
    }

    /** Saves a document under a new name; it continues as that file. */
    async function save_copy(id: string, key: string, name: string): Promise<boolean> {
        let is_saved = false;
        await run(id, async state => {
            const draft = state.drafts.get(key);
            if (draft === undefined || !await list(id, state)) return;
            if (state.files.some(file => same_name(file.name, name))) { state.error = `The card already has a file named ${name}. Choose another name.`; return; }
            is_saved = await store_new(id, state, { draft, name });
            const { error } = state;
            await list(id, state);
            state.error = error || state.error;
        });
        return is_saved;
    }

    /** Uploads a file from the computer straight to the card. A name already there needs an explicit Replace. */
    async function upload(id: string, file: File): Promise<boolean> {
        // The player already chose the file: a listing still running delays it and must not lose it.
        const state = card(id);
        while (state.busy) await idle(state);
        return run(id, async state => {
            state.replacement = null;
            const problem = name_problem(file.name);
            if (problem !== null) { state.error = problem; return; }
            if (dirty_draft(id, file.name) !== undefined) { state.error = 'There is an unsaved draft with that name. Save it or choose a different name.'; return; }
            if (!await list(id, state)) return;
            const existing = state.files.find(entry => same_name(entry.name, file.name));
            if (existing !== undefined) {
                const current = await sd.read_bytes(id, `${GCODE_DIR}/${existing.name}`);
                if (!current.is_ok || current.value.etag === null) { state.error = `Cannot read the ${existing.name} already on the card, so it is not replaced.`; return; }
                state.replacement = { file: existing.name === file.name ? file : new File([file], existing.name, { type: file.type }), etag: current.value.etag };
                return;
            }
            const result = await create_file(sd, { board_id: id, name: file.name, content: file }, false);
            if (result.kind === 'done' || result.kind === 'pending') finish_upload(id, state, file.name);
            else { report(state, file.name, result); return; }
            await list(id, state);
        });
    }

    /** Forgets what was shown of a file that was just replaced. */
    function finish_upload(id: string, state: ProgramCard, name: string): void {
        if (state.preview?.name === name) state.preview = null;
        for (const draft of [...state.drafts.values()]) {
            if (!same_name(draft.name, name) || is_dirty(draft)) continue;
            state.drafts.delete(draft.key);
            if (state.editing === draft.key) state.editing = null;
        }
        recents.note_program(id, name);
        state.notice = `Uploaded ${name}.`;
    }

    /** Replaces exactly the file version the question was asked about. */
    function replace(id: string): Promise<boolean> {
        return run(id, async state => {
            const asked = state.replacement;
            state.replacement = null;
            if (asked === null || dirty_draft(id, asked.file.name) !== undefined) return;
            const result = await replace_file(sd, { board_id: id, name: asked.file.name, content: asked.file, etag: asked.etag });
            if (result.kind === 'done' || result.kind === 'pending') finish_upload(id, state, asked.file.name);
            else { report(state, asked.file.name, result); return; }
            await list(id, state);
        });
    }

    /** The tag of the file the player reviewed, or of the file there now when it was not opened. */
    async function reviewed_tag(id: string, state: ProgramCard, name: string): Promise<string | null> {
        const local = [...state.drafts.values()].find(draft => draft.name === name && draft.base_etag !== null);
        const seen = state.preview?.name === name ? state.preview.etag : local?.base_etag ?? null;
        const current = await sd.read_bytes(id, `${GCODE_DIR}/${name}`);
        if (!current.is_ok) {
            state.error = current.error.code === 'sd_file_not_found' ? `${name} is no longer on the card.` : current.error.message;
            return null;
        }
        if (current.value.etag === null || (seen !== null && seen !== current.value.etag)) {
            if (state.preview?.name === name) state.preview = null;
            state.error = `${name} changed on the card. Preview the current file before trying again.`;
            return null;
        }
        return current.value.etag;
    }

    /** The first Delete press: fixes which version of the file the second press may delete. */
    function doom(id: string, name: string): Promise<boolean> {
        return run(id, async state => {
            state.doomed = null;
            if (dirty_draft(id, name) !== undefined) { state.error = 'Save or discard this draft first.'; return; }
            const etag = await reviewed_tag(id, state, name);
            if (etag !== null) state.doomed = { name, etag };
        });
    }

    /** The second Delete press. Listing, editor and preview change only after the card accepted it. */
    function remove(id: string): Promise<boolean> {
        return run(id, async state => {
            const asked = state.doomed;
            state.doomed = null;
            if (asked === null || dirty_draft(id, asked.name) !== undefined) return;
            const result = await delete_file(sd, { board_id: id, ...asked });
            if (result.kind === 'done') {
                if (state.preview?.name === asked.name) state.preview = null;
                for (const draft of [...state.drafts.values()]) if (draft.name === asked.name) {
                    state.drafts.delete(draft.key);
                    if (state.editing === draft.key) state.editing = null;
                }
                state.notice = `Deleted ${asked.name}.`;
            } else if (result.kind !== 'pending') {
                report(state, asked.name, result);
            }
            const { error } = state;
            await list(id, state);
            state.error = error || state.error;
        });
    }

    /** The version a Play press may start, or null. The store never sends Play: only a still-open, connected controller can. */
    async function check_play(id: string, name: string): Promise<string | null> {
        let etag: string | null = null;
        await run(id, async state => {
            if (dirty_draft(id, name) !== undefined) return;
            etag = await reviewed_tag(id, state, name);
        });
        return etag;
    }

    /** Drops a document for good. A newer version stored meanwhile by another tab is kept. */
    async function discard(id: string, key: string): Promise<void> {
        const state = card(id);
        const draft = state.drafts.get(key);
        if (draft === undefined) return;
        state.drafts.delete(key);
        if (state.editing === key) state.editing = null;
        if (await saver.forget(draft)) return;
        state.notice = `Another tab has a newer version of ${draft.name}. It is kept.`;
        await hydrate();
    }

    /** Leaves the editor. Unsaved text stays in the drafts. */
    function close_editor(id: string): void { select(card(id), null); }

    /**
     * Gives a document a destination. A document without one moves there; one that belongs to another board is copied.
     * Either way it is a new file for that card: nothing learnt from another card allows an overwrite.
     */
    function assign(source: ProgramDraft, board_id: string): ProgramDraft {
        const copy = create_draft({ board_id, name: source.name, source: 'recovered', imported: draft_content(source) });
        const state = card(board_id);
        copy.name = free_name(source.name, taken_names(board_id));
        const opened = add(copy);
        select(state, opened.key);
        state.preview = null;
        saver.touch(opened);
        void saver.flush(opened).then(() => {
            // The unassigned original goes only once its copy is safely stored.
            if (source.board_id === UNASSIGNED && opened.local === 'saved') return discard(UNASSIGNED, source.key);
            return undefined;
        });
        return opened;
    }

    /** Stores every waiting edit now. */
    async function flush_all(): Promise<void> {
        await Promise.all([...cards.values()].flatMap(state => [...state.drafts.values()]
            .filter(draft => draft.local === 'saving' || draft.local === 'failed').map(draft => saver.flush(draft))));
    }
    /** A hidden page may never come back. */
    function on_hide(): void { if (document.hidden) void flush_all(); }
    const on_leave = (): void => { void flush_all(); };
    document.addEventListener('visibilitychange', on_hide);
    window.addEventListener('pagehide', on_leave);
    onScopeDispose(() => {
        document.removeEventListener('visibilitychange', on_hide);
        window.removeEventListener('pagehide', on_leave);
    });

    return {
        cards, is_storage_ok, spotlight, card, hydrate, refresh, begin, import_program, edit, open, open_draft, save, save_copy, upload, replace, doom, remove,
        check_play, discard, close_editor, assign, flush_all, dirty_draft, taken_names,
    };
});
