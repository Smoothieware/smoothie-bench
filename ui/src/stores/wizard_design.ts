// External
import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';

// Ours
import type { CatalogueView, DesignAxisOption, DesignAxisProposal, DesignFinding, DesignHeightProposal, DesignLayoutProposal, DesignMergeField, DesignRequest } from '@shared-types/generated';
import { WizardDrafts } from '../persistence/wizard_drafts';
import { use_services } from '../services';
import { is_design_answers } from '../services/DesignService';
import type { ServiceError } from '../services/result';

export const NEW_DESIGN = '~new';
export const COPY_DESIGN_PREFIX = '~copy-';
const HISTORY_LIMIT = 40;
const DRAFT_DELAY_MS = 600;

/** Result of saving the machine and optionally preparing its first emulated board. */
export interface WizardSave {
    machine_id: string;
    board_id: string | null;
    board_error: string | null;
}

/** Working answers, bookmarks and undo history for one guided machine. */
export const use_wizard_design = defineStore('wizard_design', () => {
    const services = use_services();
    const design_api = services.design;
    const drafts = new WizardDrafts();
    const request = shallowRef<DesignRequest | null>(null);
    const catalogue = shallowRef<CatalogueView | null>(null);
    const revision = ref<number | null>(null);
    const design_id = ref(NEW_DESIGN);
    const is_loading = ref(false);
    const is_saving = ref(false);
    const draft_state = ref<'saved' | 'saving' | 'failed'>('saved');
    const recovered = ref(false);
    const inference_unknowns = shallowRef<string[]>([]);
    const error = ref<string | null>(null);
    const proposal = shallowRef<DesignLayoutProposal | null>(null);
    const height_proposal = shallowRef<DesignHeightProposal | null>(null);
    const axis_proposal = shallowRef<DesignAxisProposal | null>(null);
    const merge_fields = shallowRef<DesignMergeField[] | null>(null);
    const merge_choices = shallowRef<string[]>([]);
    const merge_error = shallowRef<ServiceError | null>(null);
    const is_reviewing_merge = ref(false);
    const earlier = shallowRef<DesignRequest[]>([]);
    const later = shallowRef<DesignRequest[]>([]);
    const can_undo = computed(() => earlier.value.length > 0);
    const can_redo = computed(() => later.value.length > 0);
    let load_controller: AbortController | null = null;
    let arrange_controller: AbortController | null = null;
    let merge_controller: AbortController | null = null;
    let draft_writes: Promise<boolean> = Promise.resolve(true);
    let draft_timer: ReturnType<typeof setTimeout> | null = null;
    let pending_draft: { id: string; revision: number | null; request: DesignRequest } | null = null;

    /** Opens the server's new-design defaults or an existing machine, preferring a same-revision draft. */
    async function open(id: string): Promise<void> {
        close();
        const controller = new AbortController();
        load_controller = controller;
        design_id.value = id;
        revision.value = null;
        request.value = null;
        proposal.value = null;
        height_proposal.value = null;
        axis_proposal.value = null;
        is_loading.value = true;
        error.value = null;
        earlier.value = [];
        later.value = [];
        recovered.value = false;
        inference_unknowns.value = [];
        const loading_catalogue = design_api.catalogue(controller.signal);
        const base = await (id === NEW_DESIGN ? design_api.starter(controller.signal)
            : id.startsWith(COPY_DESIGN_PREFIX) ? design_api.infer(id.slice(COPY_DESIGN_PREFIX.length), controller.signal)
                : services.definitions.get(id, controller.signal));
        const active_catalogue = await loading_catalogue;
        if (controller.signal.aborted) return;
        try {
            if (!active_catalogue.is_ok) {
                error.value = active_catalogue.error.message;
                return;
            }
            catalogue.value = active_catalogue.value;
            if (!base.is_ok) {
                error.value = base.error.message;
                return;
            }
            const value = base.value;
            const answers = 'definition' in value
                ? { name: value.definition.name, design: value.definition.design }
                : 'request' in value ? value.request : value;
            if (!is_design_answers(answers.design)) {
                error.value = 'This machine was created in the expert editor.';
                return;
            }
            const saved_revision = 'revision' in value ? value.revision : null;
            await draft_writes;
            const draft = await drafts.load(id, saved_revision);
            if (controller.signal.aborted) return;
            revision.value = saved_revision;
            inference_unknowns.value = 'unknowns' in value ? value.unknowns : [];
            request.value = draft?.request ?? { name: answers.name, design: answers.design };
            recovered.value = draft !== null;
            draft_state.value = 'saved';
        } finally {
            if (!controller.signal.aborted) is_loading.value = false;
        }
    }

    /** Cancels pending reads when changing routes or leaving the wizard. */
    function close(): void {
        load_controller?.abort();
        arrange_controller?.abort();
        clear_merge();
        flush_draft();
    }

    /** Applies a discrete edit and records the previous copy for undo. */
    function edit(change: (next: DesignRequest) => void): void {
        if (request.value === null || is_saving.value || is_loading.value) return;
        const next = structuredClone(request.value);
        change(next);
        if (JSON.stringify(next) === JSON.stringify(request.value)) return;
        const previous = request.value;
        earlier.value = [...earlier.value.slice(-(HISTORY_LIMIT - 1)), previous];
        later.value = [];
        set_request(next);
    }

    /** Restores the most recent prior edit. */
    function undo(): void {
        const previous = earlier.value.at(-1);
        if (previous === undefined || request.value === null || is_saving.value) return;
        later.value = [request.value, ...later.value];
        earlier.value = earlier.value.slice(0, -1);
        set_request(previous);
    }

    /** Reapplies the last undone edit. */
    function redo(): void {
        const [next, ...remaining] = later.value;
        if (next === undefined || request.value === null || is_saving.value) return;
        earlier.value = [...earlier.value, request.value];
        later.value = remaining;
        set_request(next);
    }

    /** Records navigation without adding noise to the edit undo stack. */
    function visit(step: string, completed?: string): void {
        if (request.value === null || is_saving.value) return;
        const current = request.value.design.progress;
        if (current.current_step === step && (completed === undefined || current.completed_steps.includes(completed))) return;
        const next = structuredClone(request.value);
        next.design.progress.current_step = step;
        if (completed !== undefined && !next.design.progress.completed_steps.includes(completed)) {
            next.design.progress.completed_steps.push(completed);
        }
        set_request(next);
    }

    /** Changes the working copy and serializes draft writes in edit order. */
    function set_request(next: DesignRequest): void {
        arrange_controller?.abort();
        proposal.value = null;
        height_proposal.value = null;
        axis_proposal.value = null;
        clear_merge();
        request.value = next;
        pending_draft = { id: design_id.value, revision: revision.value, request: next };
        draft_state.value = 'saving';
        if (draft_timer !== null) clearTimeout(draft_timer);
        draft_timer = setTimeout(flush_draft, DRAFT_DELAY_MS);
    }

    /** Persists the most recent answers, in order with any write already underway. */
    function flush_draft(): void {
        if (draft_timer !== null) clearTimeout(draft_timer);
        draft_timer = null;
        const draft = pending_draft;
        pending_draft = null;
        if (draft === null) return;
        const write = draft_writes.then(() => drafts.save(draft));
        draft_writes = write;
        void write.then(saved => {
            if (request.value === draft.request) draft_state.value = saved ? 'saved' : 'failed';
        });
    }

    /** Toggles acknowledgement for the current inputs, without changing simulation. */
    function toggle_acknowledgement(finding: DesignFinding): void {
        if (!finding.acknowledgeable || finding.subject_hash === null) return;
        const hash = finding.subject_hash;
        edit(next => {
            next.design.acknowledgements = next.design.acknowledgements.filter(row => row.finding_id !== finding.finding_id);
            if (!finding.acknowledged) next.design.acknowledgements.push({
                finding_id: finding.finding_id, code: finding.code, subject_hash: hash,
                ...(finding.subject_inputs === null ? {} : { subject_inputs: finding.subject_inputs }),
                forced_at: new Date().toISOString(), note: null,
            });
        });
    }

    /** Starts a layout proposal and discards results for a copy that has since changed. */
    async function arrange(head_id: string): Promise<void> {
        const current = request.value;
        if (current === null) return;
        arrange_controller?.abort();
        const controller = new AbortController();
        arrange_controller = controller;
        const result = await design_api.arrange({ request: current, head_id }, controller.signal);
        if (controller.signal.aborted || request.value !== current) return;
        if (result.is_ok) proposal.value = result.value;
        else error.value = result.error.message;
    }

    /** Applies the currently shown layout proposal when the user chooses it. */
    function accept_proposal(): void {
        const offered = proposal.value;
        if (offered === null || offered.placements.length === 0 || offered.findings.some(row => row.severity === 'error')) return;
        edit(next => {
            const head = next.design.heads.find(row => row.head_id === offered.head_id);
            if (head !== undefined) head.placements = structuredClone(offered.placements);
        });
    }

    /** Shows a tool-height proposal only while the answers it used remain current. */
    async function solve_heights(head_id: string, pinned: string[]): Promise<void> {
        const current = request.value;
        if (current === null) return;
        arrange_controller?.abort();
        const controller = new AbortController();
        arrange_controller = controller;
        const result = await design_api.solve_heights({ request: current, head_id, pinned }, controller.signal);
        if (controller.signal.aborted || request.value !== current) return;
        if (result.is_ok) height_proposal.value = result.value;
        else error.value = result.error.message;
    }

    /** Applies a feasible proposal as one undoable edit. */
    function accept_heights(): void {
        const offered = height_proposal.value;
        if (!offered?.feasible) return;
        edit(next => {
            const head = next.design.heads.find(row => row.head_id === offered.head_id);
            if (head !== undefined) head.heights = structuredClone(offered.heights);
        });
    }

    /** Compares calibrations using the working answers at the time of the request. */
    async function compare_axis(axis_group: string): Promise<void> {
        const current = request.value;
        if (current === null) return;
        arrange_controller?.abort();
        const controller = new AbortController();
        arrange_controller = controller;
        axis_proposal.value = null;
        const result = await design_api.compare_axis({ request: current, axis_group }, controller.signal);
        if (controller.signal.aborted || request.value !== current) return;
        if (result.is_ok) axis_proposal.value = result.value;
        else error.value = result.error.message;
    }

    /** Sets the axis settings as one undoable edit from the current proposal. */
    function accept_axis(option: DesignAxisOption): void {
        if (!axis_proposal.value?.options.includes(option)) return;
        edit(next => {
            const axis_index = next.design.axes.findIndex(axis => axis.axis_group === option.axis.axis_group);
            const chosen = structuredClone(option.axis);
            if (axis_index === -1) next.design.axes.push(chosen);
            else next.design.axes[axis_index] = chosen;
        });
    }

    /** Discards choices when the underlying draft changes. */
    function clear_merge(): void {
        merge_controller?.abort();
        merge_controller = null;
        merge_fields.value = null;
        merge_choices.value = [];
        merge_error.value = null;
        is_reviewing_merge.value = false;
    }

    /** Reviews one saved revision against the current draft. */
    async function review_merge(): Promise<void> {
        const body = request.value;
        const saved_revision = revision.value;
        if (body === null || saved_revision === null || is_reviewing_merge.value || is_saving.value) return;
        const controller = new AbortController();
        merge_controller = controller;
        merge_error.value = null;
        is_reviewing_merge.value = true;
        const result = await design_api.merge_preview({ machine_id: design_id.value, revision: saved_revision, body, signal: controller.signal });
        if (controller.signal.aborted || request.value !== body) return;
        merge_controller = null;
        is_reviewing_merge.value = false;
        if (result.is_ok) merge_fields.value = result.value;
        else {
            clear_merge();
            merge_error.value = result.error;
        }
    }

    /** Selects a current generator-owned replacement without mutating the draft. */
    function choose_merge(path: string, use_wizard: boolean): void {
        if (!merge_fields.value?.some(field => field.can_use_wizard && field.path === path)) return;
        merge_choices.value = merge_choices.value.filter(choice => choice !== path);
        if (use_wizard) merge_choices.value = [...merge_choices.value, path];
    }

    /** Saves the machine first, then optionally creates a stopped board with new generated card files. */
    async function save(machine_id: string, create_board: boolean): Promise<WizardSave | null> {
        const body = request.value;
        if (body === null || is_saving.value) return null;
        const source = design_id.value;
        const saved_revision = revision.value;
        is_saving.value = true;
        error.value = null;
        try {
            const saved = await design_api.save({ machine_id, revision: saved_revision, body, use_generated_fields: merge_choices.value });
            if (!saved.is_ok) {
                if (request.value !== body) return null;
                if (saved_revision !== null && saved.error.code === 'stale_revision') {
                    clear_merge();
                    merge_error.value = saved.error;
                } else {
                    error.value = saved.error.message;
                }
                return null;
            }
            flush_draft();
            await draft_writes;
            await drafts.remove(source, saved_revision);
            const id = saved.value.definition.machine_id;
            if (!create_board) return { machine_id: id, board_id: null, board_error: null };
            const board = await services.boards.create({
                board_id: null, machine_id: id, name: saved.value.definition.name, sd: null, ports: null,
                autostart: false, initial_files: 'generate', acknowledge_lan_exposure: false,
            });
            return board.is_ok
                ? { machine_id: id, board_id: board.value.definition.board_id, board_error: null }
                : { machine_id: id, board_id: null, board_error: board.error.message };
        } finally {
            is_saving.value = false;
        }
    }

    return {
        request, catalogue, revision, design_id, is_loading, is_saving, draft_state, recovered, inference_unknowns,
        error, proposal, height_proposal, axis_proposal, can_undo, can_redo, open, close, edit, undo, redo, visit, toggle_acknowledgement,
        arrange, accept_proposal, solve_heights, accept_heights, compare_axis, accept_axis, save,
        merge_fields, merge_choices, merge_error, is_reviewing_merge, review_merge, choose_merge,
    };
});
