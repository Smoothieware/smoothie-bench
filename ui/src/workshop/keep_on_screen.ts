// External
import { onMounted, onUpdated, ref } from 'vue';

// Ours
import { usable_rect } from './usable_rect';
import type { Rect } from './usable_rect';

/** Space kept between a floating panel and the window edge. */
const MARGIN_PX = 8;

/** The shift that brings a span from `start` of length `size` inside `0..limit`. */
export function shift_inside(start: number, size: number, limit: number): number {
    if (start < MARGIN_PX) return MARGIN_PX - start;
    const over = start + size - (limit - MARGIN_PX);
    return over > 0 ? -Math.min(over, start - MARGIN_PX) : 0;
}

/** Nudges a floating panel so that all of it can be reached, wherever it was asked to open. */
/** `occluders` returns what covers the page right now (the control dock); it is read at each placement. */
export function keep_on_screen<T extends HTMLElement>(occluders: () => readonly Rect[] = () => []) {
    const element = ref<T | null>(null);
    /** Measures without the earlier shift and applies the new one. */
    function place(): void {
        const node = element.value;
        if (node === null) return;
        node.style.translate = '';
        const box = node.getBoundingClientRect();
        const area = usable_rect({ host: { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight }, viewport: { left: 0, top: 0, right: window.innerWidth, bottom: window.innerHeight }, occluders: occluders() });
        const dx = shift_inside(box.left - (area.left - MARGIN_PX), box.width, area.right - area.left + 2 * MARGIN_PX);
        const dy = shift_inside(box.top - (area.top - MARGIN_PX), box.height, area.bottom - area.top + 2 * MARGIN_PX);
        if (dx !== 0 || dy !== 0) node.style.translate = `${dx}px ${dy}px`;
    }
    onMounted(place);
    onUpdated(place);
    return element;
}

/** The control dock's box while it is open, so floating panels stay out from under it. */
export function dock_occluders(): readonly Rect[] {
    const box = document.querySelector('[data-testid="control-dock"]')?.getBoundingClientRect();
    return box === undefined || box.width === 0 ? [] : [{ left: box.left, top: box.top, right: box.right, bottom: box.bottom }];
}
