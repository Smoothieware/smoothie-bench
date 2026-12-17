/**
 * The computer desktop's window manager: where each window sits, which one is in front, which are minimised.
 *
 * Pure functions over a plain state object, so the rules (placement off the icons, cascading, staying on screen,
 * the snap grid) are tested without a browser. Every function returns a new state.
 */

/** Everything moves and resizes on this grid, in CSS pixels, so edges land on the same pixel grid as the art. */
export const DESKTOP_GRID = 2;
/** Offset between windows opened one after another. */
const CASCADE_STEP = 24;
/** Gap kept between a new window and the icons or the screen edge. */
const MARGIN = 12;
/** Part of the title bar that must stay on screen while dragging, so a window can always be grabbed back. */
const GRAB_MARGIN = 64;
/** Smallest window. */
export const MIN_WINDOW = { width: 320, height: 200 } as const;

/** A rectangle in desktop pixels, origin at the desktop's top-left corner. */
export interface DesktopRect {
    x: number;
    y: number;
    width: number;
    height: number;
}

/** One open window. */
export interface DesktopWindow {
    /** App id. */
    id: string;
    /** Position and size when not maximised. */
    rect: DesktopRect;
    /** Stacking order; the highest is in front. */
    z: number;
    is_minimised: boolean;
    is_maximised: boolean;
}

/** The whole desktop. */
export interface DesktopState {
    /** Open windows in the order they were opened (the taskbar order). */
    windows: DesktopWindow[];
    /** The window with the keyboard and the lit title bar; null when the desktop itself is focused. */
    focused: string | null;
    /** Next stacking number. */
    next_z: number;
}

/** The free area a new window may use: the desktop minus the icon columns on its left. */
export interface DesktopArea {
    width: number;
    height: number;
    /** Right edge of the icon columns. */
    icons_right: number;
}

/** A desktop with no windows. */
export function empty_desktop(): DesktopState {
    return { windows: [], focused: null, next_z: 1 };
}

/** Rounds to the desktop grid. */
export function snap(value: number): number {
    return Math.round(value / DESKTOP_GRID) * DESKTOP_GRID;
}

/** Where a newly opened window goes: right of the icons, cascaded after the windows already open, out to the far edges. */
export function placement(area: DesktopArea, open_count: number): DesktopRect {
    const offset = (open_count % 5) * CASCADE_STEP;
    const x = snap(Math.min(area.icons_right + MARGIN + offset, Math.max(0, area.width - MIN_WINDOW.width - MARGIN)));
    const y = snap(MARGIN + offset);
    const width = snap(Math.max(MIN_WINDOW.width, area.width - x - MARGIN));
    const height = snap(Math.max(MIN_WINDOW.height, area.height - y - MARGIN));
    return { x, y, width, height };
}

/** The window with an id. */
export function window_of(state: DesktopState, id: string): DesktopWindow | undefined {
    return state.windows.find(entry => entry.id === id);
}

/** Replaces one window. */
function update(state: DesktopState, id: string, change: (entry: DesktopWindow) => DesktopWindow): DesktopWindow[] {
    return state.windows.map(entry => (entry.id === id ? change(entry) : entry));
}

/** Brings a window to the front, restores it if minimised, and gives it the focus. */
export function focus_window(state: DesktopState, id: string): DesktopState {
    if (window_of(state, id) === undefined) return state;
    return { windows: update(state, id, entry => ({ ...entry, z: state.next_z, is_minimised: false })), focused: id, next_z: state.next_z + 1 };
}

/** Opens an app's window, or brings it forward when it is already open. */
export function open_window(state: DesktopState, id: string, area: DesktopArea): DesktopState {
    if (window_of(state, id) !== undefined) return focus_window(state, id);
    const opened: DesktopWindow = { id, rect: placement(area, state.windows.length), z: state.next_z, is_minimised: false, is_maximised: false };
    return { windows: [...state.windows, opened], focused: id, next_z: state.next_z + 1 };
}

