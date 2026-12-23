// External
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { defineComponent, h, ref } from 'vue';
import { mount } from '@vue/test-utils';

// Ours
import type { Item } from '@shared-types/generated';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';
import { ROOM_STILL_ID, ROOM_STILL_KEY, is_room_complete, use_room_still } from '../workshop/room_still';

/** The inline script of `index.html`, run as the browser runs it before any module. */
function run_index_script(): void {
    const html = readFileSync(resolve(__dirname, '../../index.html'), 'utf8');
    const code = /<script>([\s\S]*?)<\/script>/.exec(html)?.[1];
    expect(code).toBeDefined();
    new Function(code!)();
}

/** A saved picture taken `age_ms` ago at this window's size. */
function save_still(age_ms: number, width = window.innerWidth): void {
    localStorage.setItem(ROOM_STILL_KEY, JSON.stringify({
        image: 'data:image/jpeg;base64,AAAA', rect: { left: 0, top: 0, width: 800, height: 600 },
        window: { width, height: window.innerHeight }, saved_at: Date.now() - age_ms,
    }));
}

const machine = (item_id: string, location: Item['location'] = { floor: { x_mm: 0, y_mm: 0, rotation_deg: 0 } } as unknown as Item['location']) =>
    ({ item_id, location, kind: { machine: { machine_id: `m_${item_id}` } } }) as unknown as Item;

describe('room still: shown before the page loads', () => {
    beforeEach(() => { localStorage.clear(); document.getElementById(ROOM_STILL_ID)?.remove(); window.history.pushState({}, '', '/workshop'); });

    it('shows a fresh picture of the same window size on the workshop', () => {
        save_still(60_000);
        run_index_script();
        const image = document.getElementById(ROOM_STILL_ID) as HTMLImageElement | null;
        expect(image?.src).toContain('data:image/jpeg');
        expect(image?.style.pointerEvents).toBe('none');
        expect(image?.style.width).toBe('800px');
    });

    it('takes itself away after ten seconds when no page took it over', () => {
        vi.useFakeTimers();
        save_still(60_000);
        run_index_script();
        vi.advanceTimersByTime(10_001);
        expect(document.getElementById(ROOM_STILL_ID)).toBeNull();
        vi.useRealTimers();
    });

    it('shows nothing on another page, at another window size, at another time of day or after a week', () => {
        save_still(60_000);
        window.history.pushState({}, '', '/workshop/other');
        run_index_script();
        window.history.pushState({}, '', '/workshop');
        save_still(60_000, window.innerWidth + 10);
        run_index_script();
        save_still(3 * 3_600_000);
        run_index_script();
        save_still(8 * 86_400_000);
        run_index_script();
        expect(document.getElementById(ROOM_STILL_ID)).toBeNull();
        save_still(86_400_000 + 60_000); // yesterday at the same hour: same daylight
        run_index_script();
        expect(document.getElementById(ROOM_STILL_ID)).not.toBeNull();
    });
});

describe('room still: handing over to the live room', () => {
    let complete = false;
    const workshop = {};
    let draws = 0; // One room draw per animation frame, as a live room does
    const scene = { synced_workshop: workshop, models: { is_full: (id: string) => id !== 'rough' }, photo: vi.fn(() => 'data:image/jpeg;base64,BBBB'), get gate_counters() { return { drawn: ++draws }; } } as unknown as WorkshopScene;

    beforeEach(() => {
        vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'requestAnimationFrame', 'cancelAnimationFrame', 'performance'] });
        localStorage.clear();
        complete = false;
        const image = document.createElement('img');
        image.id = ROOM_STILL_ID;
        document.body.appendChild(image);
    });
    afterEach(() => { vi.useRealTimers(); document.body.innerHTML = ''; });

    /** Mounts a page holding a canvas and the hand-over. */
    function mount_page() {
        const canvas = ref<HTMLCanvasElement | null>(null);
        return mount(defineComponent({
            setup() {
                use_room_still({ canvas, scene: () => scene, is_complete: () => complete });
                return () => h('main', [h('canvas', { ref: canvas }), h('nav')]);
            },
        }), { attachTo: document.body });
    }

    it('is complete only when the room was built from this state and every machine is full', () => {
        expect(is_room_complete(scene, workshop, [machine('a'), machine('rough', 'trash')])).toBe(true);
        expect(is_room_complete(scene, workshop, [machine('a'), machine('rough')])).toBe(false);
        expect(is_room_complete(scene, {}, [machine('a')])).toBe(false);
        expect(is_room_complete(null, workshop, [])).toBe(false);
        const unnamed = { item_id: 'rough', location: machine('x').location, kind: { machine: { machine_id: null } } } as unknown as Item;
        expect(is_room_complete(scene, workshop, [machine('a'), unnamed])).toBe(true); // never gets a model: does not hold the room up
    });

    it('slides the picture under the controls, fades it once the room is complete, then saves a new one', () => {
        const page = mount_page();
        const image = document.getElementById(ROOM_STILL_ID)!;
        expect(image.previousElementSibling?.tagName).toBe('CANVAS');
        vi.advanceTimersByTime(500);
        expect(image.isConnected).toBe(true);
        complete = true;
        vi.advanceTimersByTime(400);
        expect(image.isConnected).toBe(false);
        expect(localStorage.getItem(ROOM_STILL_KEY)).toBeNull();
        vi.advanceTimersByTime(1500);
        expect(JSON.parse(localStorage.getItem(ROOM_STILL_KEY)!).image).toContain('BBBB');
        expect(scene.photo).toHaveBeenCalledWith('image/jpeg', 960);
        page.unmount();
    });

    it('never saves a view the player has touched, and lets the picture go after six seconds anyway', () => {
        const page = mount_page();
        window.dispatchEvent(new Event('pointerdown'));
        vi.advanceTimersByTime(6400);
        expect(document.getElementById(ROOM_STILL_ID)).toBeNull();
        complete = true;
        vi.advanceTimersByTime(3000);
        expect(localStorage.getItem(ROOM_STILL_KEY)).toBeNull();
        page.unmount();
    });
});
