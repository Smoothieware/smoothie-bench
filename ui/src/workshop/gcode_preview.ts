/**
 * Reads a program only to draw it: the XY lines and arcs of G0 to G3, absolute or relative, in millimetres or inches.
 * Nothing is executed. What cannot be drawn truthfully is counted and said, not guessed.
 */
export interface PreviewPath {
    /** Points in program order, mm. */
    points: [number, number][];
    /** A rapid positions, a cut works. */
    is_rapid: boolean;
}

/** The drawing of a program. */
export interface Preview {
    /** Consecutive moves. */
    paths: PreviewPath[];
    /** Extent of the working moves in X, Y and Z, mm; null without any. */
    extent: { min: [number, number, number]; max: [number, number, number] } | null;
    /** Moves left out: arcs outside the XY plane or without a centre. */
    skipped: number;
}

/** Moves beyond which the drawing stops, to keep the page responsive. */
export const MOVE_LIMIT = 20000;
/** Largest angle one drawn chord of an arc covers. */
const CHORD_RAD = Math.PI / 36;
const MM_PER_INCH = 25.4;

/** Letters and numbers of one line without comments. */
function words(line: string): [string, number][] {
    const code = line.replace(/\([^)]*\)/g, '').split(';')[0] ?? '';
    return [...code.matchAll(/([A-Za-z])\s*([-+]?(?:\d+\.?\d*|\.\d+))/g)].map(found => [(found[1] ?? '').toUpperCase(), Number(found[2])]);
}

/** Points of an XY arc around a centre, ending at `to`. */
function arc_points(from: [number, number], to: [number, number], centre: [number, number], is_clockwise: boolean): [number, number][] {
    const start = Math.atan2(from[1] - centre[1], from[0] - centre[0]);
    let sweep = Math.atan2(to[1] - centre[1], to[0] - centre[0]) - start;
    if (is_clockwise && sweep >= -1e-9) sweep -= 2 * Math.PI;
    if (!is_clockwise && sweep <= 1e-9) sweep += 2 * Math.PI;
    const radius = Math.hypot(from[0] - centre[0], from[1] - centre[1]);
    const count = Math.max(1, Math.ceil(Math.abs(sweep) / CHORD_RAD));
    const points: [number, number][] = [];
    for (let step = 1; step < count; step += 1) {
        const angle = start + sweep * step / count;
        points.push([centre[0] + radius * Math.cos(angle), centre[1] + radius * Math.sin(angle)]);
    }
    return [...points, to];
}

/** Builds the drawing of a program text. */
export function preview_of(text: string): Preview {
    const preview: Preview = { paths: [], extent: null, skipped: 0 };
    const at: [number, number, number] = [0, 0, 0];
    let motion = 0, is_relative = false, scale = 1, plane = 17, moves = 0;
    const grow = (x: number, y: number, z: number): void => {
        const extent = preview.extent ??= { min: [x, y, z], max: [x, y, z] };
        [x, y, z].forEach((value, axis) => {
            extent.min[axis] = Math.min(extent.min[axis] ?? value, value);
            extent.max[axis] = Math.max(extent.max[axis] ?? value, value);
        });
    };
    for (const line of text.split('\n')) {
        if (moves >= MOVE_LIMIT) { preview.skipped += 1; continue; }
        const values = new Map<string, number>();
        let is_offset_command = false;
        for (const [letter, value] of words(line)) {
            if (letter !== 'G') { values.set(letter, value); continue; }
            if (value >= 0 && value <= 3) motion = value;
            else if (value === 90 || value === 91) is_relative = value === 91;
            else if (value === 20 || value === 21) scale = value === 20 ? MM_PER_INCH : 1;
            else if (value >= 17 && value <= 19) plane = value;
            else if (value === 10 || value === 28 || value === 53 || Math.floor(value) === 92) is_offset_command = true;
        }
        if (is_offset_command || !['X', 'Y', 'Z', 'I', 'J'].some(letter => values.has(letter))) continue;
        const next = (['X', 'Y', 'Z'] as const).map((letter, axis) => {
            const value = values.get(letter);
            const now = at[axis] ?? 0;
            return value === undefined ? now : value * scale + (is_relative ? now : 0);
        }) as [number, number, number];
        const from: [number, number] = [at[0], at[1]], to: [number, number] = [next[0], next[1]];
        let points: [number, number][] = [to];
        if (motion >= 2) {
            if (plane !== 17 || !(values.has('I') || values.has('J'))) { preview.skipped += 1; at.splice(0, 3, ...next); continue; }
            points = arc_points(from, to, [from[0] + (values.get('I') ?? 0) * scale, from[1] + (values.get('J') ?? 0) * scale], motion === 2);
        }
        const is_rapid = motion === 0;
        const last = preview.paths[preview.paths.length - 1];
        if (last !== undefined && last.is_rapid === is_rapid) last.points.push(...points);
        else preview.paths.push({ points: [from, ...points], is_rapid });
        if (!is_rapid) { grow(from[0], from[1], at[2]); for (const point of points) grow(point[0], point[1], next[2]); }
        at.splice(0, 3, ...next);
        moves += 1;
    }
    return preview;
}
