// External
import { describe, expect, it } from 'vitest';

// Ours
import { KEY_HELP, room_action } from '../workshop/keyboard';

const press = (key: string, extra: Partial<Pick<KeyboardEvent, 'ctrlKey' | 'shiftKey'>> = {}) => room_action({ key, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...extra });

describe('the help card matches the enabled bindings', () => {
    it('lists every single-key binding the room resolves', () => {
        const listed = KEY_HELP.map(([keys]) => keys).join(' | ');
        for (const key of ['n', 'p', 'r', 'g', 'h', 'm', 'i', 's', 't', '?']) {
            expect(press(key), `key ${key} resolves`).not.toBeNull();
            expect(listed.toLowerCase(), `key ${key} is documented`).toContain(key === '?' ? '?' : key);
        }
        expect(press('z', { ctrlKey: true })).not.toBeNull();
        expect(press('Delete')).not.toBeNull();
        expect(listed).toContain('Delete');
    });
    it('does not document a plain letter the room ignores', () => {
        for (const [keys] of KEY_HELP) {
            if (/^[A-Za-z?]$/.test(keys) && keys !== 'C') expect(press(keys), `documented key ${keys} is live`).not.toBeNull();
        }
    });
});
