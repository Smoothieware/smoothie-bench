// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import type {
    BackupEntry, BoardFileView, CompatibilityReport, Finding, FixPreview, FixRequest, Suggestion,
} from '@shared-types/generated';
import { use_services } from '../services';
import type { ServiceResult } from '../services/result';
import { use_definition_editor_store } from './definition_editor';

/** A suggestion being shown to the user before anything is changed. */
export interface OpenProposal {
    finding: Finding;
    suggestion_index: number;
    preview: FixPreview;
    /** Pins the user changed, keyed `section.key`. */
    choices: Record<string, string>;
}

export type CardFile = 'config' | 'simulation_ini';

/** Identifies a finding across checks, so its popup is offered only once. */
export function finding_key(finding: Finding): string {
    return `${finding.board_id}:${finding.code}:${JSON.stringify(finding.subject)}`;
}

/** The suggestion that adds a missing module to a board file, for an error not yet offered. */
export function module_to_offer(report: CompatibilityReport, shown: ReadonlySet<string>): { finding: Finding; index: number } | null {
    for (const finding of report.findings) {
        if (finding.severity !== 'error' || shown.has(finding_key(finding))) continue;
        const index = finding.suggestions.findIndex(item => item.type === 'edit_config');
        if (index >= 0) return { finding, index };
    }
    return null;
}

