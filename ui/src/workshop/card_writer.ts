// Ours
import type { SdCardService } from '../services/SdCardService';
import { STALE_FILE } from '../services/SdCardService';
import type { ServiceError } from '../services/result';
import { GCODE_DIR } from './program_draft';
import { same_bytes } from './program_text';

/** How a change of one card file ended. A lost answer is settled by reading the file back, never by sending again. */
export type CardWrite =
    /** The card holds exactly the submitted bytes; `etag` is their tag. */
    | { kind: 'done'; etag: string }
    /** The card accepted the change, but its result could not be read back. */
    | { kind: 'pending' }
    /** The card holds something else than expected. Nothing was overwritten. */
    | { kind: 'conflict'; is_missing: boolean }
    /** The change did not happen. */
    | { kind: 'refused'; message: string }
    /** The answer was lost and the card cannot be read: the change may or may not have happened. */
    | { kind: 'uncertain'; message: string };

/** One file and what to write there. */
export interface CardWriteRequest { board_id: string; name: string; content: Blob }

/** Whether the answer says nothing about what the server did. */
function is_uncertain(error: ServiceError): boolean {
    return error.http_status === undefined || error.http_status >= 500;
}

/** Compares the card with submitted bytes. `unchanged_etag` is the tag the file had before. */
async function settle(sd: SdCardService, request: CardWriteRequest, unchanged_etag: string | null): Promise<CardWrite> {
    const [read, wanted] = await Promise.all([sd.read_bytes(request.board_id, `${GCODE_DIR}/${request.name}`), request.content.arrayBuffer()]);
    if (!read.is_ok) {
        if (read.error.http_status !== 404) return { kind: 'uncertain', message: read.error.message };
        return unchanged_etag === null ? { kind: 'refused', message: 'The card did not take the file. Try again.' } : { kind: 'conflict', is_missing: true };
    }
    if (same_bytes(read.value.bytes, new Uint8Array(wanted))) return read.value.etag === null ? { kind: 'pending' } : { kind: 'done', etag: read.value.etag };
    if (unchanged_etag !== null && read.value.etag === unchanged_etag) return { kind: 'refused', message: 'The card did not take the change. Try again.' };
    return { kind: 'conflict', is_missing: false };
}

/** Writes a new file; an existing one is never replaced. `is_read_back` proves the stored bytes and gets their tag. */
export async function create_file(sd: SdCardService, request: CardWriteRequest, is_read_back = true): Promise<CardWrite> {
    const file = new File([request.content], request.name, { type: 'text/plain' });
    const sent = await sd.upload({ board_id: request.board_id, folder: GCODE_DIR, file, is_overwrite: false });
    if (sent.is_ok) {
        if (!is_read_back) return { kind: 'pending' };
        const result = await settle(sd, request, null);
        return result.kind === 'done' ? result : { kind: 'pending' };
    }
    if (sent.error.code === 'file_exists') return { kind: 'conflict', is_missing: false };
    return is_uncertain(sent.error) ? settle(sd, request, null) : { kind: 'refused', message: sent.error.message };
}

/** Replaces exactly the version with `etag`. */
export async function replace_file(sd: SdCardService, request: CardWriteRequest & { etag: string }): Promise<CardWrite> {
    const { board_id, name, content, etag } = request;
    const sent = await sd.replace_program({ board_id, path: `${GCODE_DIR}/${name}`, content, etag });
    if (sent.is_ok) return sent.value === null ? settle(sd, request, etag) : { kind: 'done', etag: sent.value };
    if (sent.error.code === STALE_FILE) {
        // A retried request may meet the result of its own first attempt.
        const result = await settle(sd, request, etag);
        return result.kind === 'done' || result.kind === 'conflict' ? result : { kind: 'conflict', is_missing: false };
    }
    return is_uncertain(sent.error) ? settle(sd, request, etag) : { kind: 'refused', message: sent.error.message };
}

/** Deletes exactly the version with `etag`. `done` carries the tag of the file that is gone. */
export async function delete_file(sd: SdCardService, request: { board_id: string; name: string; etag: string }): Promise<CardWrite> {
    const { board_id, name, etag } = request;
    const path = `${GCODE_DIR}/${name}`;
    const sent = await sd.remove(board_id, path, etag);
    if (sent.is_ok) return { kind: 'done', etag };
    if (sent.error.code !== STALE_FILE && !is_uncertain(sent.error)) return { kind: 'refused', message: sent.error.message };
    const read = await sd.read_bytes(board_id, path);
    if (read.is_ok) {
        return sent.error.code !== STALE_FILE && read.value.etag === etag
            ? { kind: 'refused', message: 'The card did not delete the file. Try again.' } : { kind: 'conflict', is_missing: false };
    }
    if (read.error.http_status !== 404) return { kind: 'uncertain', message: read.error.message };
    return sent.error.code === STALE_FILE ? { kind: 'conflict', is_missing: true } : { kind: 'done', etag };
}
