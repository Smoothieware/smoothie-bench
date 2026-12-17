// Ours
import { shift_into, usable_rect } from './usable_rect';
import type { Rect } from './usable_rect';

/** Where one floating box goes: its top-left corner in the host's own coordinates, in CSS pixels. */
export interface PlacedBox {
    left: number;
    top: number;
    /** True when the box had to be moved to stay inside the usable area. */
    is_shifted: boolean;
}

/** What the placement reads: the host's client box, what covers it and the visible viewport, all in client coordinates. */
export interface PlaceFacts {
    host: Rect;
    viewport: Rect;
    occluders: readonly Rect[];
}

/**
 * Centres a box of `width` x `height` on `anchor_x` (host coordinates) and puts it above `anchor_y`, or below it when
 * there is no room above, then moves it inside the usable area. Pure: the caller measures once per frame and passes numbers.
 */
export function place_box(facts: PlaceFacts, anchor: { x: number; y: number }, size: { width: number; height: number }, gap = 14): PlacedBox {
    const area = usable_rect(facts);
    const local = { left: area.left - facts.host.left, right: area.right - facts.host.left, top: area.top - facts.host.top, bottom: area.bottom - facts.host.top };
    const want_left = anchor.x - size.width / 2;
    const above = anchor.y - gap - size.height;
    const want_top = above >= local.top ? above : anchor.y + gap;
    const dx = shift_into(want_left, size.width, local.left, local.right);
    const dy = shift_into(want_top, size.height, local.top, local.bottom);
    return { left: want_left + dx, top: want_top + dy, is_shifted: dx !== 0 || dy !== 0 };
}
