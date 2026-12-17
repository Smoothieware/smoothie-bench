/**
 * Reads a program only to draw it: lines and centre-offset arcs of G0 to G3, absolute or relative, in millimetres or inches.
 * Nothing is executed. What cannot be drawn truthfully is counted and said, not guessed.
 */
export interface PreviewPath {
    /** Points in program order, mm. */
    points: Position[];
    /** A rapid positions, a cut works. */
    is_rapid: boolean;
}

export interface DrawnMove {
    line: number;
    path: number;
    first: number;
    last: number;
    distance_mm: number;
}

/** The drawing of a program. */
export interface Preview {
    /** Consecutive moves. */
    paths: PreviewPath[];
    /** Source locations index the polylines without duplicating their points. */
    moves: DrawnMove[];
    /** First few omissions for jumping to the source. */
    omitted_lines: number[];
    first_problem: string | null;
    truncated: boolean;
    work_mm: number;
    rapid_mm: number;
    /** Extent of the working moves in X, Y and Z, mm; null without any. */
    extent: { min: [number, number, number]; max: [number, number, number] } | null;
    /** Moves left out: unsupported modes, settings and invalid arcs. */
    skipped: number;
}

/** Moves beyond which the drawing stops, to keep the page responsive. */
export const MOVE_LIMIT = 20000;
/** Cap the expanded drawing as well as the number of source moves. */
const POINT_LIMIT = 200_000;
/** Largest angle one drawn chord of an arc covers. */
const CHORD_RAD = Math.PI / 36;
const MM_PER_INCH = 25.4;

/**
 * Reject partial expressions, including a number after a macro or trailing text.
 * A line such as G1 X[#1+2] Y5 must not turn into a plausible move along Y.
 */
function words(line: string): [string, number][] | null {
    const code = line.replace(/\([^)]*\)/g, ' ').split(';')[0]?.trim() ?? '';
    if (!code || code === '%') return [];
    const result: [string, number][] = [];
    const tokens = /\s*([A-Za-z])\s*([-+]?(?:\d+\.?\d*|\.\d+))/gy;
    while (tokens.lastIndex < code.length) {
        const match = tokens.exec(code);
        if (!match) return null;
        const value = Number(match[2]);
        if (!Number.isFinite(value)) return null;
        result.push([match[1].toUpperCase(), value]);
    }
    return result;
}

type Position = [number, number, number];
interface Segment { points: Position[]; distance_mm: number }
interface Arc {
    from: Position;
    to: Position;
    plane: number;
    clockwise: boolean;
    values: ReadonlyMap<string, number>;
    scale: number;
}

/** Use the axis order selected by the pinned Robot.cpp, including X then Z for G18. */
function arc_points(arc: Arc): Segment | null {
    const { from, to, plane, clockwise, values, scale } = arc;
    const [u, v, w] = plane === 18 ? [0, 2, 1] : plane === 19 ? [1, 2, 0] : [0, 1, 2];
    const centres = ['I', 'J', 'K'];
    const a = from[u] + (values.get(centres[u]) ?? 0) * scale;
    const b = from[v] + (values.get(centres[v]) ?? 0) * scale;
    const radius = Math.hypot(from[u] - a, from[v] - b);
    const end_radius = Math.hypot(to[u] - a, to[v] - b);
    if (values.has('R') || !Number.isFinite(radius) || radius === 0
        || Math.abs(radius - end_radius) > Math.max(0.01, radius * 0.001)) return null;

    const start = Math.atan2(from[v] - b, from[u] - a);
    let sweep = Math.atan2(to[v] - b, to[u] - a) - start;
    if (clockwise && sweep >= -1e-9) sweep -= 2 * Math.PI;
    if (!clockwise && sweep <= 1e-9) sweep += 2 * Math.PI;
    // Include quadrant extrema so a dimension does not depend on chord spacing.
    const count = Math.max(1, Math.ceil(Math.abs(sweep) / CHORD_RAD));
    const fractions = new Set<number>();
    for (let step = 1; step < count; step++) fractions.add(step / count);
    for (let quadrant = -6; quadrant <= 6; quadrant++) {
        const fraction = (quadrant * Math.PI / 2 - start) / sweep;
        if (fraction > 0 && fraction < 1) fractions.add(fraction);
    }
    const points = [...fractions].sort((x, y) => x - y).map((fraction): Position => {
        const angle = start + sweep * fraction;
        const point: Position = [0, 0, 0];
        point[u] = a + radius * Math.cos(angle);
        point[v] = b + radius * Math.sin(angle);
        point[w] = from[w] + fraction * (to[w] - from[w]);
        return point;
    });
    points.push(to);
    return { points, distance_mm: Math.hypot(radius * sweep, to[w] - from[w]) };
}