/** Closes a window; the focus goes back to the desktop. */
export function close_window(state: DesktopState, id: string): DesktopState {
    return { ...state, windows: state.windows.filter(entry => entry.id !== id), focused: state.focused === id ? null : state.focused };
}

/** Hides a window to the taskbar; the focus goes back to the desktop. */
export function minimise_window(state: DesktopState, id: string): DesktopState {
    return { ...state, windows: update(state, id, entry => ({ ...entry, is_minimised: true })), focused: state.focused === id ? null : state.focused };
}

/** Minimises every window ("show desktop"). */
export function minimise_all(state: DesktopState): DesktopState {
    return { ...state, windows: state.windows.map(entry => ({ ...entry, is_minimised: true })), focused: null };
}

/** Switches a window between its own size and the whole desktop, and focuses it. */
export function toggle_maximise(state: DesktopState, id: string): DesktopState {
    const focused = focus_window(state, id);
    return { ...focused, windows: update(focused, id, entry => ({ ...entry, is_maximised: !entry.is_maximised })) };
}

/** Moves a window by a drag, keeping enough of its title bar on the desktop to grab it again. */
export function move_window(state: DesktopState, id: string, from: DesktopRect, delta: { x: number; y: number }, area: DesktopArea): DesktopState {
    const x = snap(Math.min(Math.max(from.x + delta.x, GRAB_MARGIN - from.width), area.width - GRAB_MARGIN));
    const y = snap(Math.min(Math.max(from.y + delta.y, 0), area.height - GRAB_MARGIN / 2));
    return { ...state, windows: update(state, id, entry => ({ ...entry, rect: { ...from, x, y }, is_maximised: false })) };
}

/** Resizes a window from its bottom-right grip, within the desktop and above the minimum size. */
export function resize_window(state: DesktopState, id: string, from: DesktopRect, delta: { x: number; y: number }, area: DesktopArea): DesktopState {
    const width = snap(Math.min(Math.max(from.width + delta.x, MIN_WINDOW.width), Math.max(MIN_WINDOW.width, area.width - from.x)));
    const height = snap(Math.min(Math.max(from.height + delta.y, MIN_WINDOW.height), Math.max(MIN_WINDOW.height, area.height - from.y)));
    return { ...state, windows: update(state, id, entry => ({ ...entry, rect: { ...from, width, height }, is_maximised: false })) };
}

/** Keep the restore rectangle reachable after rotating a tablet or resizing the browser. */
export function fit_desktop(state: DesktopState, area: DesktopArea): DesktopState {
    if (area.width <= 0 || area.height <= 0) return state;
    const windows = state.windows.map(entry => {
        const width = Math.min(entry.rect.width, area.width);
        const height = Math.min(entry.rect.height, area.height);
        const x = Math.max(0, Math.min(entry.rect.x, area.width - width));
        const y = Math.max(0, Math.min(entry.rect.y, area.height - height));
        return { ...entry, rect: { x, y, width, height } };
    });
    return { ...state, windows };
}

/** Put the two most recently used programs side by side, or stack them on a tall screen. */
export function pair_windows(state: DesktopState, area: DesktopArea): DesktopState {
    const pair = [...state.windows].sort((a, b) => b.z - a.z).slice(0, 2);
    if (pair.length < 2) return state;
    const across = area.width >= 2 * MIN_WINDOW.width;
    if (!across && area.height < 2 * MIN_WINDOW.height) return state;
    const width = across ? Math.floor(area.width / 2) : area.width;
    const height = across ? area.height : Math.floor(area.height / 2);
    const windows = state.windows.map(entry => {
        const index = pair.indexOf(entry);
        if (index < 0) return { ...entry, is_minimised: true };
        const rect = { x: across ? index * width : 0, y: across ? 0 : index * height, width, height };
        return { ...entry, rect, is_maximised: false, is_minimised: false };
    });
    return { ...state, windows, focused: pair[0]?.id ?? null };
}
