import { describe, expect, it } from 'vitest';
import { unbox_plan } from '../workshop/unbox_plan';

describe('unbox plan', () => {
    it('opens each parcel the way it is opened in a real workshop', () => {
        expect(unbox_plan('parcel_envelope')).toMatchObject({ kind: 'tear', steps: ['tear'] });
        expect(unbox_plan('parcel_crate')).toMatchObject({ kind: 'crate', steps: ['screws', 'lift'], count: 10 });
        expect(unbox_plan('parcel_machine')).toMatchObject({ kind: 'strapped', steps: ['straps', 'seam', 'flaps'], count: 2 });
        expect(unbox_plan('parcel_pallet')).toMatchObject({ kind: 'pallet', steps: ['straps', 'lift'], count: 2 });
        expect(unbox_plan('parcel_tube')).toMatchObject({ kind: 'cap', steps: ['cap'] });
        expect(unbox_plan('parcel_small')).toMatchObject({ kind: 'carton', steps: ['seam', 'flaps'] });
        expect(unbox_plan('whatever').kind).toBe('carton');
    });
});
