import { describe, expect, it } from 'vitest';
import { MIN_WINDOW, close_window, empty_desktop, focus_window, minimise_all, minimise_window, move_window, open_window, placement, resize_window, toggle_maximise, window_of } from '../workshop/desktop_windows';

const area = { width: 1000, height: 600, icons_right: 200 };

describe('desktop windows', () => {
    it('places a new window right of the icons, on the grid, inside the desktop', () => {
        const rect = placement(area, 0);
        expect(rect.x).toBeGreaterThanOrEqual(area.icons_right);
        expect(rect.x + rect.width).toBeLessThanOrEqual(area.width);
        expect(rect.y + rect.height).toBeLessThanOrEqual(area.height);
        for (const value of Object.values(rect)) expect(value % 2).toBe(0);
    });
    it('cascades windows opened one after another', () => {
        expect(placement(area, 1).x).toBeGreaterThan(placement(area, 0).x);
        expect(placement(area, 1).y).toBeGreaterThan(placement(area, 0).y);
    });
    it('keeps the minimum size on a tiny desktop', () => {
        const rect = placement({ width: 200, height: 100, icons_right: 180 }, 0);
        expect(rect.width).toBe(MIN_WINDOW.width);
        expect(rect.height).toBe(MIN_WINDOW.height);
    });
    it('opens, focuses and stacks windows', () => {
        let state = open_window(empty_desktop(), 'notes', area);
        state = open_window(state, 'browser', area);
        expect(state.focused).toBe('browser');
        state = open_window(state, 'notes', area);
        expect(state.windows.map(entry => entry.id)).toEqual(['notes', 'browser']);
        expect(window_of(state, 'notes')!.z).toBeGreaterThan(window_of(state, 'browser')!.z);
        expect(state.focused).toBe('notes');
    });
    it('minimises to the taskbar and restores on focus', () => {
        let state = minimise_window(open_window(empty_desktop(), 'notes', area), 'notes');
        expect(state.focused).toBeNull();
        expect(window_of(state, 'notes')!.is_minimised).toBe(true);
        state = focus_window(state, 'notes');
        expect(window_of(state, 'notes')!.is_minimised).toBe(false);
        expect(minimise_all(state).windows.every(entry => entry.is_minimised)).toBe(true);
    });
    it('closes and returns the focus to the desktop', () => {
        const state = close_window(open_window(empty_desktop(), 'notes', area), 'notes');
        expect(state.windows).toEqual([]);
        expect(state.focused).toBeNull();
    });
    it('keeps a dragged window grabbable and drops maximise', () => {
        let state = toggle_maximise(open_window(empty_desktop(), 'notes', area), 'notes');
        expect(window_of(state, 'notes')!.is_maximised).toBe(true);
        const from = window_of(state, 'notes')!.rect;
        state = move_window(state, 'notes', from, { x: 5000, y: -5000 }, area);
        const rect = window_of(state, 'notes')!.rect;
        expect(rect.x).toBeLessThan(area.width);
        expect(rect.y).toBe(0);
        expect(window_of(state, 'notes')!.is_maximised).toBe(false);
    });
    it('resizes within the desktop and above the minimum', () => {
        let state = open_window(empty_desktop(), 'notes', area);
        const from = window_of(state, 'notes')!.rect;
        state = resize_window(state, 'notes', from, { x: -5000, y: 5000 }, area);
        const rect = window_of(state, 'notes')!.rect;
        expect(rect.width).toBe(MIN_WINDOW.width);
        expect(rect.y + rect.height).toBeLessThanOrEqual(area.height);
    });
});
