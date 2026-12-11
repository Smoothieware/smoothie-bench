import { describe, expect, it } from 'vitest';
import type { Workshop } from '@shared-types/generated';
import { first_steps } from '../workshop/first_steps';

function shop(partial: unknown): Workshop { return partial as Workshop; }
const state = { powered: false, sealed: false };

describe('first_steps', () => {
    it('starts with nothing done', () => {
        expect(first_steps(null).every(step => !step.done)).toBe(true);
        expect(first_steps(shop({ items: {}, orders: [] })).map(step => step.id)).toEqual(['order', 'unbox', 'machine', 'power', 'tidy']);
    });
    it('reads progress from the workshop', () => {
        const done = (id: string, w: Workshop): boolean => first_steps(w).find(step => step.id === id)?.done ?? false;
        const ordered = shop({ orders: [{}], items: { p: { kind: 'parcel', state: { ...state, sealed: true }, location: { surface: {} } } } });
        expect(done('order', ordered)).toBe(true);
        expect(done('unbox', ordered)).toBe(false);
        const running = shop({ orders: [{}], items: { m: { kind: { machine: { machine_id: 'x', board_ids: [] } }, state: { ...state, powered: true }, location: { surface: {} } }, t: { kind: 'tool', state, location: { wall: {} } } } });
        expect(['unbox', 'machine', 'power', 'tidy'].every(id => done(id, running))).toBe(true);
    });
});
