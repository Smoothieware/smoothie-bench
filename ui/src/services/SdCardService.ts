// External
import type { JobView, ListPage, SdEntry, SdImageInfo } from '@shared-types/generated';

// Ours
import { encoded_path } from '../format/sd_path';
import type { ApiService } from './ApiService';
import { is_array_of, is_record } from './guards';
import { ok } from './result';
import type { ServiceResult } from './result';

/** A listing of a card folder. */
export function is_sd_page(value: unknown): value is ListPage<SdEntry> {
    return is_record(value) && is_array_of(value.items, (item: unknown): item is SdEntry =>
        is_record(item) && typeof item.name === 'string' && typeof item.path === 'string' && typeof item.kind === 'string'
        && typeof item.size_bytes === 'number' && typeof item.modified_at === 'string');
}

/** True for the empty answer of a change. */
function is_nothing(value: unknown): value is undefined {
    return value === undefined || value === null;
}

/** How the card is stored. */
export function is_image_info(value: unknown): value is SdImageInfo {
    return is_record(value) && is_record(value.backing) && typeof value.backing.kind === 'string' && typeof value.is_recovery_pending === 'boolean';
}

/** A background conversion. */
export function is_job_view(value: unknown): value is JobView {
    return is_record(value) && typeof value.job_id === 'string' && typeof value.state === 'string' && typeof value.progress === 'number';
}

/** The files on a board's card. */
export class SdCardService {
    /** @param api the HTTP client. */
    public constructor(private readonly api: ApiService) {}

    /** `GET /boards/{id}/sd/files?path=`. */
    public list(board_id: string, folder: string): Promise<ServiceResult<ListPage<SdEntry>>> {
        return this.api.request({ method: 'GET', path: `${this.root(board_id)}/files?path=${encodeURIComponent(folder)}`, guard: is_sd_page });
    }

    /** `POST /boards/{id}/sd/upload`: without `is_overwrite` an existing file is refused (`file_exists`). */
    public upload(parameters: { board_id: string; folder: string; file: File; is_overwrite: boolean }): Promise<ServiceResult<ListPage<SdEntry>>> {
        const { board_id, folder, file, is_overwrite } = parameters;
        const form = new FormData();
        form.append('file', file, file.name);
        return this.api.request({
            method: 'POST', path: `${this.root(board_id)}/upload?dir=${encodeURIComponent(folder)}&overwrite=${is_overwrite}`,
            guard: is_sd_page, body: form,
        });
    }

    /** `DELETE /boards/{id}/sd/files/{path}`; `config.ini` is refused. */
    public remove(board_id: string, path: string): Promise<ServiceResult<undefined>> {
        return this.api.request({
            method: 'DELETE', path: `${this.root(board_id)}/files/${encoded_path(path)}`, guard: is_nothing, is_empty_allowed: true,
        });
    }

    /** `POST /boards/{id}/sd/directories`. */
    public make_folder(board_id: string, path: string): Promise<ServiceResult<undefined>> {
        return this.api.request({
            method: 'POST', path: `${this.root(board_id)}/directories`, guard: is_nothing, body: { path }, is_empty_allowed: true,
        });
    }

    /** The address a file downloads from. */
    public download_url(board_id: string, path: string): string {
        return this.api.url_for(`${this.root(board_id)}/files/${encoded_path(path)}`);
    }

    /** The text of a file on the card (for drawing a program, never for running it). */
    public async read_text(board_id: string, path: string): Promise<ServiceResult<string>> {
        const body = await this.api.request_bytes(`${this.root(board_id)}/files/${encoded_path(path)}`);
        return body.is_ok ? ok(new TextDecoder().decode(body.value.bytes)) : body;
    }

    /** `GET /boards/{id}/sd/image`. */
    public image_info(board_id: string): Promise<ServiceResult<SdImageInfo>> {
        return this.api.request({ method: 'GET', path: `${this.root(board_id)}/image`, guard: is_image_info });
    }

    /** `POST /boards/{id}/sd/image`: answers the conversion job. */
    public image_create(board_id: string, size_mib: number): Promise<ServiceResult<JobView>> {
        return this.api.request({ method: 'POST', path: `${this.root(board_id)}/image`, guard: is_job_view, body: { size_mib } });
    }

    /** `POST /boards/{id}/sd/image/extract`, switching the board back to the folder. */
    public image_extract(board_id: string): Promise<ServiceResult<JobView>> {
        return this.api.request({ method: 'POST', path: `${this.root(board_id)}/image/extract`, guard: is_job_view, body: { switch_to_folder: true } });
    }

    /** `POST /boards/{id}/sd/image/attach` with an uploaded image. */
    public image_attach(board_id: string, file: File): Promise<ServiceResult<SdImageInfo>> {
        const form = new FormData();
        form.append('file', file, file.name);
        return this.api.request({ method: 'POST', path: `${this.root(board_id)}/image/attach`, guard: is_image_info, body: form });
    }

    /** The address the image downloads from. */
    public image_url(board_id: string): string {
        return this.api.url_for(`${this.root(board_id)}/image/download`);
    }

    /** `GET /jobs/{id}`. */
    public job(job_id: string): Promise<ServiceResult<JobView>> {
        return this.api.request({ method: 'GET', path: `/jobs/${encodeURIComponent(job_id)}`, guard: is_job_view });
    }

    /** The card routes of a board. */
    private root(board_id: string): string {
        return `/boards/${encodeURIComponent(board_id)}/sd`;
    }
}
