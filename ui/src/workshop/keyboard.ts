/** What a key does in the workshop room. */
export type RoomAction =
    | { kind: 'next_item' } | { kind: 'previous_item' } | { kind: 'activate' } | { kind: 'delete' }
    | { kind: 'rotate'; degrees: number } | { kind: 'undo' } | { kind: 'redo' } | { kind: 'halt' } | { kind: 'settings' } | { kind: 'help' } | { kind: 'menu' } | { kind: 'move' } | { kind: 'grid' } | { kind: 'hud' } | { kind: 'note' } | { kind: 'rename' }
    | { kind: 'bench'; step: -1 | 1 } | { kind: 'back' } | { kind: 'level'; level: 'surface' | 'wall' | 'drawers' } | { kind: 'inventory' };

/** The key map shown in the help card (key label and what it does). */
export const KEY_HELP: ReadonlyArray<readonly [string, string]> = [
    ['N / P', 'Select the next / previous item'],
    ['Enter', 'Open or use the selected item'],
    ['In a machine view: arrows, [ ], Enter', 'Move the blank or clamp by 10 mm (Shift: 1 mm), turn it, put it on or take it off'],
    ['In a machine view: U / Shift+U, Enter', 'Take the next / previous tool from the rail, use it on the chosen block (Esc puts it back)'],
    ['In a machine view: X', 'Press its emergency stop'],
    ['Ctrl+X', 'Halt every switched-on machine'],
    ['R / Shift+R', 'Turn the selected item 15 degrees (while dragging, the wheel turns it; Shift: 1 degree)'],
    ['Shift+click, or drag a box on a bench top', 'Select several items to move, put away or delete together'],
    ['H', 'Hide or show the on-screen controls'],
    ['G', 'Snap dropped items to a 50 mm grid, on or off'],
    ['Menu / Shift+F10', 'Actions of the selected item'],
    ['M', 'Move the selected item with the arrows (Shift: fine, Page Up/Down: wall or drawer); Enter keeps, Esc puts it back. With nothing selected: the whole row of benches'],
    ['Delete', 'Put the selected item in the trash'],
    ['Left / Right or [ / ]', 'Go to the next bench'],
    ['I', 'List everything you own'],
    ['1 / 2 / 3', 'Look at the bench top / pegboard / drawers'],
    ['Ctrl+Z / Ctrl+Y', 'Undo / redo'],
    ['S', 'Settings'],
    ['F2', 'Write a new name on the selected thing'],
    ['Click again', 'Read the card of the selected thing'],
    ['T', 'Show or hide the to-do note'],
    ['?', 'This help'],
    ['Esc', 'Close, deselect, or step back'],
];

/** Whether a key belongs to the focused control (Enter presses a button or link; a list uses the arrows), so the room must leave it alone. */
export function belongs_to_control(key: string, target: EventTarget | null): boolean {
    if (!(target instanceof Element)) return false;
    if (target.closest('input, textarea, select') !== null) return true;
    return key === 'Enter' && target.closest('button, a[href], summary, [role="menuitem"]') !== null;
}

/** Maps a key press to an action, or null when the key is not ours. */
export function room_action(event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'>): RoomAction | null {
    if (event.altKey) return null;
    const key = event.key.toLowerCase();
    if (key === 'contextmenu' || (key === 'f10' && event.shiftKey)) return { kind: 'menu' };
    if (event.ctrlKey || event.metaKey) {
        if (key === 'z') return event.shiftKey ? { kind: 'redo' } : { kind: 'undo' };
        if (key === 'y') return { kind: 'redo' };
        if (key === 'x') return { kind: 'halt' };
        return null;
    }
    switch (key) {
        case 'n': return { kind: 'next_item' };
        case 'p': return { kind: 'previous_item' };
        case 'enter': return { kind: 'activate' };
        case 'delete': case 'backspace': return { kind: 'delete' };
        case 'g': return { kind: 'grid' };
        case 'h': return { kind: 'hud' };
        case 'r': return { kind: 'rotate', degrees: event.shiftKey ? -15 : 15 };
        case 'm': return { kind: 'move' };
        case 's': return { kind: 'settings' };
        case 't': return { kind: 'note' };
        case 'f2': return { kind: 'rename' };
        case '?': return { kind: 'help' };
        case 'i': return { kind: 'inventory' };
        case '[': return { kind: 'bench', step: -1 };
        case ']': return { kind: 'bench', step: 1 };
        case 'arrowleft': return { kind: 'bench', step: -1 };
        case 'arrowright': return { kind: 'bench', step: 1 };
        case '1': return { kind: 'level', level: 'surface' };
        case '2': return { kind: 'level', level: 'wall' };
        case '3': return { kind: 'level', level: 'drawers' };
        default: return null;
    }
}

/** The id after (or before) `current` in a list, wrapping around; the first one when nothing is selected. */
export function cycle(ids: readonly string[], current: string | null, step: 1 | -1): string | null {
    if (ids.length === 0) return null;
    const index = current === null ? -1 : ids.indexOf(current);
    if (index < 0) return step === 1 ? ids[0] ?? null : ids[ids.length - 1] ?? null;
    return ids[(index + step + ids.length) % ids.length] ?? null;
}
