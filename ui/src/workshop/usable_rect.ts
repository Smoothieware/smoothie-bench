/** A rectangle in CSS pixels, in client coordinates. */
export interface Rect {
    left: number;
    top: number;
    right: number;
    bottom: number;
}

/** Space kept between a floating thing and the edge of its usable area. */
export const INSET_PX = 8;

/** What takes room away from a host: the visible viewport and what sits over the host's right side (a dock). */
export interface UsableFacts {
    /** The host's client bounds (the canvas, a laptop window, a dock child). */
    host: Rect;
    /** The visible browser viewport, which can be smaller than the host when the page is zoomed or scrolled. */
    viewport: Rect;
    /** Rectangles drawn over the host that floating things must stay out of (the control dock, a taskbar). */
    occluders: readonly Rect[];
}

/** The part of the host that is both visible and not covered, inset once. Never has negative size. */
export function usable_rect(facts: UsableFacts): Rect {
    let left = Math.max(facts.host.left, facts.viewport.left);
    let top = Math.max(facts.host.top, facts.viewport.top);
    let right = Math.min(facts.host.right, facts.viewport.right);
    let bottom = Math.min(facts.host.bottom, facts.viewport.bottom);
    for (const cover of facts.occluders) {
        const overlaps = cover.right > left && cover.left < right && cover.bottom > top && cover.top < bottom;
        if (!overlaps) continue;
        // A cover on the right half trims the right edge; one on the left half trims the left; a bar on top or bottom trims that edge.
        const is_tall = cover.bottom - cover.top >= (bottom - top) * 0.6;
        if (is_tall) { if ((cover.left + cover.right) / 2 > (left + right) / 2) right = Math.min(right, cover.left); else left = Math.max(left, cover.right); }
        else if ((cover.top + cover.bottom) / 2 > (top + bottom) / 2) bottom = Math.min(bottom, cover.top);
        else top = Math.max(top, cover.bottom);
    }
    left += INSET_PX; top += INSET_PX; right -= INSET_PX; bottom -= INSET_PX;
    return { left, top, right: Math.max(left, right), bottom: Math.max(top, bottom) };
}

/** The shift that brings a span of `size` starting at `start` inside `min..max`; a span too big for the room keeps its start edge visible. */
export function shift_into(start: number, size: number, min: number, max: number): number {
    if (start < min) return min - start;
    const over = start + size - max;
    return over > 0 ? -Math.min(over, start - min) : 0;
}
