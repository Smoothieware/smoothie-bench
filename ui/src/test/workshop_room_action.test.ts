// External
import { describe, expect, it } from 'vitest';

// Ours
import { describe_room_action } from '../workshop/item_actions';
import type { Item } from '@shared-types/generated';

const item = (over: Record<string, unknown>): Item => ({ item_id: 'i1', name: 'Mill', catalogue_id: 'mill', kind: { machine: { machine_id: 'm' } }, location: 'trash', state: { powered: false } , ...over }) as unknown as Item;

describe('describe_room_action', () => {
    it('names the switch by its state and gives one target key', () => {
        const off = describe_room_action({ item: item({}), is_core: false, part: { kind: 'rocker', words: '' }, is_stage: false, blocked_reason: null });
        expect(off.phrase).toBe('Switch Mill on');
        expect(off.cursor).toBe('pointer');
        expect(off.target_key).toBe('i1:power');
    });
    it('steps up on the core and only selects on the frame', () => {
        expect(describe_room_action({ item: item({}), is_core: true, part: null, is_stage: false, blocked_reason: null }).kind).toBe('enter_machine');
        expect(describe_room_action({ item: item({}), is_core: false, part: null, is_stage: false, blocked_reason: null }).kind).toBe('select');
    });
    it('blocks with a reason, shows the blocked cursor and cannot be enabled', () => {
        const d = describe_room_action({ item: item({ kind: 'parcel', name: 'Box' }), is_core: false, part: null, is_stage: false, blocked_reason: 'A prompt is open' });
        expect(d.is_enabled).toBe(false);
        expect(d.cursor).toBe('not-allowed');
        expect(d.blocked_reason).toBe('A prompt is open');
    });
    it('describes empty space as nothing to do', () => {
        const d = describe_room_action({ item: undefined, is_core: false, part: null, is_stage: false, blocked_reason: null });
        expect(d.kind).toBe('none');
        expect(d.accessible_name).toBe('Empty space');
    });
    it('a stale hover key differs from the key under the pointer at release', () => {
        const a = describe_room_action({ item: item({}), is_core: true, part: null, is_stage: false, blocked_reason: null });
        const b = describe_room_action({ item: item({ item_id: 'i2' }), is_core: true, part: null, is_stage: false, blocked_reason: null });
        expect(a.target_key).not.toBe(b.target_key);
    });
});
