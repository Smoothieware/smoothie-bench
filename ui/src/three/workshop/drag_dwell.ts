import type { FocusLevel } from '../../workshop/tuning';

/** What holding a dragged item near the edge of the view, or over a drawer front, does. */
export type DwellAction = { kind: 'level'; level: FocusLevel } | { kind: 'bench'; step: 1 | -1 } | { kind: 'drawer'; drawer: number };

/** How long the pointer must rest before the action runs (plan 21 section 21.4). */
const DELAY_MS = { level: 350, bench: 500, drawer: 400 } as const;

/** The action for a pointer at `x`, `y` (fractions of the view, 0..1) while dragging. */
export function dwell_zone(x: number, y: number, level: FocusLevel, drawer_under: number | null, open_drawer: number): DwellAction | null {
    if (x < 0.06) return { kind: 'bench', step: -1 };
    if (x > 0.94) return { kind: 'bench', step: 1 };
    if (drawer_under !== null && drawer_under !== open_drawer) return { kind: 'drawer', drawer: drawer_under };
    if (y < 0.12) return level === 'drawers' ? { kind: 'level', level: 'surface' } : level === 'wall' ? null : { kind: 'level', level: 'wall' };
    if (y > 0.9) return level === 'wall' ? { kind: 'level', level: 'surface' } : level === 'drawers' ? null : { kind: 'level', level: 'drawers' };
    return null;
}

/** Runs an action once the pointer has stayed in its zone long enough; a bench step repeats. */
export class Dwell {
    private key = '';
    private strip: 'top' | 'bottom' | null = null;

    /** A change of level beneath a slow pointer must not re-arm the same edge. */
    public point(x: number, y: number, level: FocusLevel, front: number | null, open: number): void {
        const strip = y < 0.12 ? 'top' : y > 0.9 ? 'bottom' : null;
        if (strip && this.strip === strip && x >= 0.06 && x <= 0.94) return;
        this.update(dwell_zone(x, y, level, front, open));
        this.strip = strip;
    }
    private timer: number | null = null;

    constructor(private readonly run: (action: DwellAction) => void) {}

    public update(action: DwellAction | null): void {
        const key = action === null ? '' : JSON.stringify(action);
        if (key === this.key) return;
        this.stop();
        if (action === null) return;
        this.key = key;
        const fire = (): void => {
            this.run(action);
            if (this.key !== key) return;
            this.timer = action.kind === 'bench' ? window.setTimeout(fire, DELAY_MS.bench) : null;
        };
        this.timer = window.setTimeout(fire, DELAY_MS[action.kind]);
    }

    public stop(): void {
        this.strip = null;
        if (this.timer !== null) window.clearTimeout(this.timer);
        this.timer = null;
        this.key = '';
    }
}
