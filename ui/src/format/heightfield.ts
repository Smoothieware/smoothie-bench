// Ours
import { fail, ok } from '../services/result';
import type { ServiceResult } from '../services/result';

/** `SBHF` magic bytes (spec 04 4.23.3). */
export const SBHF_MAGIC = 'SBHF';

/** The only `SBHF` version this decoder reads (`SURFACE_VERSION` of the Rust side). */
export const SBHF_VERSION = 2;

/** Size of the fixed header in bytes. */
export const SBHF_HEADER_BYTES = 64;

/** Flag bit: a material byte per sample follows the float layers. */
const FLAG_MATERIAL = 1;

/** Flag bit: a bottom layer follows the top layer. */
const FLAG_BOTTOM = 2;

/** Largest side accepted, a guard against absurd allocations from a corrupt header. */
const MAX_SIDE = 65536;

/** Stable codes of decoding failures. */
export const HEIGHTFIELD_ERROR_CODES = {
    bad_magic: 'heightfield_bad_magic',
    unsupported_version: 'heightfield_unsupported_version',
    truncated: 'heightfield_truncated',
} as const;

/** A decoded heightfield: one column per sample, row-major (`index = row * width + column`). */
export interface Heightfield {
    /** Samples along u. */
    width: number;
    /** Samples along v. */
    height: number;
    /** Tile level (signed byte). */
    level: number;
    /** Epoch of the workpiece. */
    epoch: number;
    /** Highest tile version. */
    version: number;
    /** Sample spacing, mm. */
    pitch_mm: number;
    /** Part-frame X of the first sample, mm. */
    origin_x_mm: number;
    /** Part-frame Y of the first sample, mm. */
    origin_y_mm: number;
    /** Highest material surface per sample, mm; NaN where there is no material. */
    top: Float32Array;
    /** Lowest material surface per sample, mm; NaN when unknown or no material. */
    bottom: Float32Array;
    /** Material index per sample. */
    material: Uint8Array;
}

/** Whether typed arrays share the file's little-endian byte order on this machine. */
const IS_LITTLE_ENDIAN_HOST = new Uint8Array(new Uint16Array([1]).buffer)[0] === 1;

/** Reads `count` little-endian floats starting at `start`. */
function read_floats(view: DataView, start: number, count: number): Float32Array {
    // Little-endian host and a 4-byte aligned start: one bulk copy instead of a DataView read per sample.
    if (IS_LITTLE_ENDIAN_HOST && start % 4 === 0 && view.byteOffset % 4 === 0) {
        return new Float32Array(view.buffer, view.byteOffset + start, count).slice();
    }
    const out = new Float32Array(count);
    for (let i = 0; i < count; i += 1) {
        out[i] = view.getFloat32(start + 4 * i, true);
    }
    return out;
}

/** Decodes the `SBHF` bytes written by `Heightfield::encode` (little-endian), byte for byte as the Rust decoder. */
export function decode_heightfield(buffer: ArrayBuffer): ServiceResult<Heightfield> {
    const bytes = new Uint8Array(buffer);
    const truncated = fail({
        code: HEIGHTFIELD_ERROR_CODES.truncated, message: 'heightfield truncated', is_retryable: false,
    });
    if (bytes.length < 5 || String.fromCharCode(bytes[0] ?? 0, bytes[1] ?? 0, bytes[2] ?? 0, bytes[3] ?? 0) !== SBHF_MAGIC) {
        return fail({ code: HEIGHTFIELD_ERROR_CODES.bad_magic, message: 'not an SBHF heightfield', is_retryable: false });
    }
    if (bytes[4] !== SBHF_VERSION) {
        return fail({
            code: HEIGHTFIELD_ERROR_CODES.unsupported_version,
            message: `SBHF version ${bytes[4] ?? -1} is not supported (expected ${SBHF_VERSION})`,
            is_retryable: false,
        });
    }
    if (bytes.length < SBHF_HEADER_BYTES) {
        return truncated;
    }
    const view = new DataView(buffer);
    const flags = bytes[5] ?? 0;
    const width = view.getUint32(8, true);
    const height = view.getUint32(12, true);
    if (width > MAX_SIDE || height > MAX_SIDE) {
        return truncated;
    }
    const n = width * height;
    const layers = 1 + ((flags & FLAG_BOTTOM) !== 0 ? 1 : 0);
    const material_bytes = (flags & FLAG_MATERIAL) !== 0 ? n : 0;
    if (bytes.length < SBHF_HEADER_BYTES + 4 * n * layers + material_bytes) {
        return truncated;
    }
    const top = read_floats(view, SBHF_HEADER_BYTES, n);
    const bottom = layers === 2 ? read_floats(view, SBHF_HEADER_BYTES + 4 * n, n) : new Float32Array(n).fill(Number.NaN);
    const material_start = SBHF_HEADER_BYTES + 4 * n * layers;
    const material = material_bytes > 0 ? bytes.slice(material_start, material_start + n) : new Uint8Array(n);
    const level = bytes[6] ?? 0;
    return ok({
        width,
        height,
        level: level > 127 ? level - 256 : level,
        epoch: view.getUint32(16, true),
        version: Number(view.getBigUint64(24, true)),
        pitch_mm: view.getFloat64(32, true),
        origin_x_mm: view.getFloat64(40, true),
        origin_y_mm: view.getFloat64(48, true),
        top,
        bottom,
        material,
    });
}
