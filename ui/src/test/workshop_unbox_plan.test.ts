import { describe, expect, it } from 'vitest';
import { unbox_plan } from '../workshop/unbox_plan';

describe('unbox plan', () => {
    it('picks a gesture per parcel', () => {
        expect(unbox_plan('parcel_envelope').kind).toBe('tear');
        expect(unbox_plan('parcel_crate')).toMatchObject({ kind: 'screws', count: 4 });
        expect(unbox_plan('parcel_pallet')).toMatchObject({ kind: 'straps', count: 2 });
        expect(unbox_plan('parcel_tube')).toMatchObject({ kind: 'cap', count: 1 });
        expect(unbox_plan('parcel_small').kind).toBe('tape');
        expect(unbox_plan('whatever').kind).toBe('tape');
    });
});