/** Builds the drawing of a program text. */
export function preview_of(text: string): Preview {
    const preview: Preview = { paths: [], moves: [], omitted_lines: [], first_problem: null, truncated: false, work_mm: 0, rapid_mm: 0, extent: null, skipped: 0 };
    let at: Position = [0, 0, 0];
    let point_count = 0;
    let motion = 0, is_relative = false, scale = 1, plane = 17;
    let gap = false, unsupported_center = false;
    let line_number = 0;
    const skip = (reason: string): void => {
        preview.first_problem ??= reason;
        gap = true;
        preview.skipped += 1;
        if (preview.omitted_lines.length < 5) preview.omitted_lines.push(line_number);
    };
    const grow = (x: number, y: number, z: number): void => {
        const extent = preview.extent ??= { min: [x, y, z], max: [x, y, z] };
        [x, y, z].forEach((value, axis) => {
            extent.min[axis] = Math.min(extent.min[axis] ?? value, value);
            extent.max[axis] = Math.max(extent.max[axis] ?? value, value);
        });
    };
    for (const match of text.matchAll(/[^\r\n]*(?:\r\n?|\n|$)/g)) {
        const line = match[0];
        if (!line) break;
        line_number += 1;
        if (preview.moves.length >= MOVE_LIMIT) { preview.truncated = true; break; }
        const tokens = words(line);
        if (!tokens) { skip('Unrecognized syntax or expression'); continue; }
        if (!tokens.length) continue;
        const values = new Map<string, number>();
        let is_offset_command = false, explicit_motion = false, unsupported = false;
        for (const [letter, value] of tokens) {
            if (letter !== 'G') {
                if ('XYZIJK'.includes(letter) && values.has(letter)) unsupported = true;
                values.set(letter, value);
                continue;
            }
            if (Number.isInteger(value) && value >= 0 && value <= 3) {
                if (explicit_motion) unsupported = true;
                motion = value;
                explicit_motion = true;
            }
            else if (value === 90.1 || value === 91.1) unsupported_center = value === 90.1;
            else if (value === 90 || value === 91) is_relative = value === 91;
            else if (value === 20 || value === 21) scale = value === 20 ? MM_PER_INCH : 1;
            else if (value === 17 || value === 18 || value === 19) plane = value;
            else if (value === 10 || Math.floor(value) === 28 || value === 53 || Math.floor(value) === 92) is_offset_command = true;
            else if (value >= 54 && value < 60) gap = true;
            else if (value !== 94) {
                unsupported = true;
                if (value >= 80 && value < 90) motion = -1;
            }
        }
        if (is_offset_command) { gap = true; continue; }
        if (!['X', 'Y', 'Z', 'I', 'J', 'K'].some(letter => values.has(letter))) continue;
        // A setting such as M92 X80 is not a continuation of the last G1.
        if (unsupported || motion < 0 || (!explicit_motion && values.has('M'))) {
            skip('Unsupported command or ambiguous move');
            continue;
        }
        if (motion < 2 && !['X', 'Y', 'Z'].some(letter => values.has(letter))) {
            skip('Missing endpoint');
            continue;
        }
        const next = (['X', 'Y', 'Z'] as const).map((letter, axis) => {
            const value = values.get(letter);
            const now = at[axis] ?? 0;
            return value === undefined ? now : value * scale + (is_relative ? now : 0);
        }) as [number, number, number];
        if (!next.every(Number.isFinite)) { skip('Coordinate out of range'); continue; }
        // The firmware uses relative I/J/K, and rejects G90.1. Do not invent a path in that mode.
        const segment = motion < 2
            ? { points: [next], distance_mm: Math.hypot(next[0] - at[0], next[1] - at[1], next[2] - at[2]) }
            : unsupported_center ? null : arc_points({ from: at, to: next, plane, clockwise: motion === 2, scale, values });
        if (!segment || !Number.isFinite(segment.distance_mm)) {
            skip(unsupported_center ? 'Absolute arc centres are unsupported'
                : values.has('R') ? 'Radius arcs need centre offsets' : 'Invalid centre or distance');
            at = next;
            continue;
        }
        point_count += segment.points.length;
        if (point_count > POINT_LIMIT) { preview.truncated = true; break; }
        const is_rapid = motion === 0;
        const last = preview.paths[preview.paths.length - 1];
        const path: PreviewPath = !gap && last?.is_rapid === is_rapid ? last : { points: [at], is_rapid };
        if (path !== last) preview.paths.push(path);
        gap = false;
        const first = path.points.length - 1;
        path.points.push(...segment.points);
        preview.moves.push({ line: line_number, path: preview.paths.length - 1, first, last: path.points.length - 1, distance_mm: segment.distance_mm });
        if (is_rapid) preview.rapid_mm += segment.distance_mm;
        else {
            preview.work_mm += segment.distance_mm;
            grow(...at);
            for (const point of segment.points) grow(...point);
        }
        at = next;
    }
    return preview;
}