/** The boards of the machine being edited: their card files, the check of them, and the fixes. */
export const use_compatibility_store = defineStore('compatibility', () => {
    const services = use_services();
    const editor = use_definition_editor_store();
    const board_ids = ref<string[]>([]);
    const selected_board = ref<string | null>(null);
    const report = shallowRef<CompatibilityReport | null>(null);
    const files = shallowRef<Partial<Record<CardFile, BoardFileView>>>({});
    const backups = shallowRef<BackupEntry[]>([]);
    const proposal = shallowRef<OpenProposal | null>(null);
    /** The board whose running firmware still uses older files, offered for a restart. */
    const restart_offer = ref<string | null>(null);
    const message = ref<string | null>(null);
    /** What a restart in progress is waiting for. */
    const restart_progress = ref<string | null>(null);
    const is_busy = ref(false);
    const shown = new Set<string>();
    let machine: string | null = null;
    let generation = 0;

    const restart_pending = computed(() => (report.value?.boards ?? []).filter(item => item.restart_pending).map(item => item.board_id));

    /** The value of a successful answer; a failure is shown. */
    function take<T>(result: ServiceResult<T>): T | null {
        if (result.is_ok) return result.value;
        message.value = result.error.message;
        return null;
    }

    /** The board's process state, or null when it cannot be read. */
    async function state_of(board_id: string): Promise<string | null> {
        const listed = await services.boards.list();
        return listed.is_ok ? listed.value.items.find(item => item.definition.board_id === board_id)?.status.state ?? null : null;
    }

    /** Offers a restart, except for a stopped board: its next start reads the new files anyway. */
    async function offer_restart(board_id: string): Promise<void> {
        if (await state_of(board_id) === 'stopped') message.value = `${message.value ?? 'Files changed.'} ${board_id} is stopped and will use them at its next start.`;
        else restart_offer.value = board_id;
    }

    /** Reads the boards, the check, the files and the backups of a machine again. Late answers are dropped. */
    async function refresh(machine_id: string | null = machine): Promise<void> {
        if (machine_id !== machine) {
            machine = machine_id;
            selected_board.value = null;
            proposal.value = null;
            shown.clear();
        }
        const asked = ++generation;
        const is_late = (): boolean => asked !== generation;
        const boards = machine_id === null ? null : take(await services.board_config.boards_of(machine_id));
        if (is_late()) return;
        board_ids.value = boards ?? [];
        const board = selected_board.value !== null && board_ids.value.includes(selected_board.value)
            ? selected_board.value : board_ids.value[0] ?? null;
        selected_board.value = board;
        if (board === null) {
            report.value = null;
            files.value = {};
            backups.value = [];
            return;
        }
        const [checked, config, simulation, kept] = await Promise.all([
            services.board_config.report(board), services.board_config.file(board, 'config'),
            services.board_config.file(board, 'simulation_ini'), services.board_config.backups(board),
        ]);
        if (is_late()) return;
        report.value = take(checked);
        // A card may not have a file yet: that is a finding of the check, not a failure to report here.
        files.value = { ...(config.is_ok ? { config: config.value } : {}), ...(simulation.is_ok ? { simulation_ini: simulation.value } : {}) };
        backups.value = take(kept)?.items ?? [];
        if (proposal.value && !report.value?.findings.some(item => item.finding_id === proposal.value!.finding.finding_id)) {
            proposal.value = null;
        }
    }

    /** Shows another board. */
    async function select_board(board_id: string): Promise<void> {
        selected_board.value = board_id;
        await refresh();
    }

    /** The request naming a suggestion and the versions it was worked out from. */
    function request_of(finding: Finding, suggestion_index: number, base_config_etag: string | null, choices: Record<string, string> = {}): FixRequest {
        const chosen = Object.keys(choices).length > 0 ? { choices } : {};
        return { finding_id: finding.finding_id, suggestion_index, base_config_etag, base_definition_revision: editor.revision, ...chosen };
    }

    /** Puts a chosen pin into the shown proposal and works the change out again. */
    async function choose_pin(name: string, pin: string): Promise<void> {
        const open = proposal.value;
        const board = open?.finding.board_id ?? selected_board.value;
        if (!open || board === null) return;
        const choices = { ...open.choices, [name]: pin };
        message.value = null;
        const preview = take(await services.board_config.preview_fix(board, request_of(open.finding, open.suggestion_index, null, choices)));
        if (preview && proposal.value?.finding.finding_id === open.finding.finding_id) proposal.value = { ...open, preview, choices };
    }

    /** Follows a suggestion: restarts, or shows what would change. */
    async function follow(finding: Finding, index: number): Promise<void> {
        const suggestion: Suggestion | undefined = finding.suggestions[index];
        const board = finding.board_id ?? selected_board.value;
        if (!suggestion || board === null) return;
        message.value = null;
        if (suggestion.type === 'restart_board') {
            restart_offer.value = suggestion.board_id;
            return;
        }
        // The server applies to the stored machine, so unsaved edits would be overwritten or ignored.
        if (editor.is_dirty) {
            message.value = 'Save the machine first: fixes are worked out from the saved machine.';
            return;
        }
        shown.add(finding_key(finding));
        const preview = take(await services.board_config.preview_fix(board, request_of(finding, index, null)));
        if (preview) proposal.value = { finding, suggestion_index: index, preview, choices: {} };
    }

    /** Applies the shown proposal; if the files or the machine changed meanwhile, shows the new proposal. */
    async function apply(): Promise<void> {
        const open = proposal.value;
        const board = open?.finding.board_id ?? selected_board.value;
        if (!open || board === null || is_busy.value) return;
        is_busy.value = true;
        const etag = open.preview.config_proposal?.base_etag ?? null;
        const before = editor.definition;
        const result = await services.board_config.apply_fix(board, request_of(open.finding, open.suggestion_index, etag, open.choices));
        if (result.is_ok) {
            proposal.value = null;
            message.value = result.value.written.length > 0
                ? `Wrote ${result.value.written.join(', ')} on ${board}; the previous file is kept as a backup.` : 'Machine updated.';
            if (result.value.definition_revision !== null && machine !== null) {
                await editor.load(machine);
                if (before !== null) editor.remember_previous(before);
            }
            if (result.value.is_restart_required) await offer_restart(board);
            await refresh();
        } else if (result.error.code === 'stale_config' || result.error.code === 'stale_revision') {
            await follow(open.finding, open.suggestion_index);
            message.value = 'The file or machine changed while this was open. This is the new proposal.';
        } else {
            message.value = result.error.message;
        }
        is_busy.value = false;
    }

    /** Restarts the offered board. */
    async function restart(): Promise<void> {
        const board = restart_offer.value;
        if (board === null || is_busy.value) return;
        is_busy.value = true;
        restart_progress.value = `Restarting ${board}…`;
        if (take(await services.board_config.restart(board)) !== null) {
            for (let attempt = 0; attempt < 60; attempt += 1) {
                const state = await state_of(board);
                restart_progress.value = `Restarting ${board}: ${state ?? 'unknown'}`;
                if (state === null || state === 'running' || state === 'crashed' || state === 'failed') {
                    if (state !== 'running') message.value = `${board} did not come back: ${state ?? 'state unknown'}.`;
                    break;
                }
                await new Promise(resolve => setTimeout(resolve, 500));
            }
            restart_offer.value = null;
            await refresh();
        }
        restart_progress.value = null;
        is_busy.value = false;
    }

    /** Accepts a warning. */
    async function acknowledge(finding: Finding): Promise<void> {
        const board = finding.board_id ?? selected_board.value;
        if (board === null) return;
        const next = take(await services.board_config.acknowledge(board, [finding.code]));
        if (next) report.value = next;
    }

    /** Puts a backup back (the current file is backed up first by the server). */
    async function restore(entry: BackupEntry): Promise<void> {
        const board = selected_board.value;
        if (board === null) return;
        const current = files.value[entry.file === 'config.ini' ? 'config' : 'simulation_ini'];
        const written = take(await services.board_config.restore(board, entry.name, current?.etag ?? null));
        if (written?.is_restart_required) await offer_restart(board);
        await refresh();
    }

    /** Writes a whole file generated from the saved machine, over the version shown. */
    async function generate(file: CardFile): Promise<void> {
        const board = selected_board.value;
        if (board === null || editor.definition === null || editor.is_dirty) {
            message.value = 'Save the machine first: files are generated from the saved machine.';
            return;
        }
        const result = take(await services.board_config.generate({
            board_id: board, file, definition: editor.definition, base_etag: files.value[file]?.etag ?? null, write: true,
        }));
        if (result?.written?.is_restart_required) await offer_restart(board);
        await refresh();
    }

    /** Opens the add-module popup for a new error that a board file edit would fix. */
    async function offer_module(): Promise<void> {
        if (!report.value || proposal.value || editor.is_dirty) return;
        const found = module_to_offer(report.value, shown);
        if (found) await follow(found.finding, found.index);
    }

    return {
        board_ids, selected_board, report, files, backups, proposal, restart_offer, restart_pending, restart_progress, message, is_busy,
        refresh, select_board, follow, choose_pin, apply, restart, acknowledge, restore, generate, offer_module,
    };
});
