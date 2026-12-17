// External
import 'fake-indexeddb/auto';
import { mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import { defineComponent, ref } from 'vue';

// Ours
import { DexieWorkshopDesktops } from '../persistence/workshop_desktop';
import type { WorkshopDesktops } from '../persistence/workshop_desktop';
import { scaled_position } from '../workshop/desktop_restore';
import { use_desktop_session } from '../workshop/use_desktop_session';
import type { DesktopSession } from '../workshop/use_desktop_session';

const ALL = ['control', 'notes', 'browser', 'simulation'];
let serial = 0;

/** A laptop screen of a given size, without its windows drawn. */
function laptop(storage: WorkshopDesktops, laptop_id: string, size = { width: 1200, height: 800 }, apps = ref(ALL)) {
    let session: DesktopSession | null = null;
    const wrapper = mount(defineComponent({ setup() {
        session = use_desktop_session({ laptop_id, allowed: () => new Set(apps.value), measure: () => ({ ...size, icons_right: 130 }), storage });
        return () => null;
    } }));
    const ready = session as unknown as DesktopSession;
    ready.resized();
    return { wrapper, session: ready };
}
const ids = (session: DesktopSession): string[] => session.state.value.windows.map(entry => entry.id);
/** Storage answers in order, so once it has answered this question it has answered the earlier ones, on a busy machine too. */
async function settled(storage: WorkshopDesktops): Promise<void> {
    for (let turn = 0; turn < 2; turn++) {
        await storage.load('nobody', 'nothing');
        await new Promise(resolve => { setTimeout(resolve, 20); });
    }
}

describe('the desktop of a laptop', () => {
    it('scales a position by its share of the free travel', () => {
        expect(scaled_position(350, 700, 300)).toBe(150);
        expect(scaled_position(350, 0, 300)).toBe(0);
        expect(scaled_position(900, 700, 300)).toBe(300);
    });

    it('comes back after a reload with places, order and states, for that laptop only', async () => {
        const storage = new DexieWorkshopDesktops(`session-${++serial}`);
        const first = laptop(storage, 'l1');
        await settled(storage);
        for (const id of ['control', 'notes', 'browser']) first.session.open(id);
        first.session.minimise('browser');
        first.session.maximise('notes');
        first.session.focus('control');
        const before = JSON.parse(JSON.stringify(first.session.state.value.windows.map(({ id, rect, is_minimised, is_maximised }) => ({ id, rect, is_minimised, is_maximised }))));
        first.wrapper.unmount();
        await settled(storage);
        const again = laptop(storage, 'l1');
        await vi.waitFor(() => expect(ids(again.session)).toEqual(['control', 'notes', 'browser']), 10_000);
        expect(again.session.state.value.windows.map(({ id, rect, is_minimised, is_maximised }) => ({ id, rect, is_minimised, is_maximised }))).toEqual(before);
        expect(again.session.state.value.focused).toBe('control');
        const other = laptop(storage, 'l2');
        await settled(storage);
        expect(ids(other.session)).toEqual([]);
    });

    it('fits a smaller screen without forgetting the larger layout', async () => {
        const storage = new DexieWorkshopDesktops(`session-${++serial}`);
        const size = { width: 1200, height: 800 };
        const { session } = laptop(storage, 'l1', size);
        await settled(storage);
        session.open('control');
        const wide = { ...session.state.value.windows[0]?.rect };
        Object.assign(size, { width: 500, height: 400 });
        session.resized();
        const rect = session.state.value.windows[0]?.rect;
        expect(rect && rect.x >= 0 && rect.x + rect.width <= 500).toBe(true);
        Object.assign(size, { width: 1200, height: 800 });
        session.resized();
        expect(session.state.value.windows[0]?.rect).toEqual(wide);
    });

    it('leaves out an app that is hidden now and shows it again later', async () => {
        const storage = new DexieWorkshopDesktops(`session-${++serial}`);
        const apps = ref(ALL);
        const { session } = laptop(storage, 'l1', undefined, apps);
        await settled(storage);
        session.open('simulation');
        apps.value = ALL.filter(id => id !== 'simulation');
        expect(ids(session)).toEqual([]);
        apps.value = ALL;
        expect(ids(session)).toEqual(['simulation']);
    });

    it('puts windows that arrive late behind what the player opened, and none after Show desktop', async () => {
        const storage = new DexieWorkshopDesktops(`session-${++serial}`);
        const first = laptop(storage, 'l1');
        await settled(storage);
        first.session.open('notes');
        first.wrapper.unmount();
        await settled(storage);
        const late = laptop(storage, 'l1');
        late.session.open('control');
        await vi.waitFor(() => expect(ids(late.session)).toContain('notes'), 10_000);
        expect(late.session.state.value.focused).toBe('control');
        late.wrapper.unmount();
        await settled(storage);
        const cleared = laptop(storage, 'l1');
        cleared.session.show_desktop();
        await settled(storage);
        expect(ids(cleared.session)).toEqual([]);
    });

    it('works without browser storage', async () => {
        const broken = { load: async () => null, save: async () => false, prune: async () => undefined, load_recents: async () => [], save_recents: async () => false };
        const { session } = laptop(broken, 'l1');
        await settled(broken);
        session.open('control');
        expect(ids(session)).toEqual(['control']);
    });

    it('forgets laptops that left the workshop', async () => {
        const storage = new DexieWorkshopDesktops(`session-${++serial}`);
        const row = { schema: 1 as const, workshop_id: 'w', width: 10, height: 10, windows: [], focused_app_id: null };
        await storage.save({ ...row, laptop_id: 'l1' });
        await storage.save({ ...row, laptop_id: 'l2' });
        await storage.prune('w', ['l2']);
        expect([await storage.load('w', 'l1'), (await storage.load('w', 'l2'))?.laptop_id]).toEqual([null, 'l2']);
    });
});
