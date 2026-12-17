// Ours
import type { Location } from '@shared-types/generated';

/** Arrow step on a bench top or in a drawer, and the fine step with Shift. */
const STEP_MM = 10;
const FINE_MM = 1;

/** Where one arrow press takes an item from `from`, or null when the key is no arrow or the place cannot be nudged. */
export function nudged(from: Location, key: string, is_fine: boolean): Location | null {
    const dx = key === 'ArrowLeft' ? -1 : key === 'ArrowRight' ? 1 : 0;
    const dy = key === 'ArrowDown' ? -1 : key === 'ArrowUp' ? 1 : 0;
    if ((dx === 0 && dy === 0) || typeof from === 'string') return null;
    const step = is_fine && !('drawer' in from) ? FINE_MM : STEP_MM;
    if ('surface' in from) return { surface: { ...from.surface, x_mm: from.surface.x_mm + dx * step, y_mm: from.surface.y_mm + dy * step, stacked_on: null } };
    if ('drawer' in from) return { drawer: { ...from.drawer, x_mm: from.drawer.x_mm + dx * step, y_mm: from.drawer.y_mm + dy * step } };
    // Pegboard rows count downwards, and the smallest step is one hole.
    if ('wall' in from) return { wall: { ...from.wall, column: Math.max(0, from.wall.column + dx), row: Math.max(0, from.wall.row - dy) } };
    return null;
}

/** Whether keyboard move mode can start on an item at this place. */
export function can_nudge(from: Location): boolean {
    return nudged(from, 'ArrowRight', false) !== null;
}
