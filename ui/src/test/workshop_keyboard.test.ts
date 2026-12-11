import { describe, expect, it } from 'vitest';
import { cycle, room_action } from '../workshop/keyboard';

const key = (k: string, extra: Partial<KeyboardEvent> = {}): Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'> => ({ key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...extra });

describe('room_action', () => {
    it('maps the documented keys', () => {
        expect(room_action(key('n'))).toEqual({ kind: 'next_item' });
        expect(room_action(key('R', { shiftKey: true }))).toEqual({ kind: 'rotate', degrees: -15 });
        expect(room_action(key('z', { ctrlKey: true }))).toEqual({ kind: 'undo' });
        expect(room_action(key('Z', { ctrlKey: true, shiftKey: true }))).toEqual({ kind: 'redo' });
        expect(room_action(key('2'))).toEqual({ kind: 'level', level: 'wall' });
        expect(room_action(key('ArrowRight'))).toEqual({ kind: 'bench', step: 1 });
    });
    it('ignores other keys and alt chords', () => {
        expect(room_action(key('q'))).toBeNull();
        expect(room_action(key('n', { altKey: true }))).toBeNull();
        expect(room_action(key('c', { ctrlKey: true }))).toBeNull();
    });
});

describe('cycle', () => {
    it('wraps and starts from the ends', () => {
        expect(cycle(['a', 'b', 'c'], 'c', 1)).toBe('a');
        expect(cycle(['a', 'b', 'c'], 'a', -1)).toBe('c');
        expect(cycle(['a', 'b'], null, 1)).toBe('a');
        expect(cycle(['a', 'b'], null, -1)).toBe('b');
        expect(cycle([], null, 1)).toBeNull();
    });
});
