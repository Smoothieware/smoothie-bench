/** The zeroing aid of plan 23: how far the tool tip is above what lies under it, read from the simulator's exact model. */

/** Gap at which a sheet of paper just drags under the tool, mm. */
const PAPER_MM = 0.1;
/** How close to a paper's thickness counts as dragging, mm. */
const PAPER_BAND_MM = 0.05;
/** Largest distance from the focus height still reported as in focus, mm. */
const FOCUS_BAND_MM = 0.5;

/** What is being measured. */
export interface HeightReading {
    /** Tool tip height above the table, mm. */
    tip_z: number;
    /** Top of the uncut stock under the tool, mm; null when nothing is under it. */
    stock_top: number | null;
    /** The laser's focus height above a surface, mm; null for other tools. */
    focus_mm: number | null;
}

const mm = (value: number): string => `${(Math.round(value * 100) / 100).toFixed(2)} mm`;

/** One sentence a person can act on. */
export function height_sentence({ tip_z, stock_top, focus_mm }: HeightReading): string {
    const surface = stock_top === null ? 'the bed' : 'the top of the uncut stock';
    const gap = tip_z - (stock_top ?? 0);
    if (gap < -0.005) return `The tool tip is ${mm(-gap)} below ${surface}. Raise it.`;
    if (focus_mm !== null) {
        const off = gap - focus_mm;
        const where = `The laser is ${mm(gap)} above ${surface}; it focuses at ${mm(focus_mm)}.`;
        if (Math.abs(off) <= FOCUS_BAND_MM) return `${where} In focus.`;
        return `${where} Make the gap ${mm(Math.abs(off))} ${off > 0 ? 'smaller' : 'larger'}.`;
    }
    if (gap < PAPER_MM - PAPER_BAND_MM) return `Gap ${mm(gap)} to ${surface}: the paper is pinched. Raise the tool a little.`;
    if (gap <= PAPER_MM + PAPER_BAND_MM) return `Gap ${mm(gap)} to ${surface}: the paper drags. This is zero.`;
    return `Gap ${mm(gap)} to ${surface}: the paper slides freely. Lower the tool.`;
}

/** Where a workpiece's uncut stock sits: its bounds are relative to its origin in the part frame. */
export interface Footprint {
    origin_in_machine_mm: [number, number, number];
    bounds_min_mm: [number, number, number];
    bounds_max_mm: [number, number, number];
}

/** The tops (part frame Z, mm) of every uncut stock lying under the point (x, y). */
export function tops_under(pieces: readonly Footprint[], x: number, y: number): number[] {
    return pieces.filter(({ origin_in_machine_mm: o, bounds_min_mm: lo, bounds_max_mm: hi }) =>
        x >= o[0] + lo[0] && x <= o[0] + hi[0] && y >= o[1] + lo[1] && y <= o[1] + hi[1])
        .map(piece => piece.origin_in_machine_mm[2] + piece.bounds_max_mm[2]);
}
