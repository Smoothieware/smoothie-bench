// External
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// Ours
import { listen_in_room, MachineGesture } from '../three/workshop/room_pointer';
import type { RoomPointerBinding } from '../three/workshop/room_pointer';

interface Calls { down: number; move: number; up: number; cancel: number; pan: Array<[number, number]>; long: number; context: number; leave: number }

function press(init: PointerEventInit & { type: string }): PointerEvent {
    const { type, ...rest } = init;
    return new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 1, pointerType: 'mouse', ...rest });
}

describe('the room pointer binding', () => {
    let canvas: HTMLCanvasElement;
    let calls: Calls;
    let binding: RoomPointerBinding;
    let receiver: Element | null;

    beforeEach(() => {
        canvas = document.createElement('canvas');
        document.body.append(canvas);
        receiver = canvas;
        calls = { down: 0, move: 0, up: 0, cancel: 0, pan: [], long: 0, context: 0, leave: 0 };
        binding = listen_in_room(canvas, {
            pan: (x, y) => calls.pan.push([x, y]), down: () => { calls.down++; }, move: () => { calls.move++; }, up: () => { calls.up++; },
            hover: () => undefined, wheel: () => undefined, cancel: () => { calls.cancel++; }, leave: () => { calls.leave++; },
            context: () => { calls.context++; }, double: () => undefined, long_press: () => { calls.long++; },
        }, { receiver_at: () => receiver });
    });
    afterEach(() => { binding.dispose(); canvas.remove(); vi.useRealTimers(); });

    const down = (extra: PointerEventInit = {}): void => { canvas.dispatchEvent(press({ type: 'pointerdown', button: 0, buttons: 1, clientX: 10, clientY: 10, ...extra })); };
    const move = (x: number, y: number, extra: PointerEventInit = {}): void => { window.dispatchEvent(press({ type: 'pointermove', buttons: 1, clientX: x, clientY: y, ...extra })); };
    const up = (extra: PointerEventInit = {}): void => { window.dispatchEvent(press({ type: 'pointerup', button: 0, buttons: 0, clientX: 10, clientY: 10, ...extra })); };

    it('goes idle, pressed, dragging and back to idle', () => {
        expect(binding.phase).toBe('idle');
        down();
        expect(binding.phase).toBe('pressed');
        move(13, 14);
        expect(binding.phase).toBe('pressed'); // 3 and 4 make exactly 5: still a press
        move(14, 14);
        expect(binding.phase).toBe('dragging');
        move(10, 10);
        expect(binding.phase).toBe('dragging'); // back at the start, a drag never becomes a click again
        up();
        expect(binding.phase).toBe('idle');
        expect(calls).toMatchObject({ down: 1, up: 1, cancel: 0 });
    });

    it('does not commit a release over something else, and a fresh click then works', () => {
        down();
        move(200, 40);
        receiver = document.createElement('iframe');
        up({ clientX: 200, clientY: 40 });
        expect(calls).toMatchObject({ up: 0, cancel: 1 });
        expect(binding.phase).toBe('idle');
        receiver = canvas;
        down();
        up();
        expect(calls).toMatchObject({ down: 2, up: 1, cancel: 1 });
    });

    it('treats a release outside the window as a cancellation', () => {
        down();
        receiver = null;
        up({ clientX: -50, clientY: -50 });
        expect(calls).toMatchObject({ up: 0, cancel: 1 });
    });

    it('ignores a second pointer and a release by another pointer or button', () => {
        down();
        down({ pointerId: 2 });
        up({ pointerId: 2 });
        up({ button: 2 });
        expect(calls).toMatchObject({ down: 1, up: 0, cancel: 0 });
        expect(binding.owner).toEqual({ pointer_id: 1, button: 0 });
        up();
        expect(calls.up).toBe(1);
    });

    it('cancels when the mouse reports the original button already up', () => {
        down();
        move(20, 20, { buttons: 0 });
        expect(calls.cancel).toBe(1);
        expect(binding.phase).toBe('idle');
        move(30, 30, { buttons: 1 });
        expect(calls.move).toBe(0);
    });

    it('keeps the gesture when a second button is chorded with the first', () => {
        down();
        move(20, 20, { buttons: 3 });
        expect(calls.cancel).toBe(0);
        expect(calls.move).toBe(1);
    });

    it('ends a middle pan only with the middle button and never forwards it as a click', () => {
        canvas.dispatchEvent(press({ type: 'pointerdown', button: 1, buttons: 4, clientX: 50, clientY: 50 }));
        window.dispatchEvent(press({ type: 'pointermove', buttons: 4, clientX: 60, clientY: 55 }));
        up({ button: 0 });
        expect(binding.phase).not.toBe('idle');
        window.dispatchEvent(press({ type: 'pointerup', button: 1, buttons: 0, clientX: 60, clientY: 55 }));
        expect(binding.phase).toBe('idle');
        expect(calls.pan).toEqual([[10, 5]]);
        expect(calls).toMatchObject({ up: 0, down: 0 });
    });

    it('a blur, a pointercancel and a lost capture each end the gesture in idle', () => {
        for (const how of ['blur', 'pointercancel', 'lostpointercapture'] as const) {
            down();
            expect(binding.phase).toBe('pressed');
            if (how === 'blur') window.dispatchEvent(new Event('blur'));
            else if (how === 'pointercancel') window.dispatchEvent(press({ type: 'pointercancel' }));
            else canvas.dispatchEvent(press({ type: 'lostpointercapture' }));
            expect(binding.phase).toBe('idle');
            up(); // a late release produces nothing
        }
        expect(calls).toMatchObject({ down: 3, up: 0, cancel: 3 });
    });

    it('answers a requested cancel once and then says there was nothing', () => {
        expect(binding.cancel()).toBe(false);
        expect(calls.cancel).toBe(0);
        down();
        expect(binding.cancel()).toBe(true);
        expect(binding.cancel()).toBe(false);
        expect(calls.cancel).toBe(1);
    });

    it('a hidden tab and a page hide release a held press', () => {
        down();
        window.dispatchEvent(new Event('pagehide'));
        expect(binding.phase).toBe('idle');
        expect(calls.cancel).toBe(1);
    });

    it('does not install an Escape listener of its own', () => {
        down();
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
        expect(binding.phase).toBe('pressed');
        expect(calls.cancel).toBe(0);
    });

    it('swallows the context menu of a second button during a gesture', () => {
        down();
        const menu = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
        canvas.dispatchEvent(menu);
        expect(menu.defaultPrevented).toBe(true);
        expect(calls.context).toBe(0);
        up();
        canvas.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
        expect(calls.context).toBe(1);
    });

    it('a long press that fired owns its release', () => {
        vi.useFakeTimers();
        down({ pointerType: 'touch' });
        vi.advanceTimersByTime(600);
        expect(calls.long).toBe(1);
        up({ pointerType: 'touch' });
        expect(calls.up).toBe(0);
        expect(binding.phase).toBe('idle');
    });

    it('a long press that did nothing (a finger holding a screw in a parcel view) leaves the release to the gesture', () => {
        binding.dispose();
        binding = listen_in_room(canvas, {
            pan: () => undefined, down: () => { calls.down++; }, move: () => undefined, up: () => { calls.up++; }, hover: () => undefined, wheel: () => undefined,
            cancel: () => { calls.cancel++; }, leave: () => undefined, context: () => undefined, double: () => undefined, long_press: () => { calls.long++; return false; },
        }, { receiver_at: () => receiver });
        vi.useFakeTimers();
        down({ pointerType: 'touch' });
        vi.advanceTimersByTime(900);
        expect(calls.long).toBe(1);
        up({ pointerType: 'touch' });
        expect(calls.up).toBe(1);
        expect(binding.phase).toBe('idle');
    });

    it('movement beyond the slop first means the long press never fires', () => {
        vi.useFakeTimers();
        down({ pointerType: 'touch' });
        move(40, 40, { pointerType: 'touch' });
        vi.advanceTimersByTime(600);
        expect(calls.long).toBe(0);
        up({ pointerType: 'touch', clientX: 40, clientY: 40 });
        expect(calls.up).toBe(1);
    });

    it('releases ownership and capture across 100 interruptions without a stale move or release', () => {
        const captured = new Set<number>();
        canvas.setPointerCapture = id => { captured.add(id); };
        canvas.hasPointerCapture = id => captured.has(id);
        canvas.releasePointerCapture = id => {
            captured.delete(id);
            canvas.dispatchEvent(press({ type: 'lostpointercapture', pointerId: id }));
        };
        for (let index = 0; index < 100; index++) {
            down();
            move(31, 33);
            expect(binding.phase).toBe('dragging');
            expect(captured.size).toBe(1);
            switch (index % 5) {
                case 0: window.dispatchEvent(new Event('blur')); break;
                case 1: window.dispatchEvent(press({ type: 'pointercancel' })); break;
                case 2: canvas.dispatchEvent(press({ type: 'lostpointercapture' })); break;
                case 3: binding.release_all(); break;
                default: receiver = null; up(); receiver = canvas;
            }
            move(90, 90);
            up();
            expect(binding.owner).toBeNull();
            expect(captured.size).toBe(0);
        }
        expect(calls.cancel).toBe(100);
        expect(calls.move).toBe(100);
        expect(calls.up).toBe(0);
    });

    it('removes every listener when disposed', () => {
        binding.dispose();
        down();
        expect(calls.down).toBe(0);
    });
});

it('keeps a small click but consumes a room orbit even when it returns to the press point', () => {
    const gesture = new MachineGesture();
    const click = vi.fn(), orbit = vi.fn();
    const down = press({ type: 'pointerdown', clientX: 10 });
    gesture.begin(down, null);
    gesture.move(press({ type: 'pointermove', clientX: 12 }), orbit);
    gesture.finish(press({ type: 'pointerup', clientX: 12 }), click);
    expect(orbit).not.toHaveBeenCalled();
    gesture.begin(down, null);
    gesture.move(press({ type: 'pointermove', clientX: 28 }), orbit);
    gesture.move(press({ type: 'pointermove', clientX: 10 }), orbit);
    gesture.finish(press({ type: 'pointerup', clientX: 10 }), click);
    expect(orbit).toHaveBeenCalledTimes(2);
    expect(click).toHaveBeenCalledTimes(1);
});
