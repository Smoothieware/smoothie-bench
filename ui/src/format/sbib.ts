/**
 * Decoder of the binary inspection geometry (`SBIB`, format 1) of `GET .../inspection/baseline`.
 * Layout: ASCII `SBIB`, little-endian u32 format, u32 metadata length, UTF-8 JSON metadata, then tightly packed
 * float32 position triples (part mm), float32 normal triples, one material byte per vertex and little-endian u32
 * indices, with no padding: everything is read through a DataView. Every count is checked before allocating.
 */

/** Largest accepted body (matches the server cap). */
export const MAX_SBIB_BYTES = 4 * 1024 * 1024;
const MAX_METADATA = 64 * 1024;
const HEADER = 12;

/** The decoded geometry and its identity metadata. */
export interface SbibGeometry {
    meta: Record<string, unknown>;
    positions: Float32Array;
    normals: Float32Array;
    materials: Uint8Array;
    indices: Uint32Array;
}

/** Why a body was refused. */
export class SbibError extends Error {}

function count(meta: Record<string, unknown>, key: string): number {
    const value = meta[key];
    if (typeof value !== 'number' || !Number.isSafeInteger(value) || value < 0) throw new SbibError(`metadata ${key} is not a count`);
    return value;
}

/** Decodes and validates one body; throws `SbibError` on any malformed length, value or index. */
export function decode_sbib(buffer: ArrayBuffer): SbibGeometry {
    if (buffer.byteLength > MAX_SBIB_BYTES) throw new SbibError('geometry larger than 4 MiB');
    if (buffer.byteLength < HEADER) throw new SbibError('geometry shorter than its header');
    const view = new DataView(buffer);
    const magic = String.fromCharCode(view.getUint8(0), view.getUint8(1), view.getUint8(2), view.getUint8(3));
    if (magic !== 'SBIB') throw new SbibError('not inspection geometry');
    if (view.getUint32(4, true) !== 1) throw new SbibError('unknown geometry format');
    const meta_bytes = view.getUint32(8, true);
    if (meta_bytes > MAX_METADATA || HEADER + meta_bytes > buffer.byteLength) throw new SbibError('metadata length out of range');
    let meta: unknown;
    try {
        meta = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(new Uint8Array(buffer, HEADER, meta_bytes)));
    } catch {
        throw new SbibError('metadata is not JSON');
    }
    if (typeof meta !== 'object' || meta === null || Array.isArray(meta)) throw new SbibError('metadata is not an object');
    const record = meta as Record<string, unknown>;
    const vertices = count(record, 'vertex_count');
    const indices = count(record, 'index_count');
    if (indices % 3 !== 0) throw new SbibError('index count is not whole triangles');
    const start = HEADER + meta_bytes;
    const materials_end = start + vertices * 24 + vertices;
    const indices_start = materials_end;
    if (indices_start + indices * 4 !== buffer.byteLength) throw new SbibError('geometry length does not match its counts');
    // Copies: the arrays start at arbitrary offsets and must outlive the response buffer.
    const positions = new Float32Array(vertices * 3);
    const normals = new Float32Array(vertices * 3);
    for (let i = 0; i < vertices * 3; i += 1) {
        positions[i] = view.getFloat32(start + i * 4, true);
        normals[i] = view.getFloat32(start + vertices * 12 + i * 4, true);
        if (!Number.isFinite(positions[i]) || !Number.isFinite(normals[i])) throw new SbibError('non-finite vertex');
    }
    const materials = new Uint8Array(buffer.slice(start + vertices * 24, materials_end));
    const index = new Uint32Array(indices);
    for (let i = 0; i < indices; i += 1) {
        const value = view.getUint32(indices_start + i * 4, true);
        if (value >= vertices) throw new SbibError('index outside the vertices');
        index[i] = value;
    }
    return { meta: record, positions, normals, materials, indices: index };
}
