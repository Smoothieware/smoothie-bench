// External
import { describe, expect, it } from 'vitest';

// Ours
import { decode_sbms } from '../format/sbms';

/** One synthetic triangle with padded normals and optional provenance tags. */
function triangle(wide: boolean, tags: boolean): ArrayBuffer {
    const start = 64 + 36 + 12 + 4 + (tags ? 4 : 0);
    const data = new ArrayBuffer(start + (wide ? 12 : 6));
    const header = new DataView(data);
    header.setUint32(0, 0x53424d53);
    header.setUint8(4, 2);
    header.setUint8(5, 3 | (wide ? 4 : 0) | (tags ? 8 : 0));
    header.setUint32(8, 3, true);
    header.setUint32(12, 3, true);
    header.setUint32(16, 5, true);
    header.setBigUint64(24, 31n, true);
    header.setFloat64(32, -15, true);
    new Float32Array(data, 64, 9).set([0, 0, 0, 1, 0, 0, 0, 1, 0]);
    new (wide ? Uint32Array : Uint16Array)(data, start).set([0, 1, 2]);
    return data;
}

describe('shared workpiece contour', () => {
    it('reads padded streams and the original frame for both index widths', () => {
        for (const wide of [false, true]) for (const tags of [false, true]) {
            const mesh = decode_sbms(triangle(wide, tags), 5);
            expect(mesh?.version).toBe(31);
            expect(mesh?.origin).toEqual([-15, 0, 0]);
            expect(Array.from(mesh?.indices ?? [])).toEqual([0, 1, 2]);
        }
    });
    it('refuses another epoch, truncation and out-of-range indices', () => {
        const bytes = triangle(false, true);
        expect(decode_sbms(bytes, 4)).toBeNull();
        expect(decode_sbms(bytes.slice(0, -1), 5)).toBeNull();
        new DataView(bytes).setUint16(bytes.byteLength - 2, 3, true);
        expect(decode_sbms(bytes, 5)).toBeNull();
    });
});
