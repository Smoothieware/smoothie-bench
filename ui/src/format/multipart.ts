// Ours
import { fail, ok } from '../services/result';
import type { ServiceResult } from '../services/result';

/** One part of a `multipart/mixed` body. */
export interface MultipartPart {
    /** Header values by lower-case name. */
    headers: Map<string, string>;
    /** The part's own bytes (a copy, so it can be decoded or transferred alone). */
    body: ArrayBuffer;
}

/** Stable code of a malformed multipart body. */
export const MULTIPART_ERROR_CODE = 'multipart_malformed';

const CRLF = [13, 10];

/** The `boundary` parameter of a `Content-Type` value, or `null`. */
export function multipart_boundary(content_type: string | null): string | null {
    const match = /boundary=(?:"([^"]+)"|([^;\s]+))/i.exec(content_type ?? '');
    return match === null ? null : (match[1] ?? match[2] ?? null);
}

function malformed(message: string): ServiceResult<never> {
    return fail({ code: MULTIPART_ERROR_CODE, message, is_retryable: false });
}

/** Index of the first occurrence of `needle` in `bytes` from `from`, or -1. */
function index_of(bytes: Uint8Array, needle: Uint8Array, from: number): number {
    const last = bytes.length - needle.length;
    outer: for (let i = from; i <= last; i += 1) {
        for (let j = 0; j < needle.length; j += 1) {
            if (bytes[i + j] !== needle[j]) continue outer;
        }
        return i;
    }
    return -1;
}

/**
 * Splits a `multipart/mixed` body (the server's `tiles:batch` answer). A part with `Content-Length` is read by
 * length, so binary payloads containing the boundary text are safe; a part without one runs to the next boundary.
 */
export function parse_multipart(bytes: Uint8Array, boundary: string): ServiceResult<MultipartPart[]> {
    const encoder = new TextEncoder();
    const decoder = new TextDecoder();
    const delimiter = encoder.encode(`--${boundary}`);
    const next_delimiter = encoder.encode(`\r\n--${boundary}`);
    const header_end = encoder.encode('\r\n\r\n');
    const parts: MultipartPart[] = [];
    let at = index_of(bytes, delimiter, 0);
    if (at < 0) return malformed('the first boundary is missing');
    for (;;) {
        at += delimiter.length;
        if (bytes[at] === 45 && bytes[at + 1] === 45) return ok(parts);
        if (bytes[at] !== CRLF[0] || bytes[at + 1] !== CRLF[1]) return malformed('a boundary line is not terminated');
        at += 2;
        const end_of_headers = index_of(bytes, header_end, at - 2);
        if (end_of_headers < 0) return malformed('a part has no header end');
        const headers = new Map<string, string>();
        const text = decoder.decode(bytes.subarray(at, end_of_headers));
        for (const line of text.split('\r\n')) {
            const colon = line.indexOf(':');
            if (colon > 0) headers.set(line.slice(0, colon).trim().toLowerCase(), line.slice(colon + 1).trim());
        }
        const start = end_of_headers + 4;
        const declared = Number(headers.get('content-length'));
        let stop: number;
        if (headers.has('content-length') && Number.isInteger(declared) && declared >= 0) {
            stop = start + declared;
            if (stop > bytes.length) return malformed('a part is shorter than its Content-Length');
            if (index_of(bytes, next_delimiter, stop) !== stop) return malformed('a part is not followed by a boundary');
        } else {
            stop = index_of(bytes, next_delimiter, start);
            if (stop < 0) return malformed('a part is not followed by a boundary');
        }
        parts.push({ headers, body: bytes.slice(start, stop).buffer });
        at = stop + 2;
    }
}
