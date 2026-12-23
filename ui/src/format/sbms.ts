/** Shared-store surface mesh, as written by SurfaceMesh::encode in bench_workpiece. */
export interface SurfaceBuffers {
    positions: Float32Array;
    normals: Int8Array;
    indices: Uint16Array | Uint32Array;
    origin: [number, number, number];
    version: number;
}

/** Each byte stream in SBMS version 2 ends at a four-byte boundary. */
function aligned(size: number): number {
    return Math.ceil(size / 4) * 4;
}

/** Reject stale epochs and malformed geometry before passing any view to the renderer. */
export function decode_sbms(bytes: ArrayBuffer, epoch: number): SurfaceBuffers | null {
    if (bytes.byteLength < 64) return null;
    const view = new DataView(bytes);
    if (view.getUint32(0) !== 0x53424d53 || view.getUint8(4) !== 2 || view.getUint32(16, true) !== epoch) return null;
    const flags = view.getUint8(5);
    const count = view.getUint32(8, true);
    const length = view.getUint32(12, true);
    if ((flags & 3) !== 3 || !count || !length || length % 3 !== 0) return null;
    const normal_start = 64 + count * 12;
    const index_start = normal_start + aligned(3 * count) + aligned(count) * (flags & 8 ? 2 : 1);
    const Index = flags & 4 ? Uint32Array : Uint16Array;
    if (index_start + length * Index.BYTES_PER_ELEMENT !== bytes.byteLength) return null;
    const indices = new Index(bytes, index_start, length);
    const positions = new Float32Array(bytes, 64, 3 * count);
    const origin: SurfaceBuffers['origin'] = [view.getFloat64(32, true), view.getFloat64(40, true), view.getFloat64(48, true)];
    if (!origin.every(Number.isFinite) || !positions.every(Number.isFinite) || indices.some(i => i >= count)) return null;
    return { positions, indices, origin, normals: new Int8Array(bytes, normal_start, count * 3), version: Number(view.getBigUint64(24, true)) };
}
