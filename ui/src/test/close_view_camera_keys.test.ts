// External
import { describe, expect, it, vi } from 'vitest';
import { ref } from 'vue';

// Ours
import { use_close_views } from '../workshop/use_close_views';

vi.mock('../workshop/machine_destinations', () => ({ destinations: () => [{ id: 'mill', bench: 0 }] }));
vi.mock('../sound', () => ({ bench_sound: { play: vi.fn() } }));

type Args = Parameters<typeof use_close_views>;

/** A SYNTHETIC close view of one mill with `held` in hand; records what the camera is asked to do. */
function close_view(held: string | null) {
    const navigation = { drag: vi.fn(), pan: vi.fn(), zoom_step: vi.fn(), flush: vi.fn() };
    const mill = { item_id: 'mill', catalogue_id: 'mill', location: 'floor' };
    const store = { workshop: { items: { mill } }, items: [mill], catalogue: [], settings: null } as unknown as Args[0];
    const scene = { navigation, rail: { held }, has_gesture: false, enter_machine: vi.fn(), inspection: { label: null } };
    const actions = { prepare: vi.fn(), selected_id: ref(null), say: vi.fn(), use_tool: vi.fn(), adjust_stock: vi.fn() };
    const views = use_close_views(store, () => scene as unknown as ReturnType<Args[1]>, actions as unknown as Args[2]);
    views.enter_machine('mill');
    return { navigation, views };
}

describe('camera keys in a machine close-up', () => {
    it.each([null, 'section', 'compare', 'trace', 'calipers'])('turn, pan and zoom with %s in hand', held => {
        const { navigation, views } = close_view(held);
        const press = (key: string, shiftKey = false): boolean => views.view_key(new KeyboardEvent('keydown', { key, shiftKey }));
        expect(['j', 'l', 'i', 'k', '+', '-'].map(key => press(key))).toEqual(Array(6).fill(true));
        expect(navigation.drag.mock.calls).toEqual([[-20, 0], [20, 0], [0, -20], [0, 20]]);
        expect(navigation.zoom_step.mock.calls).toEqual([[-100], [100]]);
        press('J', true);
        expect(navigation.pan).toHaveBeenCalledWith(-20, 0);
    });
});
