/** What a key does in the workshop room. */
export type RoomAction =
    | { kind: 'next_item' } | { kind: 'previous_item' } | { kind: 'activate' } | { kind: 'delete' }
    | { kind: 'rotate'; degrees: number } | { kind: 'undo' } | { kind: 'redo' } | { kind: 'halt' } | { kind: 'settings' } | { kind: 'help' } | { kind: 'menu' } | { kind: 'move' } | { kind: 'grid' } | { kind: 'hud' } | { kind: 'note' } | { kind: 'rename' }
    | { kind: 'bench'; step: -1 | 1 } | { kind: 'back' } | { kind: 'level'; level: 'surface' | 'wall' | 'drawers' } | { kind: 'inventory' };


/** One key (or several keys that do the same) of the room, with the words the help card shows for it. */
interface PlainBinding {
    keys: readonly string[];
    make: (shift: boolean) => RoomAction;
    /** The label shown in the help card; bindings with the same label share one row. */
    row: string;
    what: string;
}

/** Every plain key of the room: the single source for what a key does and what the help card says about it. */
const PLAIN_BINDINGS: readonly PlainBinding[] = [
    { keys: ['n'], make: () => ({ kind: 'next_item' }), row: 'N / P', what: 'Select the next / previous item' },
    { keys: ['p'], make: () => ({ kind: 'previous_item' }), row: 'N / P', what: 'Select the next / previous item' },
    { keys: ['enter'], make: () => ({ kind: 'activate' }), row: 'Enter', what: 'Open or use the selected item' },
    { keys: ['delete', 'backspace'], make: () => ({ kind: 'delete' }), row: 'Delete', what: 'Put the selected item in the trash' },
    { keys: ['g'], make: () => ({ kind: 'grid' }), row: 'G', what: 'Snap dropped items to a 50 mm grid, on or off' },
    { keys: ['h'], make: () => ({ kind: 'hud' }), row: 'H', what: 'Hide or show the on-screen controls' },
    { keys: ['r'], make: shift => ({ kind: 'rotate', degrees: shift ? -15 : 15 }), row: 'R / Shift+R', what: 'Turn the selected item 15 degrees (while dragging, the wheel turns it; Shift: 1 degree)' },
    { keys: ['m'], make: () => ({ kind: 'move' }), row: 'M', what: 'Move the selected item with the arrows (Shift: fine, Page Up/Down: wall or drawer); Enter keeps, Esc puts it back. With nothing selected: the whole row of benches' },
    { keys: ['s'], make: () => ({ kind: 'settings' }), row: 'S', what: 'Settings' },
    { keys: ['t'], make: () => ({ kind: 'note' }), row: 'T', what: 'Show or hide the to-do note' },
    { keys: ['f2'], make: () => ({ kind: 'rename' }), row: 'F2', what: 'Write a new name on the selected thing' },
    { keys: ['?'], make: () => ({ kind: 'help' }), row: '?', what: 'This help' },
    { keys: ['i'], make: () => ({ kind: 'inventory' }), row: 'I', what: 'List everything you own' },
    { keys: ['[', 'arrowleft'], make: () => ({ kind: 'bench', step: -1 }), row: 'Left / Right or [ / ]', what: 'Go to the next bench' },
    { keys: [']', 'arrowright'], make: () => ({ kind: 'bench', step: 1 }), row: 'Left / Right or [ / ]', what: 'Go to the next bench' },
    { keys: ['1'], make: () => ({ kind: 'level', level: 'surface' }), row: '1 / 2 / 3', what: 'Look at the bench top / pegboard / drawers' },
    { keys: ['2'], make: () => ({ kind: 'level', level: 'wall' }), row: '1 / 2 / 3', what: 'Look at the bench top / pegboard / drawers' },
    { keys: ['3'], make: () => ({ kind: 'level', level: 'drawers' }), row: '1 / 2 / 3', what: 'Look at the bench top / pegboard / drawers' },
];

/** Help rows for keys decided elsewhere (machine views, mouse, chords): kept by hand, checked by the help test. */
const CONTEXT_HELP: ReadonlyArray<readonly [string, string]> = [
    ['In a machine view: arrows, [ ], Enter', 'Move the blank or clamp by 10 mm (Shift: 1 mm), turn it, put it on or take it off'],
    ['In a machine view: U / Shift+U, Enter', 'Take the next / previous tool from the rail, use it on the chosen block (Esc puts it back)'],
    ['With the chip brush: Enter', 'Sweep loose chips off the bed. Esc puts the brush back'],
    ['In a machine view: hold B', 'See the starting stock instead of the part (release to see the part again)'],
    ['With the section gauge: arrows, Enter, Space', 'Move the section one pitch (Shift: a tenth), turn it to the next axis, flip the side cut away'],
    ['With the motion trace coil: Alt+Left Arrow', 'Show an earlier page of retained motion'],
    ['C', 'Open the focused machine’s control screen or close the screen in use'],
    ['Middle drag / wheel', 'Pan / zoom toward the pointer. Double click the machine body to restore the front view'],
    ['In a machine view: Page Up / Down', 'Visit the previous or next machine, including machines that are off'],
    ['D / Shift+D, Enter', 'Select a component and focus it, or double-click it directly'],
    ['In a machine view: F', 'Follow the active tool. Drag to stop following. The auto camera button frames the workpiece instead'],
    ['In a machine view: I J K L / Shift, + −', 'Orbit, hold Shift to pan, or zoom at the centre'],
    ['Feed dial · arrows / Page Up or Down', 'Change feed by 1 or 5 points. Home sets 100%. Enter commits and Esc cancels.'],
    ['Pendant · Alt + arrows', 'Move the casing on the tray without jogging'],
    ['Machine component · Esc', 'Unpin its live reading before leaving the machine'],
    ['In a machine view: Home', 'Centre the machine and return to the front'],
    ['In a machine view: X', 'Press its emergency stop'],
    ['Ctrl+X', 'Halt every switched-on machine'],
    ['Drag / wheel', 'Hold Shift for fine movement and 1° turns. Hold Alt to bypass alignment and the grid. Drawer and pegboard spacing still apply.'],
    ['Shift+click, or drag a box on a bench top', 'Select several items to move, put away or delete together'],
    ['Menu / Shift+F10', 'Actions of the selected item'],
    ['Ctrl+Z / Ctrl+Y', 'Undo / redo'],
    ['Click again', 'Read the card of the selected thing'],
    ['Esc', 'Close, deselect, or step back'],
];

/** The key map shown in the help card: one row per plain binding label (from the table that decides the keys), then the contextual rows. */
export const KEY_HELP: ReadonlyArray<readonly [string, string]> = [
    ...PLAIN_BINDINGS.filter((entry, index) => PLAIN_BINDINGS.findIndex(other => other.row === entry.row) === index).map(entry => [entry.row, entry.what] as const),
    ...CONTEXT_HELP,
];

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
    const binding = PLAIN_BINDINGS.find(entry => entry.keys.includes(key));
    return binding === undefined ? null : binding.make(event.shiftKey);
}

/** The id after (or before) `current` in a list, wrapping around; the first one when nothing is selected. */
export function cycle(ids: readonly string[], current: string | null, step: 1 | -1): string | null {
    if (ids.length === 0) return null;
    const index = current === null ? -1 : ids.indexOf(current);
    if (index < 0) return step === 1 ? ids[0] ?? null : ids[ids.length - 1] ?? null;
    return ids[(index + step + ids.length) % ids.length] ?? null;
}
