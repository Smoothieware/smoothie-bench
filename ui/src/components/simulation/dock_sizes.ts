/** Sizes (px) and visibility of the simulation page docks, as kept by this browser. */
export interface DockSizes {
    left: number;
    right: number;
    bottom: number;
    left_open: boolean;
    right_open: boolean;
    bottom_open: boolean;
}

export const DEFAULT_DOCKS: DockSizes = { left: 288, right: 352, bottom: 240, left_open: true, right_open: true, bottom_open: true };

export function is_dock_sizes(value: unknown): value is DockSizes {
    if (typeof value !== 'object' || value === null) return false;
    const record = value as Record<string, unknown>;
    return Object.entries(DEFAULT_DOCKS).every(([key, standard]) => typeof record[key] === typeof standard);
}
