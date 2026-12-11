// Ours
import type { ApiService, RequestOptions } from './ApiService';
import { CLIENT_ERROR_CODES, fail, ok } from './result';
import type { ServiceResult } from './result';

/** Reads the definition revision shared by a machine and its derived views. */
export async function revisioned_request<T>(api: ApiService, options: RequestOptions<T>): Promise<ServiceResult<{ value: T; revision: number }>> {
    let tag: string | null = null;
    const result = await api.request({ ...options, on_headers: headers => { tag = headers.get('ETag'); } });
    if (!result.is_ok) return result;
    const revision = Number(/^"rev-(\d+)"$/.exec(tag ?? '')?.[1]);
    if (!Number.isSafeInteger(revision) || revision <= 0) {
        return fail({ code: CLIENT_ERROR_CODES.response_schema_mismatch, is_retryable: false,
            message: 'The server sent a response without its saved machine revision.' });
    }
    return ok({ value: result.value, revision });
}
