// Ours
import type { Preview } from './gcode_preview';

export type Projection = 'XY' | 'XZ' | 'YZ';
type Point = [number, number];
interface PreviewPath { is_rapid: boolean; points: Point[] }

/** Preserve path and point indices across views so the same source line stays selected. */
export function project_program(preview: Preview, plane: Projection): PreviewPath[] {
    const horizontal = plane === 'YZ' ? 1 : 0;
    const vertical = plane === 'XY' ? 1 : 2;
    return preview.paths.map(path => ({
        is_rapid: path.is_rapid,
        points: path.points.map((point): Point => [point[horizontal], point[vertical]]),
    }));
}

/** Squared distance to a projected segment, including a move end-on to the viewer. */
function distance_squared(point: Point, a: Point, b: Point): number {
    const dx = b[0] - a[0], dy = b[1] - a[1];
    const x = point[0] - a[0], y = point[1] - a[1];
    const length = dx * dx + dy * dy;
    const along = length === 0 ? 0 : Math.max(0, Math.min(1, (x * dx + y * dy) / length));
    return (x - dx * along) ** 2 + (y - dy * along) ** 2;
}

interface Pick {
    point: Point;
    radius: number;
    current: number;
    rapids: boolean;
    paths: PreviewPath[];
    moves: Preview['moves'];
}

/** Click again at a shared endpoint to cycle through coincident moves in program order. */
export function pick_move(pick: Pick): number | null {
    const { moves, paths, point, current, rapids } = pick;
    let nearest = pick.radius ** 2;
    let found: number | null = null;
    for (let step = 1; step <= moves.length; step++) {
        const index = (current + step) % moves.length;
        const move = moves[index], path = paths[move.path];
        if (!rapids && path.is_rapid) continue;
        for (let i = move.first; i < move.last; i++) {
            const distance = distance_squared(point, path.points[i], path.points[i + 1]);
            if (distance > nearest || (found !== null && distance >= nearest - 1e-10)) continue;
            nearest = distance;
            found = index;
        }
    }
    return found;
}

/** Fit just the visible moves. An outlying rapid can otherwise hide a tiny part. */
export function program_bounds(paths: PreviewPath[], rapids: boolean): { view_box: string; marker: number } {
    let [left, right, low, high] = [Infinity, -Infinity, Infinity, -Infinity];
    for (const path of paths) {
        if (!rapids && path.is_rapid) continue;
        for (const [x, y] of path.points) {
            left = Math.min(left, x); right = Math.max(right, x);
            low = Math.min(low, y); high = Math.max(high, y);
        }
    }
    if (!Number.isFinite(left)) return { view_box: '0 0 1 1', marker: 0 };
    const margin = Math.max(right - left, high - low, 1) * 0.05;
    return { view_box: `${left - margin} ${-high - margin} ${right - left + 2 * margin} ${high - low + 2 * margin}`, marker: margin / 4 };
}
