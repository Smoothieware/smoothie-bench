// Ours
import { CLIENT_ERROR_CODES, fail, ok } from '../services/result';
import type { ServiceResult } from '../services/result';

const HEADER_BYTES = 80;
const INTERVAL_BYTES = 12;

/** Diagnostic view of one ray in a server interval record. */
export interface SbtlRay {
    epoch: number;
    version: string;
    pitch_mm: number;
    axis_origin_mm: number;
    is_present: boolean;
    intervals: { lo_mm: number; hi_mm: number; material: number; tag: number; flags: number }[];
}

/** Decodes one selected ray of a version 2 f32 SBTL record. Offsets are relative to the axis origin. */
export function inspect_sbtl_ray(bytes: ArrayBuffer, ray: { u: number; v: number }): ServiceResult<SbtlRay> {
    const invalid = (message: string): ServiceResult<SbtlRay> => fail({
        code: CLIENT_ERROR_CODES.response_schema_mismatch, message, is_retryable: false,
    });
    const record = new DataView(bytes);
    if (record.byteLength < HEADER_BYTES || record.getUint32(0) !== 0x5342544c || record.getUint8(4) !== 2) {
        return invalid('The response is not a version 2 interval tile.');
    }
    const flags = record.getUint8(5);
    if (flags > 3 || record.getUint8(6) > 2 || HEADER_BYTES + record.getUint32(12, true) !== record.byteLength) {
        return invalid('The interval tile uses an unsupported format or has an invalid body length.');
    }
    const width = record.getUint16(36, true);
    const height = record.getUint16(38, true);
    if (!Number.isInteger(ray.u) || !Number.isInteger(ray.v) || ray.u < 0 || ray.u >= width || ray.v < 0 || ray.v >= height) {
        return fail({ code: CLIENT_ERROR_CODES.invalid_request, message: `Choose a ray inside ${width} × ${height}.`, is_retryable: false });
    }

    const count = width * height;
    const index = ray.v * width + ray.u;
    const is_uniform = (flags & 1) !== 0;
    const has_bitmap = (flags & 2) !== 0;
    const offsets_start = HEADER_BYTES + (has_bitmap ? Math.ceil(count / 32) * 4 : 0);
    const intervals_start = offsets_start + (is_uniform ? 4 : (count + 1) * 4);
    if (intervals_start > record.byteLength) return invalid('The interval tile offset table is truncated.');
    const is_present = !has_bitmap || (record.getUint8(HEADER_BYTES + Math.floor(index / 8)) & (1 << (index % 8))) !== 0;
    const first = is_uniform ? 0 : record.getUint32(offsets_start + index * 4, true);
    const past = is_uniform ? record.getUint32(offsets_start, true) : record.getUint32(offsets_start + (index + 1) * 4, true);
    const total = is_uniform ? past : record.getUint32(offsets_start + count * 4, true);
    if (past < first || past > total || intervals_start + total * INTERVAL_BYTES !== record.byteLength) {
        return invalid('The interval tile points outside its body.');
    }
    const intervals: SbtlRay['intervals'] = [];
    for (let item = first; is_present && item < past; item += 1) {
        const at = intervals_start + item * INTERVAL_BYTES;
        const lo_mm = record.getFloat32(at, true);
        const hi_mm = record.getFloat32(at + 4, true);
        const material = record.getUint8(at + 8);
        if (!Number.isFinite(lo_mm) || !Number.isFinite(hi_mm) || hi_mm <= lo_mm || material === 0) {
            return invalid('The selected ray has an invalid material interval.');
        }
        intervals.push({ lo_mm, hi_mm, material, tag: record.getUint8(at + 9), flags: record.getUint8(at + 10) });
    }
    return ok({
        epoch: record.getUint32(8, true), version: record.getBigUint64(16, true).toString(),
        pitch_mm: record.getFloat64(40, true), axis_origin_mm: record.getFloat64(64, true), is_present, intervals,
    });
}
