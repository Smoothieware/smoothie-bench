/**
 * A still picture of the room, shown the instant the workshop opens (the way phones show an app's last screen while
 * it starts): the inline script in `index.html` puts the last saved picture over the page before any module loads, this
 * module adopts it under the page's controls and fades it away once the live room shows every machine in full. The
 * picture is saved again once per visit, when the room has settled at its opening view and the player has not touched
 * anything yet, so it always shows the view the next visit opens on.
 */

// External
import { onBeforeUnmount, onMounted } from 'vue';
import type { Ref } from 'vue';

// Ours
import type { Item } from '@shared-types/generated';
import type { WorkshopScene } from '../three/workshop/WorkshopScene';

/** Where the picture is kept; `index.html` reads the same key and element id. */
export const ROOM_STILL_KEY = 'workshop.room-still';
export const ROOM_STILL_ID = 'room-still';
/** The room must stay complete this long before its picture is taken (late shadows, lamps and cables settle). */
const SETTLE_MS = 1500;
/** The picture leaves after this long even if the room is not complete (a machine whose definition never comes). */
const FALLBACK_MS = 6000;
/** Saved width in pixels: enough for a picture seen for a second, small enough for local storage. */
const STILL_WIDTH = 960;
const FADE_MS = 250;

/** What is saved: the picture and where it was on the screen, read back by `index.html`. */
export interface RoomStill {
    image: string;
    rect: { left: number; top: number; width: number; height: number };
    window: { width: number; height: number };
    saved_at: number;
}

/**
 * True when every machine in the room is drawn from its full model: the moment the live room looks like the picture.
 * A machine still waiting for its definition (drawn as a plain box) or shown rough keeps the room incomplete.
 */
export function is_room_complete(scene: WorkshopScene | null, workshop: unknown, items: readonly Item[]): boolean {
    if (scene === null || workshop === null || scene.synced_workshop !== workshop) return false;
    // The same machines as the definition loader's (a machine without a machine id never gets a model).
    return items.every(item => item.location === 'trash' || typeof item.kind === 'string' || !('machine' in item.kind) || item.kind.machine.machine_id === null || scene.models.is_full(item.item_id));
}

/** Reads the canvas into the saved form; the photo draws and reads in one task, so it is never blank. */
export function room_still_of(scene: WorkshopScene, canvas: HTMLCanvasElement, now: number): RoomStill {
    const box = canvas.getBoundingClientRect();
    return {
        image: scene.photo('image/jpeg', STILL_WIDTH),
        rect: { left: box.left, top: box.top, width: box.width, height: box.height },
        window: { width: window.innerWidth, height: window.innerHeight },
        saved_at: now,
    };
}

/** Removes the picture with a short fade, so the live room appears under it without a jump. */
function fade_out(still: HTMLElement): void {
    still.style.transition = `opacity ${FADE_MS}ms ease-out`;
    still.style.opacity = '0';
    window.setTimeout(() => still.remove(), FADE_MS + 50);
}

/** Options of `use_room_still`. */
export interface RoomStillOptions {
    canvas: Ref<HTMLCanvasElement | null>;
    scene: () => WorkshopScene | null;
    /** Whether the live room shows every machine in full (see `is_room_complete`). */
    is_complete: () => boolean;
}

/**
 * Hands over from the picture to the live room, and saves a new picture once this visit's room has settled untouched.
 * Each frame only reads a few values until both jobs are done, then stops.
 */
export function use_room_still(options: RoomStillOptions): void {
    let still: HTMLElement | null = null;
    let is_touched = false;
    let is_saved = false;
    let complete_since: number | null = null;
    let drawn_when_complete: number | null = null;
    let handle = 0;
    let started = 0;
    const touch = (): void => { is_touched = true; };
    const inputs = ['pointerdown', 'wheel', 'keydown'] as const;

    function save(): void {
        const scene = options.scene();
        const canvas = options.canvas.value;
        if (is_touched || scene === null || canvas === null || !options.is_complete()) return;
        try { globalThis.localStorage?.setItem(ROOM_STILL_KEY, JSON.stringify(room_still_of(scene, canvas, Date.now()))); }
        catch (error) { console.warn('Warning in room_still.ts:save, the room picture was not stored', error); }
    }

    function tick(now: number): void {
        handle = 0;
        const is_complete = options.is_complete();
        // Two room draws since the room became complete: the full models are on the canvas under the picture before it
        // fades (the room skips draws while shaders warm up, so animation frames alone would not prove it).
        const drawn = options.scene()?.gate_counters.drawn ?? 0;
        drawn_when_complete = is_complete ? drawn_when_complete ?? drawn : null;
        const is_drawn_full = drawn_when_complete !== null && drawn - drawn_when_complete >= 2;
        if (still !== null && (is_drawn_full || now - started >= FALLBACK_MS)) { fade_out(still); still = null; }
        if (!is_saved && !is_touched) {
            complete_since = is_complete ? complete_since ?? now : null;
            if (complete_since !== null && now - complete_since >= SETTLE_MS) {
                is_saved = true;
                const idle = (globalThis as { requestIdleCallback?: (job: () => void, options: { timeout: number }) => number }).requestIdleCallback;
                if (idle) idle(save, { timeout: 1000 }); else window.setTimeout(save, 0);
            }
        }
        if (still !== null || (!is_saved && !is_touched)) handle = window.requestAnimationFrame(tick);
    }

    onMounted(() => {
        started = performance.now();
        still = document.getElementById(ROOM_STILL_ID);
        // Under the page's own controls: right after the canvas, which they follow in document order.
        if (still !== null) options.canvas.value?.after(still);
        for (const name of inputs) window.addEventListener(name, touch, { capture: true, passive: true });
        handle = window.requestAnimationFrame(tick);
    });
    onBeforeUnmount(() => {
        if (handle !== 0) window.cancelAnimationFrame(handle);
        for (const name of inputs) window.removeEventListener(name, touch, { capture: true });
        still?.remove();
    });
}
