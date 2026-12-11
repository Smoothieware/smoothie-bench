// Ours
import type { ListPage, MachineDefinition, MachineFootprint, MachineSummary, TemplateSummary, ValidationReport, WorkspaceProfile, SlotLayout, SlotLayoutRequest } from '@shared-types/generated';
import type { ApiService } from './ApiService';
import { is_board_list, is_machine_definition, is_machine_footprint, is_machine_summary_page, is_validation_report, is_workspace_profile, is_slot_layout } from './guards';
import { ok } from './result';
import type { ServiceResult } from './result';
import { revisioned_request } from './revisioned_request';

/** A stored definition with the revision to name when saving over it. */
export interface StoredDefinition {
    definition: MachineDefinition;
    revision: number;
}

/** What names a new machine. */
export interface NewMachineName {
    /** Display name; the server derives the id from it. */
    name: string;
}

/** Saved machine definitions (spec 06 section 6.6). */
export class DefinitionService {
    /** Creates the service on the shared API client. */
    public constructor(private readonly api: ApiService) {}

    /** `GET /machines`. */
    public list(signal?: AbortSignal): Promise<ServiceResult<ListPage<MachineSummary>>> {
        return this.api.request({ method: 'GET', path: '/machines', guard: is_machine_summary_page, signal });
    }

    /** `GET /machines/{id}/footprint`: the estimated outer size of a machine. */
    public footprint(machine_id: string): Promise<ServiceResult<MachineFootprint>> {
        return this.api.request({ method: 'GET', path: `/machines/${encodeURIComponent(machine_id)}/footprint`, guard: is_machine_footprint });
    }

    /** `GET /machines/templates`. */
    public list_templates(signal?: AbortSignal): Promise<ServiceResult<ListPage<TemplateSummary>>> {
        return this.api.list_templates(signal);
    }

    /** Creates a named expert definition with a root link and no motion or peripherals. */
    public create_empty(name: string): Promise<ServiceResult<MachineDefinition>> {
        return this.api.request({
            method: 'POST', path: '/machines', guard: is_machine_definition,
            body: {
                schema_version: 2, name, kinematics: { type: 'cartesian' },
                tree: { root: 'frame', links: [{ link_id: 'frame' }] },
            },
        });
    }

    /** `POST /machines/from_template`: the machine, and unless `create_board` is false its board and the board's files. */
    public create_from_template(parameters: NewMachineName & { template_id: string; create_board?: boolean }): Promise<ServiceResult<MachineDefinition>> {
        return this.api.request({
            method: 'POST', path: '/machines/from_template', guard: is_machine_definition,
            body: { template_id: parameters.template_id, name: parameters.name, create_board: parameters.create_board },
        });
    }

    /** `POST /machines/:id/duplicate`. */
    public duplicate(parameters: NewMachineName & { machine_id: string }): Promise<ServiceResult<MachineDefinition>> {
        return this.api.request({
            method: 'POST', path: `/machines/${encodeURIComponent(parameters.machine_id)}/duplicate`,
            guard: is_machine_definition, body: { name: parameters.name },
        });
    }

    /** `DELETE /machines/:id`. */
    public remove(machine_id: string): Promise<ServiceResult<undefined>> {
        return this.api.request({
            method: 'DELETE', path: `/machines/${encodeURIComponent(machine_id)}`,
            guard: (value: unknown): value is undefined => value === undefined, is_empty_allowed: true,
        });
    }

    /** `GET /machines/:id` with its revision. */
    public get(machine_id: string, signal?: AbortSignal): Promise<ServiceResult<StoredDefinition>> {
        return this.stored({ method: 'GET', machine_id, signal });
    }

    /** `PUT /machines/:id` over `revision`; fails with `stale_revision` when someone saved since. */
    public save(parameters: { definition: MachineDefinition; revision: number }): Promise<ServiceResult<StoredDefinition>> {
        return this.stored({
            method: 'PUT', machine_id: parameters.definition.machine_id, body: parameters.definition,
            headers: { 'If-Match': `"rev-${parameters.revision}"` },
        });
    }

    /** `GET /boards`: the first board that belongs to a machine, or null. */
    public async board_of(machine_id: string, signal?: AbortSignal): Promise<ServiceResult<string | null>> {
        const result = await this.api.request({ method: 'GET', path: '/boards', guard: is_board_list, signal });
        if (!result.is_ok) return result;
        return ok(result.value.items.find(item => item.definition.machine_id === machine_id)?.definition.board_id ?? null);
    }

    /** `POST /machines/workspace`: how far a linear delta reaches at each height. */
    public workspace(definition: MachineDefinition, signal?: AbortSignal): Promise<ServiceResult<WorkspaceProfile>> {
        return this.api.request({ method: 'POST', path: '/machines/workspace', guard: is_workspace_profile, body: definition, signal });
    }

    /** `POST /machines/suggest_slot_layout`: evenly spaced tool-changer slots. */
    public slot_layout(request: SlotLayoutRequest, signal?: AbortSignal): Promise<ServiceResult<SlotLayout>> {
        return this.api.request({ method: 'POST', path: '/machines/suggest_slot_layout', guard: is_slot_layout, body: request, signal });
    }

    /** `POST /machines/validate`: definition findings, plus the fit with one board's files. */
    public validate(parameters: {
        definition: MachineDefinition; board_id: string | null; signal?: AbortSignal;
    }): Promise<ServiceResult<ValidationReport>> {
        const query = parameters.board_id === null ? '' : `?board_id=${encodeURIComponent(parameters.board_id)}`;
        return this.api.request({
            method: 'POST', path: `/machines/validate${query}`, guard: is_validation_report,
            body: parameters.definition, signal: parameters.signal,
        });
    }

    /** One definition request whose answer carries `ETag: "rev-N"`. */
    private async stored(options: {
        method: 'GET' | 'PUT'; machine_id: string; body?: unknown;
        headers?: Record<string, string>; signal?: AbortSignal;
    }): Promise<ServiceResult<StoredDefinition>> {
        const result = await revisioned_request(this.api, {
            method: options.method, path: `/machines/${encodeURIComponent(options.machine_id)}`,
            guard: is_machine_definition, body: options.body, headers: options.headers, signal: options.signal,
        });
        return result.is_ok ? ok({ definition: result.value.value, revision: result.value.revision }) : result;
    }

    /** Address of a template's picture. */
    public thumbnail_url(template_id: string): string {
        return this.api.url_for(`/machines/templates/${encodeURIComponent(template_id)}/thumbnail.png`);
    }
}
