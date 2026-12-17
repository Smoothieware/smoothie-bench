// External
import type { JobView, ListPage, SdEntry, SdImageInfo } from '@shared-types/generated';

// Ours
import { encoded_path } from '../format/sd_path';
import type { ApiService } from './ApiService';
import { is_array_of, is_record } from './guards';
import { fail, ok } from './result';
import type { ServiceResult } from './result';
import { decode_program } from '../workshop/program_text';

/** Code of a conditional change refused because the card holds another version. */
export const STALE_FILE = 'stale_file';

/** One strong quoted tag, the only validator the board's card routes produce. */
const QUOTED_TAG = /^"[\x21\x23-\x7e]+"$/;

/** The bytes and version tag of one card file, from the same answer. */
export interface CardBytes {
    bytes: Uint8Array<ArrayBuffer>;
    /** Quoted tag for `If-Match`, or null when the answer had none that can be trusted. */
    etag: string | null;
}

/** A program read for editing. */
export interface CardProgram { text: string; etag: string | null }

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

/** A validator that can be sent back, or null (weak, missing and malformed tags cannot protect a replacement). */
function quoted_tag(value: string | null): string | null {
    return value !== null && QUOTED_TAG.test(value) ? value : null;
}

/** The answer for binary or legacy-encoded files; the download stays available. */
const NOT_TEXT = fail({ code: 'invalid_request', message: 'This is not a UTF-8 text file. Download it to inspect the original bytes.', is_retryable: false });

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

    /** `DELETE /boards/{id}/sd/files/{path}`; `config.ini` is refused. With a tag, a file that changed since is kept (`stale_file`). */
    public remove(board_id: string, path: string, etag?: string): Promise<ServiceResult<undefined>> {
        return this.api.request({
            method: 'DELETE', path: `${this.root(board_id)}/files/${encoded_path(path)}`, guard: is_nothing, is_empty_allowed: true,
            ...(etag === undefined ? {} : { headers: { 'If-Match': etag } }),
        });
    }

    /** `PUT /boards/{id}/sd/files/{path}` with `If-Match`: replaces exactly the version with `etag`, and answers the new tag. */
    public async replace_program(parameters: { board_id: string; path: string; content: Blob; etag: string }): Promise<ServiceResult<string | null>> {
        const { board_id, path, content, etag } = parameters;
        let written: string | null = null;
        const done = await this.api.request({
            method: 'PUT', path: `${this.root(board_id)}/files/${encoded_path(path)}`, guard: is_nothing, is_empty_allowed: true,
            // A Blob is sent as it is; a string would be JSON-encoded.
            body: content, headers: { 'If-Match': etag }, on_headers: headers => { written = quoted_tag(headers.get('etag')); },
        });
        return done.is_ok ? ok(written) : done;
    }

    /** A card file's bytes with the tag of the same answer. */
    public async read_bytes(board_id: string, path: string): Promise<ServiceResult<CardBytes>> {
        const body = await this.api.request_bytes(`${this.root(board_id)}/files/${encoded_path(path)}`);
        return body.is_ok ? ok({ bytes: new Uint8Array(body.value.bytes), etag: quoted_tag(body.value.etag) }) : body;
    }

    /** A program's exact text with the tag needed to replace it safely. */
    public async read_program(board_id: string, path: string): Promise<ServiceResult<CardProgram>> {
        const body = await this.read_bytes(board_id, path);
        if (!body.is_ok) return body;
        const text = decode_program(body.value.bytes);
        return text === null ? NOT_TEXT : ok({ text, etag: body.value.etag });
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
        const program = await this.read_program(board_id, path);
        return program.is_ok ? ok(program.value.text) : program;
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
