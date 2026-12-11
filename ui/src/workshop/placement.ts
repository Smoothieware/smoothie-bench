// Ours
import type { Item, WorkshopCommand } from '@shared-types/generated';

/** One adjustment of stock on a work area: a shift in the part frame, or a quarter turn about Z. */
export type PlacementStep = { kind: 'shift'; x_mm: number; y_mm: number } | { kind: 'turn'; deg: number } | { kind: 'by'; x_mm: number; y_mm: number; deg: number };

/**
 * The step a key means while a stock's placement buttons have the focus: arrows shift 1 mm (Shift 0.1, Ctrl 10),
 * R turns 15 degrees (Shift 1). Other keys mean nothing here.
 */
export function step_of_key(event: Pick<KeyboardEvent, 'key' | 'shiftKey' | 'ctrlKey'>): PlacementStep | null {
    const size = event.ctrlKey ? 10 : event.shiftKey ? 0.1 : 1;
    if (event.key === 'ArrowLeft') return { kind: 'shift', x_mm: -size, y_mm: 0 };
    if (event.key === 'ArrowRight') return { kind: 'shift', x_mm: size, y_mm: 0 };
    if (event.key === 'ArrowDown') return { kind: 'shift', x_mm: 0, y_mm: -size };
    if (event.key === 'ArrowUp') return { kind: 'shift', x_mm: 0, y_mm: size };
    if (event.key.toLowerCase() === 'r' && !event.ctrlKey) return { kind: 'turn', deg: event.shiftKey ? 1 : 15 };
    return null;
}

/** The workshop command for a step. The server moves the stock in a running simulator, or refuses with its reason. */
export function nudge_command(item_id: string, step: PlacementStep): WorkshopCommand {
    const added = step.kind === 'by' ? { shift_x_mm: step.x_mm, shift_y_mm: step.y_mm, turn_deg: step.deg } : step.kind === 'turn' ? { shift_x_mm: 0, shift_y_mm: 0, turn_deg: step.deg } : { shift_x_mm: step.x_mm, shift_y_mm: step.y_mm, turn_deg: 0 };
    return { nudge_on_table: { item_id, step: added } };
}

/** Where a stock now stands on its table, in a sentence. */
export function placement_sentence(stock: Item): string {
    const placed = stock.state.table_placement;
    if (placed === null || placed === undefined) return `${stock.name} stands where the machine put it.`;
    return `${stock.name}: moved X ${placed.shift_x_mm.toFixed(1)}, Y ${placed.shift_y_mm.toFixed(1)} mm and turned ${Number(placed.turn_deg.toFixed(1))} degrees from where the machine put it.`;
}

/** The one step that takes a stock from where it is to typed offsets from where the machine put it. */
export function step_to(placed: Item['state']['table_placement'], x_mm: number, y_mm: number, deg: number): PlacementStep | null {
    if (![x_mm, y_mm, deg].every(Number.isFinite)) return null;
    return { kind: 'by', x_mm: x_mm - (placed?.shift_x_mm ?? 0), y_mm: y_mm - (placed?.shift_y_mm ?? 0), deg: deg - (placed?.turn_deg ?? 0) };
}
