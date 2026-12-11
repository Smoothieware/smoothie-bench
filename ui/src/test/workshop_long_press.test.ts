import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { watch_long_press } from '../three/workshop/long_press';

function pointer(type: string, pointer_type: string, x = 0): Event {
    return Object.assign(new Event(type, { bubbles: true }), { pointerType: pointer_type, clientX: x, clientY: 0 });
}

describe('long press', () => {
    beforeEach(() => { vi.useFakeTimers(); });
    afterEach(() => { vi.useRealTimers(); });
    it('fires for a resting finger, not for a mouse, a swipe or a tap', () => {
        const element = document.body.appendChild(document.createElement('div'));
        const fire = vi.fn();
        const stop = watch_long_press(element, fire);
        element.dispatchEvent(pointer('pointerdown', 'mouse'));
        vi.advanceTimersByTime(600);
        element.dispatchEvent(pointer('pointerdown', 'touch'));
        element.dispatchEvent(pointer('pointermove', 'touch', 40));
        vi.advanceTimersByTime(600);
        element.dispatchEvent(pointer('pointerdown', 'touch'));
        element.dispatchEvent(pointer('pointerup', 'touch'));
        vi.advanceTimersByTime(600);
        expect(fire).not.toHaveBeenCalled();
        element.dispatchEvent(pointer('pointerdown', 'touch'));
        vi.advanceTimersByTime(600);
        expect(fire).toHaveBeenCalledTimes(1);
        stop();
        element.remove();
    });
});
