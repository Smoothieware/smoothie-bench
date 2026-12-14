import { beforeEach, describe, expect, it } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';

import { CONTROL_SCREENS } from '../workshop/control_screen';
import { use_control_screen_store } from '../stores/control_screen';

describe('control screen store', () => {
    beforeEach(() => setActivePinia(createPinia()));
    const [small, large] = [CONTROL_SCREENS[CONTROL_SCREENS.length - 1]!, CONTROL_SCREENS[0]!];

    it('remembers the screen each machine last used', () => {
        const store = use_control_screen_store();
        store.open(small, 'a');
        store.open(large, 'b');
        expect(store.screen_for('a', large)).toEqual(small);
        expect(store.screen_for('b', small)).toEqual(large);
        expect(store.screen_for('c', small)).toEqual(small);
    });
    it('reopens the dock that was last closed', () => {
        const store = use_control_screen_store();
        expect(store.reopen()).toBe(false);
        store.open(large, 'a');
        store.close();
        expect(store.is_open).toBe(false);
        expect(store.reopen()).toBe(true);
        expect(store.machine_id).toBe('a');
        expect(store.screen).toEqual(large);
    });
});
