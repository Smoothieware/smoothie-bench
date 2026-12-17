// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import type { DesignAcknowledgementChange, MachineDefinition, Suggestion, ValidationReport } from '@shared-types/generated';
import type { DefinitionDraft } from '../persistence/editor_storage';
import { use_services } from '../services';
import { CLIENT_ERROR_CODES } from '../services/result';
import type { ServiceResult } from '../services/result';
import type { StoredDefinition } from '../services/DefinitionService';
import { EMPTY_HISTORY, record } from './definition_history';
import type { History, HistoryEntry } from './definition_history';
import { apply_patches, copy, merge_patches, read_pointer } from './definition_patch';
import type { DefinitionPatch } from './definition_patch';

/** Delay before unsaved edits reach browser storage. */
export const DRAFT_DELAY_MS = 600;
/** Delay before the server checks an edited definition. */
export const CHECK_DELAY_MS = 400;

/** Where the editor stands. */
export type EditorState = 'empty' | 'loading' | 'failed' | 'clean' | 'dirty' | 'saving' | 'conflict' | 'locked_elsewhere';

/** What applying a suggested fix did. `stale`: the report was older than the edits and was renewed instead. */
export type SuggestionOutcome = 'applied' | 'stale' | 'not_applicable';

/** The machine being edited: working copy, undo, checks, drafts and saving. */
export const use_definition_editor_store = defineStore('definition_editor', () => {
    const services = use_services();
    const definition = shallowRef<MachineDefinition | null>(null);
    const saved = shallowRef<MachineDefinition | null>(null);
    const revision = ref(0);
    const history = shallowRef<History>(EMPTY_HISTORY);
    const phase = ref<'empty' | 'loading' | 'failed' | 'ready' | 'saving' | 'conflict'>('empty');
    const is_locked_elsewhere = ref(false);
    const error_message = ref<string | null>(null);
    const server_copy = shallowRef<StoredDefinition | null>(null);
    const pending_draft = shallowRef<DefinitionDraft | null>(null);
    const report = shallowRef<ValidationReport | null>(null);
    /** The board of the open machine, whose files the settings are compared with. */
    const board_id = shallowRef<string | null>(null);
    /** Counts edits; `report_serial` is the count the report was made from. */
    const edit_serial = ref(0);
    const report_serial = ref(-1);
    const is_checking = ref(false);
    const last_saved_at_ms = ref<number | null>(null);

    let draft_timer: ReturnType<typeof setTimeout> | null = null;
    /** Whether the browser storage has answered for the machine being edited. */
    let is_draft_known = false;
    let check_timer: ReturnType<typeof setTimeout> | null = null;
    let check_abort: AbortController | null = null;
    /** Distinguishes answers for an earlier `load`. */
    let load_serial = 0;

    // The same object (just loaded or saved) is never dirty: skip serialising both copies.
    const is_dirty = computed(() => definition.value !== null && definition.value !== saved.value
        && JSON.stringify(definition.value) !== JSON.stringify(saved.value));
    const editor_state = computed<EditorState>(() => {
        if (phase.value !== 'ready') return phase.value;
        if (is_locked_elsewhere.value) return 'locked_elsewhere';
        return is_dirty.value ? 'dirty' : 'clean';
    });
    const is_editable = computed(() => phase.value === 'ready' && !is_locked_elsewhere.value && pending_draft.value === null);
    const is_report_current = computed(() => report_serial.value === edit_serial.value);
    const can_undo = computed(() => is_editable.value && history.value.undo.length > 0);
    const can_redo = computed(() => is_editable.value && history.value.redo.length > 0);
    /** Top-level members that differ from the saved definition. */
    const dirty_members = computed(() => {
        const now = definition.value;
        const before = saved.value;
        if (now === null || before === null) return [];
        const keys = new Set([...Object.keys(now), ...Object.keys(before)]);
        return [...keys].filter(key => JSON.stringify(read_pointer(now, `/${key}`).value)
            !== JSON.stringify(read_pointer(before, `/${key}`).value));
    });

    /** Cancels pending timers and requests. */
    function stop_timers(): void {
        if (draft_timer !== null) clearTimeout(draft_timer);
        if (check_timer !== null) clearTimeout(check_timer);
        draft_timer = null;
        check_timer = null;
        check_abort?.abort();
        check_abort = null;
        is_checking.value = false;
    }

    /** Shows a stored definition as the unedited working copy. */
    function adopt(stored: StoredDefinition): void {
        definition.value = stored.definition;
        saved.value = stored.definition;
        revision.value = stored.revision;
        server_copy.value = null;
        history.value = EMPTY_HISTORY;
        phase.value = 'ready';
        edit_serial.value += 1;
    }

    /** Opens a machine; offers an unsaved draft of it when there is one. */
    async function load(machine_id: string): Promise<void> {
        stop_timers();
        load_serial += 1;
        const serial = load_serial;
        phase.value = 'loading';
        error_message.value = null;
        definition.value = null;
        report.value = null;
        pending_draft.value = null;
        board_id.value = null;
        is_draft_known = false;
        const draft_read = services.editor_storage.load_draft(machine_id);
        const [result, board] = await Promise.all([
            services.definitions.get(machine_id), services.definitions.board_of(machine_id),
        ]);
        if (serial !== load_serial) return;
        board_id.value = board.is_ok ? board.value : null;
        if (!result.is_ok) {
            phase.value = 'failed';
            error_message.value = result.error.message;
            return;
        }
        adopt(result.value);
        // The machine shows without waiting for the browser storage, which can take long to answer.
        void draft_read.then(draft => offer_draft(serial, result.value.definition, draft));
        await check();
    }

    /** Offers the stored draft when it arrives, unless another load has started since. */
    function offer_draft(serial: number, stored: MachineDefinition, draft: DefinitionDraft | null): void {
        if (serial !== load_serial) return;
        is_draft_known = true;
        if (draft !== null && JSON.stringify(draft.definition) !== JSON.stringify(stored)) {
            pending_draft.value = draft;
        } else if (is_dirty.value) {
            schedule_draft();
        }
    }

    /** Takes the offered draft as the working copy (one undo step back to the server's version). */
    function recover_draft(): void {
        const draft = pending_draft.value;
        if (draft === null || phase.value !== 'ready' || is_locked_elsewhere.value) return;
        pending_draft.value = null;
        // Saving keeps naming the revision the draft started from, so newer server edits raise a conflict.
        revision.value = draft.base_revision;
        edit([{ op: 'set', path: '', value: draft.definition }]);
    }

    /** Forgets the offered draft. */
    async function drop_draft(): Promise<void> {
        // While another tab holds the machine the draft is that tab's work.
        if (is_locked_elsewhere.value) return;
        const draft = pending_draft.value;
        pending_draft.value = null;
        if (draft !== null) await services.editor_storage.delete_draft(draft.machine_id);
        // Edits made before the offer arrived still need their own draft.
        if (is_dirty.value) schedule_draft();
    }

    /** Stores or removes the draft after a pause in the edits. */
    function schedule_draft(): void {
        if (draft_timer !== null) clearTimeout(draft_timer);
        draft_timer = setTimeout(() => {
            draft_timer = null;
            // Writing now would overwrite a stored draft that is still unread or awaiting the user's choice.
            if (is_draft_known && pending_draft.value === null) void write_draft();
        }, DRAFT_DELAY_MS);
    }

    /** Writes the draft now. */
    async function write_draft(): Promise<void> {
        draft_timer = null;
        const current = definition.value;
        if (current === null) return;
        if (!is_dirty.value) {
            await services.editor_storage.delete_draft(current.machine_id);
            return;
        }
        await services.editor_storage.save_draft({
            machine_id: current.machine_id, base_revision: revision.value, saved_at_ms: Date.now(), definition: current,
        });
    }

    /** Replaces the working copy after a change and queues the draft and the check. */
    function changed(next: MachineDefinition): void {
        definition.value = next;
        edit_serial.value += 1;
        schedule_draft();
        if (check_timer !== null) clearTimeout(check_timer);
        check_timer = setTimeout(() => { void check(); }, CHECK_DELAY_MS);
    }

    /** Applies edits as one undo step; false (and nothing changes) when one of them cannot apply. */
    function edit(patches: readonly DefinitionPatch[]): boolean {
        const current = definition.value;
        if (current === null || !is_editable.value || patches.length === 0) return false;
        const result = apply_patches({ document: current, patches });
        if (!result.is_ok) {
            error_message.value = result.error;
            return false;
        }
        const single = patches.length === 1 ? patches[0] : undefined;
        const field = single?.op === 'set' && single.path !== '' ? single.path : null;
        history.value = record(history.value, { inverses: result.inverses, field, at_ms: Date.now() });
        changed(result.document);
        return true;
    }

    /** Makes the machine as it was before a server-side fix one undo step. */
    function remember_previous(previous: MachineDefinition): void {
        history.value = record(history.value, { inverses: [{ op: 'set', path: '', value: previous }], field: null, at_ms: Date.now() });
    }

    /** Moves one step between the stacks. */
    function travel(direction: 'undo' | 'redo'): void {
        const current = definition.value;
        const entry = history.value[direction].at(-1);
        if (current === null || entry === undefined || !is_editable.value) return;
        const result = apply_patches({ document: current, patches: entry.inverses });
        if (!result.is_ok) {
            error_message.value = result.error;
            return;
        }
        const back: HistoryEntry = { inverses: result.inverses, field: null, at_ms: 0 };
        const other = direction === 'undo' ? 'redo' : 'undo';
        history.value = {
            ...history.value,
            [direction]: history.value[direction].slice(0, -1),
            [other]: [...history.value[other], back],
        };
        changed(result.document);
    }

    /** Asks the server to check the working copy, replacing any check still running. */
    async function check(): Promise<void> {
        if (check_timer !== null) clearTimeout(check_timer);
        check_timer = null;
        const current = definition.value;
        if (current === null) return;
        check_abort?.abort();
        const abort = new AbortController();
        check_abort = abort;
        const serial = edit_serial.value;
        is_checking.value = true;
        const board = current.actuators[0]?.board ?? board_id.value;
        let result = await services.definitions.validate({ definition: current, board_id: board, signal: abort.signal });
        if (!result.is_ok && result.error.code === 'board_not_found') {
            result = await services.definitions.validate({ definition: current, board_id: null, signal: abort.signal });
        }
        if (check_abort !== abort) return;
        is_checking.value = false;
        if (result.is_ok) {
            report.value = result.value;
            report_serial.value = serial;
        } else if (result.error.code !== CLIENT_ERROR_CODES.aborted) {
            error_message.value = result.error.message;
        }
    }

    /** Applies a revision-checked write without replacing a different open machine. */
    async function write(current: MachineDefinition, request: () => Promise<ServiceResult<StoredDefinition>>): Promise<boolean> {
        const serial = load_serial;
        phase.value = 'saving';
        error_message.value = null;
        const result = await request();
        if (serial !== load_serial) return false;
        if (result.is_ok) {
            saved.value = result.value.definition;
            definition.value = result.value.definition;
            revision.value = result.value.revision;
            phase.value = 'ready';
            last_saved_at_ms.value = Date.now();
            return true;
        }
        if (result.error.code === 'stale_revision') {
            const latest = await services.definitions.get(current.machine_id);
            if (serial !== load_serial) return false;
            server_copy.value = latest.is_ok ? latest.value : null;
            phase.value = 'conflict';
        } else {
            phase.value = 'ready';
        }
        error_message.value = result.error.message;
        return false;
    }

    /** Saves over the revision the edits started from. */
    async function save(): Promise<boolean> {
        const current = definition.value;
        if (current === null || !is_editable.value || !is_dirty.value) return false;
        const did_save = await write(current, () => services.definitions.save({ definition: current, revision: revision.value }));
        if (!did_save) return false;
        if (draft_timer !== null) clearTimeout(draft_timer);
        await services.editor_storage.delete_draft(current.machine_id);
        return true;
    }

    /** Updates saved wizard metadata while keeping unsaved expert work protected. */
    async function update_wizard_acknowledgement(change: DesignAcknowledgementChange): Promise<boolean> {
        const current = definition.value;
        if (current?.design == null || !is_editable.value || is_dirty.value) return false;
        return write(current, () => services.design.update_acknowledgement({
            machine_id: current.machine_id, revision: revision.value, change,
        }));
    }

    /** Ends a conflict: take the server's version, or keep these edits and save them over it. */
    async function resolve_conflict(choice: 'take_server' | 'keep_mine'): Promise<boolean> {
        const latest = server_copy.value;
        const mine = definition.value;
        if (phase.value !== 'conflict' || latest === null || mine === null || (choice === 'keep_mine' && !is_dirty.value)) return false;
        adopt(latest);
        if (choice === 'take_server') {
            await services.editor_storage.delete_draft(mine.machine_id);
            await check();
            return true;
        }
        edit([{ op: 'set', path: '', value: mine }]);
        return save();
    }

    /** Throws the edits away and reloads the server's version. */
    async function discard_changes(): Promise<void> {
        const current = definition.value ?? saved.value;
        if (current === null) return;
        stop_timers();
        await services.editor_storage.delete_draft(current.machine_id);
        await load(current.machine_id);
    }

    /** Applies a fix the check proposed for the definition (config file fixes go through the board files). */
    async function apply_suggestion(suggestion: Suggestion): Promise<SuggestionOutcome> {
        const current = definition.value;
        if (current === null || !is_editable.value) return 'not_applicable';
        // Suggested patches replace whole lists computed from the checked copy: an older report would drop edits.
        if (!is_report_current.value) {
            await check();
            return 'stale';
        }
        let patches: DefinitionPatch[] = [];
        if (suggestion.type === 'edit_definition' || suggestion.type === 'add_peripheral') {
            const change = suggestion.patch;
            if (typeof change !== 'object' || change === null || Array.isArray(change)) return 'not_applicable';
            patches = merge_patches(current, change as Record<string, unknown>);
        } else if (suggestion.type === 'remove_peripheral') {
            const index = current.peripherals.findIndex(item => item.peripheral_id === suggestion.id);
            patches = index < 0 ? [] : [{ op: 'remove', path: `/peripherals/${index}` }];
        }
        return edit(patches) ? 'applied' : 'not_applicable';
    }

    /** Records whether another tab holds the machine. */
    function set_locked_elsewhere(value: boolean): void {
        is_locked_elsewhere.value = value;
    }

    /** Leaves the editor, keeping unsaved edits as a draft. */
    async function close(): Promise<void> {
        const had_draft = draft_timer !== null;
        stop_timers();
        load_serial += 1;
        if (had_draft && pending_draft.value === null) await write_draft();
        definition.value = null;
        saved.value = null;
        report.value = null;
        phase.value = 'empty';
    }

    /** Forgets the unsaved edits of a machine that no longer exists. */
    async function forget_draft(machine_id: string): Promise<void> {
        await services.editor_storage.delete_draft(machine_id);
    }

    /** A copy of the value at a pointer of the working copy. */
    function value_at(path: string): unknown {
        return copy(read_pointer(definition.value, path).value);
    }

    return {
        board_id,
        definition, revision, editor_state, error_message, server_copy, pending_draft, report, is_checking,
        is_report_current, is_dirty, is_editable, can_undo, can_redo, dirty_members, last_saved_at_ms,
        load, edit, check, save, update_wizard_acknowledgement, resolve_conflict, discard_changes, apply_suggestion, recover_draft, drop_draft,
        set_locked_elsewhere, close, forget_draft, value_at, remember_previous,
        undo: (): void => travel('undo'),
        redo: (): void => travel('redo'),
    };
});
