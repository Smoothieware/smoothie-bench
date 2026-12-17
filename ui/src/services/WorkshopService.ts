// Ours
import type { ShopEntry, WorkshopCommand, CommandOutcome, ListPage, Workshop } from '@shared-types/generated';
import type { ApiService } from './ApiService';
import type { ServiceResult } from './result';
import { is_catalogue_page, is_command_outcome, is_workshop } from './workshop_guards';

/** The workshop routes (plan 20 section 20.7) and the in-game shop catalogue. */
export class WorkshopService {
    /** Creates the service on the API client. */
    public constructor(private readonly api: ApiService) {}

    /** `GET /workshops/{id}`: the whole state; the `default` workshop is created on first read. */
    public get(workshop_id: string, signal?: AbortSignal): Promise<ServiceResult<Workshop>> {
        return this.api.request({ method: 'GET', path: `/workshops/${encodeURIComponent(workshop_id)}`, guard: is_workshop, signal });
    }

    /** `POST /workshops/{id}/commands`: one atomic batch; `revision` is sent as `If-Match` when known. */
    public apply(workshop_id: string, command_id: string, commands: WorkshopCommand[], revision: number | null): Promise<ServiceResult<CommandOutcome>> {
        const headers: Record<string, string> = revision === null ? {} : { 'If-Match': `"rev-${revision}"` };
        return this.api.request({
            method: 'POST', path: `/workshops/${encodeURIComponent(workshop_id)}/commands`, guard: is_command_outcome,
            body: { command_id, commands }, headers,
        });
    }

    /** `POST /workshops/{id}/check`: whether a batch would be accepted, with the refusal when not. */
    public check(workshop_id: string, commands: WorkshopCommand[]): Promise<ServiceResult<undefined>> {
        return this.api.request({
            method: 'POST', path: `/workshops/${encodeURIComponent(workshop_id)}/check`, guard: (v): v is undefined => v === undefined,
            body: { command_id: 'check', commands }, is_empty_allowed: true,
        });
    }

    /** `POST /workshops/{id}/undo`. */
    public undo(workshop_id: string, revision: number): Promise<ServiceResult<CommandOutcome>> {
        return this.api.request({ method: 'POST', path: `/workshops/${encodeURIComponent(workshop_id)}/undo`, headers: { 'If-Match': `"rev-${revision}"` }, guard: is_command_outcome });
    }

    /** `POST /workshops/{id}/redo`. */
    public redo(workshop_id: string, revision: number): Promise<ServiceResult<CommandOutcome>> {
        return this.api.request({ method: 'POST', path: `/workshops/${encodeURIComponent(workshop_id)}/redo`, headers: { 'If-Match': `"rev-${revision}"` }, guard: is_command_outcome });
    }

    /** `GET /shop/catalogue`. */
    public catalogue(): Promise<ServiceResult<ListPage<ShopEntry>>> {
        return this.api.request({ method: 'GET', path: '/shop/catalogue', guard: is_catalogue_page });
    }
}
