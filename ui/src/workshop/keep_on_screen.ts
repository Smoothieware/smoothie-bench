// External
import { onMounted, onUpdated, ref } from 'vue';

/** Space kept between a floating panel and the window edge. */
const MARGIN_PX = 8;

/** The shift that brings a span from `start` of length `size` inside `0..limit`. */
export function shift_inside(start: number, size: number, limit: number): number {
    if (start < MARGIN_PX) return MARGIN_PX - start;
    const over = start + size - (limit - MARGIN_PX);
    return over > 0 ? -Math.min(over, start - MARGIN_PX) : 0;
}

/** Nudges a floating panel so that all of it can be reached, wherever it was asked to open. */
export function keep_on_screen<T extends HTMLElement>() {
    const element = ref<T | null>(null);
    /** Measures without the earlier shift and applies the new one. */
    function place(): void {
        const node = element.value;
        if (node === null) return;
        node.style.translate = '';
        const box = node.getBoundingClientRect();
        const dx = shift_inside(box.left, box.width, window.innerWidth);
        const dy = shift_inside(box.top, box.height, window.innerHeight);
        if (dx !== 0 || dy !== 0) node.style.translate = `${dx}px ${dy}px`;
    }
    onMounted(place);
    onUpdated(place);
    return element;
}
