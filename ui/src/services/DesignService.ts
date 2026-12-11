// Ours
import type {
    Acknowledgement, CatalogueEntry, CatalogueView, DesignAcknowledgementChange, DesignAxisOption, DesignAxisProposal, DesignAxisRequest, DesignChart,
    DesignEstimate, DesignEvaluation, DesignHeightProposal, DesignHeightRequest, DesignInference,
    DesignFinding, DesignLayoutProposal, DesignMergeField, DesignPreset, ListPage, DesignRequest, MachineDesign, SavedDesignAdvice,
} from '@shared-types/generated';
import type { ApiService } from './ApiService';
import type { StoredDefinition } from './DefinitionService';
import { is_array_of, is_finding, is_kinematic_tree, is_machine_definition, is_record } from './guards';
import { ok } from './result';
import type { ServiceResult } from './result';
import { revisioned_request } from './revisioned_request';

/** Checks a guided finding's context and acknowledgement state. */
function is_design_finding(value: unknown): value is DesignFinding {
    return is_record(value) && typeof value.title === 'string' && typeof value.step === 'string'
        && (value.subject_hash === null || typeof value.subject_hash === 'string')
        && (value.subject_inputs === null || typeof value.subject_inputs === 'string')
        && typeof value.acknowledgeable === 'boolean' && typeof value.acknowledged === 'boolean'
        && typeof value.acknowledgement_expired === 'boolean'
        && (value.acknowledgement_expiry_reason === null || typeof value.acknowledgement_expiry_reason === 'string')
        && Array.isArray(value.evidence) && value.evidence.every(item => typeof item === 'string')
        && is_finding(value);
}

/** Checks an acknowledgement that remains stored after its finding ceased to apply. */
function is_acknowledgement(value: unknown): value is Acknowledgement {
    return is_record(value) && typeof value.finding_id === 'string' && typeof value.code === 'string'
        && typeof value.subject_hash === 'string' && typeof value.forced_at === 'string'
        && (value.subject_inputs === undefined || typeof value.subject_inputs === 'string')
        && (value.note === null || typeof value.note === 'string');
}

/** Checks advice for the saved answers, including the provenance shown in Overview. */
function is_saved_advice(value: unknown): value is SavedDesignAdvice {
    return is_record(value) && is_array_of(value.findings, is_design_finding)
        && is_array_of(value.inactive_acknowledgements, is_acknowledgement)
        && (value.unmodelled_tools === null || (Array.isArray(value.unmodelled_tools)
            && value.unmodelled_tools.every(item => typeof item === 'string')));
}

/** Advice and the saved revision from which it was calculated. */
export interface RevisionedDesignAdvice {
    value: SavedDesignAdvice;
    revision: number;
}

/** Confirms the answers can be used as an editable draft. */
export function is_design_answers(value: unknown): value is MachineDesign {
    return is_record(value) && typeof value.design_version === 'number' && typeof value.catalogue_version === 'string'
        && is_record(value.purpose) && Array.isArray(value.purpose.part_size_mm)
        && typeof value.purpose.tolerance_mm === 'number' && Array.isArray(value.purpose.processes)
        && is_array_of(value.tools, (entry): entry is MachineDesign['tools'][number] => is_record(entry)
            && typeof entry.catalogue_id === 'string' && typeof entry.tool_instance_id === 'string' && is_record(entry.params))
        && is_array_of(value.heads, (entry): entry is MachineDesign['heads'][number] => is_record(entry)
            && typeof entry.head_id === 'string' && is_record(entry.plate) && is_record(entry.plate.shape)
            && Array.isArray(entry.placements) && Array.isArray(entry.heights))
        && (value.architecture === null || (is_record(value.architecture) && is_record(value.architecture.params)))
        && Array.isArray(value.axes) && Array.isArray(value.accessories)
        && is_record(value.electronics) && is_record(value.electronics.pin_assignments)
        && Array.isArray(value.acknowledgements) && is_record(value.progress)
        && Array.isArray(value.progress.completed_steps);
}

/** A saved UI draft and an initial server response share the request envelope. */
export function is_design_request(value: unknown): value is DesignRequest {
    return is_record(value) && typeof value.name === 'string' && is_design_answers(value.design);
}

/** An expert definition can supply partial answers plus a list of choices to review. */
function is_inference(value: unknown): value is DesignInference {
    return is_record(value) && is_design_request(value.request) && Array.isArray(value.unknowns)
        && value.unknowns.every(item => typeof item === 'string');
}

/** A comparison row for one expert edit. */
function is_merge_field(value: unknown): value is DesignMergeField {
    return is_record(value) && typeof value.path === 'string' && typeof value.can_use_wizard === 'boolean'
        && (value.saved_value === null || typeof value.saved_value === 'string')
        && (value.wizard_value === null || typeof value.wizard_value === 'string');
}

