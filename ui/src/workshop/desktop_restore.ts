/** Turning a live desktop into a stored one and back. Pure functions; what comes back is checked against the apps that exist now. */

// Ours
import type { StoredDesktop, StoredWindow } from '../persistence/workshop_desktop';
import { MIN_WINDOW, snap } from './desktop_windows';
import type { DesktopArea, DesktopRect, DesktopState, DesktopWindow } from './desktop_windows';

type Size = Pick<DesktopArea, 'width' | 'height'>;

/** A position at the same share of the travel a window has on another screen: 350 of 700 becomes 150 of 300. */
export function scaled_position(position: number, old_travel: number, new_travel: number): number {
    if (old_travel <= 0 || new_travel <= 0) return 0;
    return Math.min(Math.max(position / old_travel, 0), 1) * new_travel;
}

/** A stored rectangle on a desktop of another size. The window keeps its own size; showing it smaller is the caller's matter. */
function placed(entry: StoredWindow, old: Size, size: Size): DesktopRect {
    const width = Math.max(MIN_WINDOW.width, entry.width);
    const height = Math.max(MIN_WINDOW.height, entry.height);
    return {
        x: snap(scaled_position(entry.x, old.width - width, size.width - width)),
        y: snap(scaled_position(entry.y, old.height - height, size.height - height)),
        width, height,
    };
}

/** The live form of a stored desktop. Apps that are unknown, hidden or listed twice are left out. */
export function restore_desktop(stored: StoredDesktop, size: Size, allowed: ReadonlySet<string>): DesktopState {
    const seen = new Set<string>();
    const kept = stored.windows.filter(entry => {
        if (!allowed.has(entry.app_id) || seen.has(entry.app_id)) return false;
        seen.add(entry.app_id);
        return true;
    });
    // Damaged rows can repeat a rank; the taskbar order decides between equals.
    const order = kept.map((entry, index) => ({ entry, index })).sort((a, b) => a.entry.rank - b.entry.rank || a.index - b.index).map(row => row.entry);
    const windows = kept.map((entry): DesktopWindow => ({
        id: entry.app_id, rect: placed(entry, stored, size), z: order.indexOf(entry) + 1,
        is_minimised: entry.is_minimised, is_maximised: entry.is_maximised,
    }));
    const visible = windows.filter(entry => !entry.is_minimised).sort((a, b) => b.z - a.z);
    const focused = stored.focused_app_id === null ? null
        : (visible.find(entry => entry.id === stored.focused_app_id) ?? visible[0])?.id ?? null;
    return { windows, focused, next_z: windows.length + 1 };
}

/** The stored form of a live desktop. */
export function capture_desktop(state: DesktopState, owner: { workshop_id: string; laptop_id: string; size: Size }): StoredDesktop {
    return {
        schema: 1, workshop_id: owner.workshop_id, laptop_id: owner.laptop_id, width: owner.size.width, height: owner.size.height,
        focused_app_id: state.focused,
        windows: state.windows.map(entry => ({
            app_id: entry.id, ...entry.rect, rank: entry.z, is_minimised: entry.is_minimised, is_maximised: entry.is_maximised,
        })),
    };
}

/** Puts restored windows the player has not touched behind the ones already open. The focus does not change. */
export function merge_behind(current: DesktopState, restored: DesktopState, touched: ReadonlySet<string>): DesktopState {
    const added = restored.windows.filter(entry => !touched.has(entry.id) && !current.windows.some(open => open.id === entry.id));
    if (added.length === 0) return current;
    const offset = restored.next_z;
    return {
        windows: [...added, ...current.windows.map(entry => ({ ...entry, z: entry.z + offset }))],
        focused: current.focused, next_z: current.next_z + offset,
    };
}

/** Whether a window cannot be seen: minimised, or behind a maximised one. */
export function is_hidden(state: DesktopState, id: string): boolean {
    const entry = state.windows.find(candidate => candidate.id === id);
    return entry === undefined || entry.is_minimised
        || state.windows.some(other => other.z > entry.z && other.is_maximised && !other.is_minimised);
}

