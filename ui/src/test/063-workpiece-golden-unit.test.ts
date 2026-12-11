// External
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

// Ours
import { HEIGHTFIELD_ERROR_CODES, decode_heightfield } from '../format/heightfield';
import type { Heightfield } from '../format/heightfield';
import { inspect_sbtl_ray } from '../format/sbtl_ray';

/** A golden file, copied byte for byte from the fixtures written by the Rust encoder. */
function golden(name: string): ArrayBuffer {
    // Vitest runs from the `ui/` folder; `import.meta.url` is a server path there, not a file URL.
    const bytes = readFileSync(`src/test/golden/${name}`);
    return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
}

/** Decodes a golden file, failing the test on an error result. */
function decoded(name: string): Heightfield {
    const result = decode_heightfield(golden(name));
    if (!result.is_ok) {
        throw new Error(`${name}: ${result.error.code}`);
    }
    return result.value;
}

describe('golden SBHF fixtures shared with the Rust decoder', () => {
    it('should read every field of the two-material heightfield', () => {
        const field = decoded('sbhf_v2_material.bin');
        expect([field.width, field.height, field.level, field.epoch, field.version]).toEqual([3, 2, 0, 7, 42]);
        expect([field.pitch_mm, field.origin_x_mm, field.origin_y_mm]).toEqual([0.5, 10, -2.5]);
        expect(Number.isNaN(field.top[3])).toBe(true);
        expect([field.top[0], field.top[1], field.top[2], field.top[4], field.top[5]]).toEqual([4, 4, 2.5, 3, 3]);
        expect([...field.bottom].filter((v) => !Number.isNaN(v))).toEqual([0, 0, 0, 1, 0.5]);
        expect([...field.material]).toEqual([1, 1, 2, 0, 2, 1]);
    });

    it('should read the milled tile with the pocket 2 mm below the 4 mm top', () => {
        const field = decoded('sbhf_v2_plain.bin');
        expect([field.width, field.height, field.pitch_mm]).toEqual([32, 32, 0.25]);
        const tops = [...field.top];
        expect(tops.some((v) => Number.isNaN(v))).toBe(false);
        expect(Math.max(...tops)).toBe(4);
        expect(Math.min(...tops)).toBe(2);
        // The tool axis at (4, 4) mm is sample (16, 16).
        expect(field.top[16 * 32 + 16]).toBe(2);
    });

    it('should refuse the golden file with a future version byte', () => {
        const buffer = golden('sbhf_v2_material.bin');
        new Uint8Array(buffer)[4] = 3;
        const result = decode_heightfield(buffer);
        expect(result.is_ok ? '' : result.error.code).toBe(HEIGHTFIELD_ERROR_CODES.unsupported_version);
    });
});

describe('golden SBTL fixtures shared with the Rust decoder', () => {
    it('reads a uniform ray and the machined centre of a dense tile', () => {
        const uniform = inspect_sbtl_ray(golden('sbtl_v2_uniform.bin'), { u: 31, v: 31 });
        expect(uniform).toMatchObject({ is_ok: true, value: {
            epoch: 1, version: '0', pitch_mm: 0.25, is_present: true,
            intervals: [{ lo_mm: 0, hi_mm: 4, material: 1, tag: 0, flags: 3 }],
        } });
        const dense = inspect_sbtl_ray(golden('sbtl_v2_dense.bin'), { u: 16, v: 16 });
        expect(dense).toMatchObject({ is_ok: true, value: { version: '1', intervals: [{ lo_mm: 0, hi_mm: 2 }] } });
    });

    it('distinguishes an absent edge ray from a malformed request', () => {
        const edge = golden('sbtl_v2_edge.bin');
        expect(inspect_sbtl_ray(edge, { u: 20, v: 0 })).toMatchObject({ is_ok: true, value: { is_present: true } });
        expect(inspect_sbtl_ray(edge, { u: 21, v: 0 })).toMatchObject({ is_ok: true, value: { is_present: false, intervals: [] } });
        expect(inspect_sbtl_ray(edge, { u: 32, v: 0 })).toMatchObject({ is_ok: false });
        expect(inspect_sbtl_ray(edge.slice(0, -1), { u: 0, v: 0 })).toMatchObject({ is_ok: false });
    });
});