/** The fields used from a component catalogue response. */
function is_catalogue_entry(value: unknown): value is CatalogueEntry {
    return is_record(value) && typeof value.id === 'string' && typeof value.name === 'string'
        && typeof value.category === 'string' && typeof value.support_note === 'string'
        && Array.isArray(value.params) && value.params.every(field => is_record(field)
            && typeof field.key === 'string' && typeof field.label === 'string' && Array.isArray(field.choices));
}

/** The startup's versioned catalogue snapshot. */
function is_catalogue(value: unknown): value is CatalogueView {
    return is_record(value) && typeof value.version === 'string' && is_array_of(value.entries, is_catalogue_entry)
        && Array.isArray(value.warnings);
}

/** A sourced curve with finite numeric coordinates. */
function is_chart(value: unknown): value is DesignChart {
    return is_record(value) && typeof value.id === 'string' && typeof value.label === 'string'
        && typeof value.x_unit === 'string' && typeof value.y_unit === 'string' && typeof value.source === 'string'
        && Array.isArray(value.series) && value.series.every(row => Array.isArray(row) && row.length === 2
            && row.every(entry => typeof entry === 'number' && Number.isFinite(entry)));
}

/** A numerical estimate carries its provenance even when inputs are missing. */
function is_estimate(value: unknown): value is DesignEstimate {
    const text = (entry: unknown): entry is string => typeof entry === 'string';
    const number_or_null = (entry: unknown) => entry === null || (typeof entry === 'number' && Number.isFinite(entry));
    return is_record(value) && text(value.id) && text(value.label) && text(value.unit)
        && text(value.formula_id) && text(value.formula) && (value.axis === null || text(value.axis))
        && number_or_null(value.value) && number_or_null(value.margin)
        && is_array_of(value.inputs, text) && is_array_of(value.sources, text) && is_array_of(value.assumptions, text)
        && (value.unavailable_reason === null || text(value.unavailable_reason));
}

/** Pure evaluation, including a partial tree and the status of the latest answers. */
function is_evaluation(value: unknown): value is DesignEvaluation {
    return is_record(value) && typeof value.ready === 'boolean' && is_kinematic_tree(value.kinematic_tree)
        && (value.definition_preview === null || is_machine_definition(value.definition_preview))
        && is_array_of(value.findings, is_design_finding) && Array.isArray(value.definition_findings)
        && Array.isArray(value.reach_areas) && Array.isArray(value.plate_outlines) && is_array_of(value.charts, is_chart)
        && is_array_of(value.estimates, is_estimate)
        && (value.capability === null || is_record(value.capability))
        && (value.wiring === null || (is_record(value.wiring) && is_record(value.wiring.pin_assignments)));
}

/** A rectangular head's proposed placements. */
function is_layout(value: unknown): value is DesignLayoutProposal {
    return is_record(value) && typeof value.head_id === 'string' && Array.isArray(value.placements)
        && Array.isArray(value.findings);
}

/** Projected tool heights for a named head. */
function is_heights(value: unknown): value is DesignHeightProposal {
    return is_record(value) && typeof value.head_id === 'string' && typeof value.feasible === 'boolean'
        && Array.isArray(value.heights) && Array.isArray(value.findings) && Array.isArray(value.conflicts)
        && Array.isArray(value.planes);
}

/** Checks a drive, guide or motor choice carried back to the editor. */
function is_component_choice(value: unknown): boolean {
    return is_record(value) && typeof value.catalogue_id === 'string' && is_record(value.params);
}

/** Checks a solver answer before it can be displayed or applied. */
function is_axis_option(value: unknown): value is DesignAxisOption {
    if (!is_record(value) || !is_record(value.axis)) return false;
    const axis = value.axis;
    const numbers = [value.steps_per_mm, value.resolution_mm, value.firmware_ceiling_mm_s,
        axis.travel_mm, axis.reduction, axis.motor_count, axis.microsteps];
    const endstops = ['none', 'mechanical', 'optical', 'inductive'];
    return numbers.every(number => typeof number === 'number' && Number.isFinite(number) && number > 0)
        && typeof value.meets_resolution === 'boolean' && is_axis_group(axis.axis_group)
        && [axis.drive, axis.motor, axis.guide].every(is_component_choice)
        && typeof axis.brake === 'boolean' && typeof axis.encoder === 'boolean'
        && (axis.counterbalance === null || is_component_choice(axis.counterbalance))
        && endstops.some(name => name === axis.endstop_min) && endstops.some(name => name === axis.endstop_max)
        && ['min', 'max', 'none'].some(name => name === axis.homing);
}

/** Recognizes groups for which the guided solver offers calibration. */
function is_axis_group(value: unknown): boolean {
    return ['x', 'y', 'z', 'towers'].some(name => name === value);
}

/** Checks that all alternatives refer to the requested axis group. */
function is_axis_proposal(value: unknown): value is DesignAxisProposal {
    return is_record(value) && is_axis_group(value.axis_group) && typeof value.basis === 'string'
        && (value.current === null || (is_axis_option(value.current) && value.current.axis.axis_group === value.axis_group))
        && is_array_of(value.options, is_axis_option) && value.options.every(option => option.axis.axis_group === value.axis_group);
}

