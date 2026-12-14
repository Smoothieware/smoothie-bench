/**
 * Pixel-art sprites for the computer desktop.
 *
 * A sprite is drawn as text: one string per row, one character per pixel, `.` for transparent. Keeping the art as
 * text makes it reviewable in a diff and lets one renderer draw every icon at any whole-number scale, crisp.
 */

/** One pixel-art picture. */
export interface PixelSprite {
    /** Rows from top to bottom; every row has the same length. */
    rows: readonly string[];
    /** Colour of each character used in `rows`; `.` is always transparent. */
    palette: Readonly<Record<string, string>>;
}

/** One horizontal run of same-coloured pixels, in sprite pixels. */
export interface PixelRun {
    x: number;
    y: number;
    width: number;
    color: string;
}

/** Width and height of a sprite in sprite pixels. */
export interface SpriteSize {
    width: number;
    height: number;
}

/** The shared palette of the desktop: a small fixed set, as an old graphics card would offer. */
export const DESKTOP_PALETTE: Readonly<Record<string, string>> = {
    k: '#0c0e1a', // outline
    n: '#262b44', // chip black
    w: '#f2e6c9', // cream
    g: '#b3b8cf', // light grey
    d: '#5b6285', // dark grey
    t: '#35c2b1', // teal
    T: '#1e7f78', // dark teal
    a: '#f2a541', // amber
    A: '#b86e1f', // dark amber
    y: '#f7d76a', // light amber
    r: '#e05a4f', // signal red
    R: '#9c3530', // dark red
    b: '#5c9ce6', // blue
    B: '#2c5aa0', // dark blue
    G: '#7fd17a', // display green
};

/** The size of a sprite. */
export function sprite_size(sprite: PixelSprite): SpriteSize {
    return { width: sprite.rows[0]?.length ?? 0, height: sprite.rows.length };
}

/** Merges each row's neighbouring same-colour pixels into runs, so a 16 x 16 icon draws with a few dozen rectangles. */
export function sprite_runs(sprite: PixelSprite): PixelRun[] {
    const runs: PixelRun[] = [];
    sprite.rows.forEach((row, y) => {
        let start = 0;
        for (let x = 1; x <= row.length; x++) {
            if (x < row.length && row[x] === row[start]) continue;
            const key = row[start] ?? '.';
            const color = sprite.palette[key];
            if (key !== '.' && color !== undefined) runs.push({ x: start, y, width: x - start, color });
            start = x;
        }
    });
    return runs;
}

/** Problems with a sprite's text (uneven rows, unknown characters); empty when it is well formed. */
export function sprite_problems(sprite: PixelSprite): string[] {
    const { width } = sprite_size(sprite);
    const problems: string[] = [];
    sprite.rows.forEach((row, y) => {
        if (row.length !== width) problems.push(`row ${y} has ${row.length} pixels, expected ${width}`);
        for (const key of row) if (key !== '.' && sprite.palette[key] === undefined) problems.push(`row ${y} uses unknown colour '${key}'`);
    });
    return problems;
}

/** A standalone SVG document of a sprite at a whole-number scale. */
export function sprite_svg(sprite: PixelSprite, scale: number): string {
    const { width, height } = sprite_size(sprite);
    const rects = sprite_runs(sprite).map(run => `<rect x="${run.x}" y="${run.y}" width="${run.width}" height="1" fill="${run.color}"/>`).join('');
    return `<svg xmlns="http://www.w3.org/2000/svg" width="${width * scale}" height="${height * scale}" viewBox="0 0 ${width} ${height}" shape-rendering="crispEdges">${rects}</svg>`;
}

/** A CSS `cursor` value drawing a sprite, with its hot spot in sprite pixels and a system fallback. */
export function sprite_cursor(sprite: PixelSprite, scale: number, hot_spot: { x: number; y: number }, fallback: string): string {
    return `url("data:image/svg+xml,${encodeURIComponent(sprite_svg(sprite, scale))}") ${hot_spot.x * scale} ${hot_spot.y * scale}, ${fallback}`;
}
