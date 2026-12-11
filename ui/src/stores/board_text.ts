// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import type { BoardFileView, CompatibilityReport, FileDiagnostic, GeneratedFile } from '@shared-types/generated';
import { use_services } from '../services';
import type { CardFile } from './compatibility';

/** A draft is stored this long after the last keystroke. */
export const DRAFT_DELAY_MS = 500;

/** The open `config.ini` or `simulation.ini` of one board. */
export const use_board_text_store = defineStore('board_text', () => {
    const services = use_services();
    const board_id = ref('');
    const file = ref<CardFile>('config');
    const view = shallowRef<BoardFileView | null>(null);
    const text = ref('');
    /** The version the text was edited from. */
    const base_etag = ref('');
    const report = shallowRef<CompatibilityReport | null>(null);
    /** The file on the card when it changed under the edit. */
    const disk = shallowRef<BoardFileView | null>(null);
    const generated = shallowRef<GeneratedFile | null>(null);
    const message = ref<string | null>(null);
    const restart_needed = ref(false);
    const is_busy = ref(false);
    const is_dirty = computed(() => view.value !== null && (text.value !== view.value.text || base_etag.value !== view.value.etag));
    const diagnostics = computed<FileDiagnostic[]>(() => [...(view.value?.diagnostics ?? []), ...(view.value?.module_policy ?? [])]);
    let serial = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;

    /** Reads a file, putting back an unsaved draft of it. A late answer for another file is dropped. */
    async function open(next_board: string, next_file: CardFile): Promise<void> {
        flush();
        const mine = ++serial;
        board_id.value = next_board;
        file.value = next_file;
        view.value = null;
        disk.value = null;
        generated.value = null;
        report.value = null;
        message.value = null;
        restart_needed.value = false;
        const [read, draft, checked] = await Promise.all([
            services.board_config.file(next_board, next_file), services.text_drafts.load(next_board, next_file),
            services.board_config.report(next_board),
        ]);
        if (mine !== serial) return;
        if (checked.is_ok) report.value = checked.value;
        if (!read.is_ok) {
            message.value = read.error.message;
            return;
        }
        adopt(read.value);
        if (draft && draft.text !== read.value.text) {
            text.value = draft.text;
            base_etag.value = draft.base_etag;
            message.value = draft.base_etag === read.value.etag
                ? 'Unsaved edits from earlier were put back.'
                : 'Unsaved edits from earlier were put back. The file on the card has changed since: saving will ask which to keep.';
        }
    }

    /** Takes a file as it is on the card. */
    function adopt(next: BoardFileView): void {
        view.value = next;
        text.value = next.text;
        base_etag.value = next.etag;
    }

    /** Keeps a keystroke; the draft is stored shortly after. */
    function edit(next: string): void {
        text.value = next;
        clearTimeout(timer);
        timer = setTimeout(flush, DRAFT_DELAY_MS);
    }

    /** Stores or forgets the draft now. */
    function flush(): void {
        if (timer === undefined || view.value === null) return;
        clearTimeout(timer);
        timer = undefined;
        if (is_dirty.value) {
            void services.text_drafts.save({
                board_id: board_id.value, file: file.value, text: text.value, base_etag: base_etag.value, saved_at_ms: Date.now(),
            });
        } else void services.text_drafts.remove(board_id.value, file.value);
    }

    /** Drops the edits and shows the card's file. */
    async function discard(): Promise<void> {
        clearTimeout(timer);
        timer = undefined;
        await services.text_drafts.remove(board_id.value, file.value);
        await open(board_id.value, file.value);
    }

    /** Writes the text to the card, unless the card's file changed since it was read. */
    async function save(): Promise<void> {
        if (is_busy.value || view.value === null) return;
        is_busy.value = true;
        const mine = serial;
        const sent = text.value;
        const result = await services.board_config.save({ board_id: board_id.value, file: file.value, text: sent, base_etag: base_etag.value });
        if (mine === serial && !result.is_ok) {
            if (result.error.code === 'stale_config') {
                const read = await services.board_config.file(board_id.value, file.value);
                if (mine === serial && read.is_ok) disk.value = read.value;
            } else message.value = result.error.message;
        } else if (mine === serial && result.is_ok) {
            clearTimeout(timer);
            timer = undefined;
            const written = result.value;
            view.value = {
                ...view.value, text: sent, etag: written.etag, diagnostics: written.diagnostics,
                module_policy: written.module_policy, is_loaded_by_firmware: !written.is_restart_required,
            };
            base_etag.value = written.etag;
            report.value = written.compatibility;
            restart_needed.value = written.is_restart_required;
            message.value = 'Saved.';
            if (text.value === sent) await services.text_drafts.remove(board_id.value, file.value);
            else edit(text.value);
        }
        is_busy.value = false;
    }

    /** After a conflict: keeps the edits and writes them over the card's file. */
    async function keep_mine(): Promise<void> {
        const other = disk.value;
        if (!other) return;
        disk.value = null;
        view.value = other;
        base_etag.value = other.etag;
        await save();
    }

    /** After a conflict: takes the card's file. */
    async function take_theirs(): Promise<void> {
        disk.value = null;
        await discard();
    }

    /** Shows, or with `write` stores, the file generated from the board's machine. */
    async function generate(definition: unknown, write: boolean): Promise<void> {
        const result = await services.board_config.generate({
            board_id: board_id.value, file: file.value, definition, base_etag: view.value?.etag ?? null, write,
        });
        if (!result.is_ok) {
            generated.value = null;
            message.value = result.error.message;
            return;
        }
        if (!write) {
            generated.value = result.value;
            return;
        }
        const restart = result.value.written?.is_restart_required ?? false;
        await discard();
        restart_needed.value = restart;
        message.value = 'Written from the machine.';
    }

    /** Restarts the board so that it reads the new file. */
    async function restart(): Promise<void> {
        const result = await services.board_config.restart(board_id.value);
        message.value = result.is_ok ? 'Board restarted.' : result.error.message;
        if (result.is_ok) restart_needed.value = false;
    }

    return {
        board_id, file, view, text, report, disk, generated, message, restart_needed, is_busy, is_dirty, diagnostics,
        open, edit, flush, discard, save, keep_mine, take_theirs, generate, restart,
    };
});
