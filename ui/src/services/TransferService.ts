// Ours
import type { MachineDefinition, MachineImport, ImportPreview, TemplateSummary } from '@shared-types/generated';
import type { ApiService, BinaryBody } from './ApiService';
import { is_machine_definition, is_record, is_template_summary } from './guards';
import type { ServiceResult } from './result';

/** How an upload is imported. */
export interface ImportChoice {
    /** Import under this id instead of the file's. */
    machine_id?: string;
    /** Replace the machine that has this id. */
    replace?: boolean;
}

/** True for the answer of an import preview. */
export function is_import_preview(value: unknown): value is ImportPreview {
    return is_record(value) && typeof value.machine_id === 'string' && typeof value.exists === 'boolean'
        && Array.isArray(value.errors) && Array.isArray(value.warnings) && Array.isArray(value.carried);
}

/** True for the answer of an import. */
export function is_machine_import(value: unknown): value is MachineImport {
    return is_record(value) && typeof value.machine_id === 'string'
        && Array.isArray(value.created) && Array.isArray(value.collisions);
}

/** Export, import and templates of machines (spec 06 section 6.6). */
export class TransferService {
    /** Creates the service on the shared API client. */
    public constructor(private readonly api: ApiService) {}

    /** Address of the TOML export of a stored machine. */
    public toml_url(machine_id: string): string {
        return this.api.url_for(`/machines/${encodeURIComponent(machine_id)}/export`);
    }

    /** Address of the bundle of a stored machine, with a board's files when one is named. */
    public bundle_url(machine_id: string, board_id: string | null): string {
        const query = board_id === null ? '' : `?board_id=${encodeURIComponent(board_id)}`;
        return this.api.url_for(`/machines/${encodeURIComponent(machine_id)}/bundle${query}`);
    }

    /** The TOML text of a stored machine. */
    public toml(machine_id: string): Promise<ServiceResult<BinaryBody>> {
        return this.api.request_bytes(`/machines/${encodeURIComponent(machine_id)}/export`);
    }

    /** `POST /machines/import/preview`: writes nothing. */
    public preview(file: File, choice: ImportChoice): Promise<ServiceResult<ImportPreview>> {
        return this.api.request({ method: 'POST', path: `/machines/import/preview${query_of(choice)}`, body: form_of(file), guard: is_import_preview });
    }

    /** `POST /machines/import`. */
    public import_file(file: File, choice: ImportChoice): Promise<ServiceResult<MachineImport>> {
        return this.api.request({ method: 'POST', path: `/machines/import${query_of(choice)}`, body: form_of(file), guard: is_machine_import });
    }

    /** `POST /machines/from_config`: a definition built from a board's `config.ini`, not yet stored. */
    public from_config(board_id: string, name: string): Promise<ServiceResult<MachineDefinition>> {
        return this.api.request({ method: 'POST', path: '/machines/from_config', body: { board_id, name }, guard: is_machine_definition });
    }

    /** `POST /machines/:id/save_as_template`. */
    public save_as_template(parameters: { machine_id: string; template_id: string; name: string; tags: string[] }): Promise<ServiceResult<TemplateSummary>> {
        const { machine_id, ...body } = parameters;
        return this.api.request({ method: 'POST', path: `/machines/${encodeURIComponent(machine_id)}/save_as_template`, body, guard: is_template_summary });
    }
}

function query_of(choice: ImportChoice): string {
    const query = new URLSearchParams();
    if (choice.machine_id) query.set('machine_id', choice.machine_id);
    if (choice.replace) query.set('replace', 'true');
    const text = query.toString();
    return text === '' ? '' : `?${text}`;
}

function form_of(file: File): FormData {
    const form = new FormData();
    form.append('file', file);
    return form;
}
