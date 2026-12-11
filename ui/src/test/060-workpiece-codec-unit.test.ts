// External
import { describe, expect, it } from 'vitest';

// Ours
import { HEIGHTFIELD_ERROR_CODES, SBHF_VERSION, decode_heightfield } from '../format/heightfield';
import type { Heightfield } from '../format/heightfield';
import { combine_layers, parse_tile_id } from '../format/tile_columns';
import type { LoadedTile } from '../services/heightfield_protocol';
import { make_sbhf } from './fixtures';

/** Unwraps a decoding result in a test. */
function decoded(buffer: ArrayBuffer): Heightfield {
    return expect_ok(decode_heightfield(buffer));
}

/** Throws unless the result succeeded. */
function expect_ok<T>(result: { is_ok: true; value: T } | { is_ok: false; error: { code: string } }): T {
    if (!result.is_ok) {
        throw new Error(`decoding failed: ${result.error.code}`);
    }
    return result.value;
}

describe('SBHF heightfield codec', () => {
    it('should decode the header, both float layers and the material bytes of a Rust-layout buffer', () => {
        const field = decoded(make_sbhf({
            width: 3, height: 2, top: [1, 2, 3, 4, 5, 6.5], bottom: [0, 0, 0.5, 0, 0, 0.25], material: [1, 1, 2, 2, 3, 3],
            level: 0, epoch: 9, version: 1234,
        }));
        expect([field.width, field.height, field.level, field.epoch, field.version]).toEqual([3, 2, 0, 9, 1234]);
        expect([field.pitch_mm, field.origin_x_mm, field.origin_y_mm]).toEqual([0.1, 12.5, -3.25]);
        expect([...field.top]).toEqual([1, 2, 3, 4, 5, 6.5]);
        expect([...field.bottom]).toEqual([0, 0, 0.5, 0, 0, 0.25]);
        expect([...field.material]).toEqual([1, 1, 2, 2, 3, 3]);
    });

    it('should keep NaN tops as "no material" and fill absent layers like the Rust decoder', () => {
        const field = decoded(make_sbhf({ width: 2, height: 2, top: [Number.NaN, 4, 5, Number.NaN] }));
        expect(Number.isNaN(field.top[0])).toBe(true);
        expect(field.top[1]).toBe(4);
        expect(Number.isNaN(field.top[3])).toBe(true);
        expect(field.bottom.every(Number.isNaN)).toBe(true);
        expect([...field.material]).toEqual([0, 0, 0, 0]);
    });

    it('should read the level as a signed byte', () => {
        expect(decoded(make_sbhf({ width: 1, height: 1, top: [1], level: -2 })).level).toBe(-2);
    });

    it('should reject a wrong magic, an unsupported version and truncated data with typed errors', () => {
        const bad_magic = decode_heightfield(make_sbhf({ width: 1, height: 1, top: [1], magic: 'SBMS' }));
        expect(bad_magic.is_ok).toBe(false);
        expect(!bad_magic.is_ok && bad_magic.error.code).toBe(HEIGHTFIELD_ERROR_CODES.bad_magic);
        const wrong_version = decode_heightfield(make_sbhf({ width: 1, height: 1, top: [1], format_version: SBHF_VERSION + 1 }));
        expect(!wrong_version.is_ok && wrong_version.error.code).toBe(HEIGHTFIELD_ERROR_CODES.unsupported_version);
        const cut = make_sbhf({ width: 4, height: 4, top: new Array<number>(16).fill(1), bottom: new Array<number>(16).fill(0) });
        const truncated = decode_heightfield(cut.slice(0, cut.byteLength - 1));
        expect(!truncated.is_ok && truncated.error.code).toBe(HEIGHTFIELD_ERROR_CODES.truncated);
        expect(decode_heightfield(new ArrayBuffer(2)).is_ok).toBe(false);
        expect(decode_heightfield(new ArrayBuffer(0)).is_ok).toBe(false);
    });
});

/** SYNTHETIC tile with the given top (and bottom) values. */
function layer(top: number[], bottom: number[], version: number): LoadedTile {
    return {
        width: 2, height: 1, level: 0, epoch: 1, version, pitch_mm: 0.1, origin_x_mm: 0, origin_y_mm: 0,
        top: Float32Array.from(top), bottom: Float32Array.from(bottom), etag: null,
    };
}

describe('tile ids and column merging', () => {
    it('should parse tile ids and reject malformed ones', () => {
        expect(parse_tile_id('z/0/3/17/2')).toEqual({ axis: 'z', level: 0, u: 3, v: 17, w: 2 });
        expect(parse_tile_id('q/0/3/17/2')).toBeNull();
        expect(parse_tile_id('z/0/3/17')).toBeNull();
        expect(parse_tile_id('z/0/-1/17/0')).toBeNull();
    });

    it('should merge the layers of a column taking the highest top and ignoring NaN', () => {
        const column = combine_layers(1, 2, [
            layer([1, Number.NaN], [0, Number.NaN], 3),
            layer([5, 2], [1, 1.5], 9),
            layer([Number.NaN, Number.NaN], [Number.NaN, Number.NaN], 4),
        ]);
        expect(column).not.toBeNull();
        expect([...column!.top]).toEqual([5, 2]);
        expect([...column!.bottom]).toEqual([0, 1.5]);
        expect([column!.u, column!.v, column!.version]).toEqual([1, 2, 9]);
        expect(combine_layers(0, 0, [])).toBeNull();
    });
});