/** Typed interface to the guided design endpoints. */
export class DesignService {
    /** Uses the application's ordinary error and transport handling. */
    public constructor(private readonly api: ApiService) {}

    /** Loads the active catalogue. */
    public catalogue(signal?: AbortSignal): Promise<ServiceResult<CatalogueView>> {
        return this.api.request({ method: 'GET', path: '/design/catalogue', guard: is_catalogue, signal });
    }

    /** Opens the server's canonical guided-router starter. */
    public starter(signal?: AbortSignal): Promise<ServiceResult<DesignRequest>> {
        return this.api.request({ method: 'GET', path: '/design/presets/router', guard: is_design_request, signal });
    }

    /** The shipped example designs. */
    public examples(signal?: AbortSignal): Promise<ServiceResult<ListPage<DesignPreset>>> {
        const guard = (value: unknown): value is ListPage<DesignPreset> => {
            const items = (value as ListPage<DesignPreset> | null)?.items;
            return Array.isArray(items) && items.every(item => typeof item.id === 'string' && is_design_request(item.request));
        };
        return this.api.request({ method: 'GET', path: '/design/presets', guard, signal });
    }

    /** Prepares a separate working copy from the saved expert definition. */
    public infer(machine_id: string, signal?: AbortSignal): Promise<ServiceResult<DesignInference>> {
        return this.api.request({ method: 'POST', path: '/design/infer', guard: is_inference, body: { machine_id }, signal });
    }

    /** Generates from the current answers without writing a machine. */
    public evaluate(body: DesignRequest, signal?: AbortSignal): Promise<ServiceResult<DesignEvaluation>> {
        return this.api.request({ method: 'POST', path: '/design/evaluate', guard: is_evaluation, body, signal });
    }

    /** Proposes an arrangement without applying it. */
    public arrange(body: { request: DesignRequest; head_id: string }, signal?: AbortSignal): Promise<ServiceResult<DesignLayoutProposal>> {
        return this.api.request({ method: 'POST', path: '/design/solve/layout', guard: is_layout, body, signal });
    }

    /** Proposes tool elevations without applying them. */
    public solve_heights(body: DesignHeightRequest, signal?: AbortSignal): Promise<ServiceResult<DesignHeightProposal>> {
        return this.api.request({ method: 'POST', path: '/design/solve/heights', guard: is_heights, body, signal });
    }

    /** Compares the selected axis with the catalogue's other linear drives. */
    public compare_axis(body: DesignAxisRequest, signal?: AbortSignal): Promise<ServiceResult<DesignAxisProposal>> {
        return this.api.request({ method: 'POST', path: '/design/solve/axis', guard: is_axis_proposal, body, signal });
    }

    /** Reviews the current draft against the expert edits at the saved revision. */
    public merge_preview(options: { machine_id: string; revision: number; body: DesignRequest; signal: AbortSignal }): Promise<ServiceResult<DesignMergeField[]>> {
        return this.api.request({ method: 'POST', path: `/machines/${encodeURIComponent(options.machine_id)}/design_merge_preview`,
            guard: (value): value is DesignMergeField[] => is_array_of(value, is_merge_field), body: options.body,
            headers: { 'If-Match': `"rev-${options.revision}"` }, signal: options.signal });
    }

    /** Loads Compatibility and Overview data for a saved guided machine. */
    public saved_advice(machine_id: string, signal?: AbortSignal): Promise<ServiceResult<RevisionedDesignAdvice>> {
        return revisioned_request(this.api, { method: 'GET', path: `/machines/${encodeURIComponent(machine_id)}/design_advice`,
            guard: is_saved_advice, signal });
    }

    /** Forces or removes a wizard acknowledgement at the exact reviewed revision. */
    public async update_acknowledgement(options: { machine_id: string; revision: number; change: DesignAcknowledgementChange }): Promise<ServiceResult<StoredDefinition>> {
        const result = await revisioned_request(this.api, { method: 'PUT', path: `/machines/${encodeURIComponent(options.machine_id)}/design_advice`,
            guard: is_machine_definition, body: options.change, headers: { 'If-Match': `"rev-${options.revision}"` } });
        return result.is_ok ? ok({ definition: result.value.value, revision: result.value.revision }) : result;
    }

    /** Saves new answers or revision-checked changes through the normal machine library. */
    public async save(options: { machine_id: string; revision: number | null; body: DesignRequest; use_generated_fields: string[] }): Promise<ServiceResult<StoredDefinition>> {
        const response = await revisioned_request(this.api, {
            method: 'POST', path: `/machines/${encodeURIComponent(options.machine_id)}/from_design`,
            guard: is_machine_definition,
            body: options.use_generated_fields.length === 0 ? options.body
                : { ...options.body, use_generated_fields: options.use_generated_fields },
            headers: options.revision === null ? { 'If-None-Match': '*' } : { 'If-Match': `"rev-${options.revision}"` },
        });
        return response.is_ok ? ok({ definition: response.value.value, revision: response.value.revision }) : response;
    }
}
