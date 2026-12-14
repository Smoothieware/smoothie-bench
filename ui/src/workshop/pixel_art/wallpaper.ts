/**
 * The desktop wallpaper: a dusk sky over a workbench with a milling machine and a 3D printer, at 320 x 200 pixels.
 *
 * The sky is drawn the way a 16-colour card would: flat bands with a two-row checkerboard dither between them instead
 * of a smooth gradient. Everything is plain rectangles in wallpaper pixels, drawn by DesktopWallpaper.vue.
 */

/** One filled rectangle; `dither` fills only every other pixel, in a checkerboard. */
export interface WallpaperShape {
    x: number;
    y: number;
    width: number;
    height: number;
    color: string;
    dither?: boolean;
}

/** Wallpaper size in its own pixels. */
export const WALLPAPER_SIZE = { width: 320, height: 200 } as const;

/** Sky colours from the top down to the horizon. */
const SKY = ['#121630', '#171c3c', '#1d2349', '#252b57', '#313363', '#433b6c', '#5a4471', '#764e72', '#93596d', '#b06566', '#c9775f'];
/** Where the bench top meets the sky. */
const HORIZON = 150;
/** Silhouette colour of the bench and the machines. */
const SHADOW = '#0d1024';
/** Rim light on the silhouettes, from the sky behind them. */
const RIM = '#2a2d52';

/** The banded, dithered sky. */
function sky(): WallpaperShape[] {
    const band = Math.ceil(HORIZON / SKY.length);
    const shapes: WallpaperShape[] = [];
    SKY.forEach((color, index) => {
        shapes.push({ x: 0, y: index * band, width: WALLPAPER_SIZE.width, height: band, color });
        const next = SKY[index + 1];
        if (next !== undefined) shapes.push({ x: 0, y: (index + 1) * band - 2, width: WALLPAPER_SIZE.width, height: 2, color: next, dither: true });
    });
    return shapes;
}

/** Fixed stars in the upper sky (a fixed list, so the wallpaper is the same every time). */
function stars(): WallpaperShape[] {
    const points = [[14, 9], [41, 22], [63, 6], [88, 31], [117, 14], [139, 40], [158, 8], [183, 27], [205, 12], [231, 35], [252, 19], [279, 7], [301, 29], [72, 48], [196, 52], [24, 58], [312, 50], [128, 61]];
    return points.map(([x, y], index) => ({ x: x ?? 0, y: y ?? 0, width: 1, height: 1, color: index % 4 === 0 ? '#f7d76a' : '#b3b8cf' }));
}

/** A pixel moon: rows of a disc, with a darker crescent. */
function moon(cx: number, cy: number, radius: number): WallpaperShape[] {
    const shapes: WallpaperShape[] = [];
    for (let dy = -radius; dy <= radius; dy++) {
        const half = Math.round(Math.sqrt(radius * radius - dy * dy));
        shapes.push({ x: cx - half, y: cy + dy, width: half * 2, height: 1, color: '#f2e6c9' });
        const shade = Math.round(half * 0.45);
        if (dy > -radius + 2) shapes.push({ x: cx + half - shade, y: cy + dy, width: shade, height: 1, color: '#d9c9a8' });
    }
    shapes.push({ x: cx - 3, y: cy - 2, width: 3, height: 2, color: '#d9c9a8' }, { x: cx + 1, y: cy + 3, width: 2, height: 2, color: '#d9c9a8' });
    return shapes;
}

/** A small benchtop milling machine, standing on the bench at `left`. */
function mill(left: number): WallpaperShape[] {
    const base = HORIZON;
    return [
        { x: left + 26, y: base - 66, width: 12, height: 66, color: SHADOW }, // column
        { x: left + 26, y: base - 66, width: 1, height: 66, color: RIM },
        { x: left + 4, y: base - 62, width: 30, height: 16, color: SHADOW }, // head
        { x: left + 4, y: base - 62, width: 30, height: 1, color: RIM },
        { x: left + 32, y: base - 74, width: 8, height: 10, color: SHADOW }, // motor
        { x: left + 32, y: base - 74, width: 8, height: 1, color: RIM },
        { x: left + 14, y: base - 46, width: 8, height: 10, color: SHADOW }, // spindle
        { x: left + 17, y: base - 36, width: 2, height: 7, color: SHADOW }, // cutter
        { x: left + 0, y: base - 20, width: 40, height: 6, color: SHADOW }, // table
        { x: left + 0, y: base - 20, width: 40, height: 1, color: RIM },
        { x: left + 10, y: base - 26, width: 14, height: 6, color: SHADOW }, // vise
        { x: left + 6, y: base - 14, width: 36, height: 14, color: SHADOW }, // saddle and base
        { x: left + 29, y: base - 58, width: 2, height: 2, color: '#7fd17a' }, // power light
        { x: left + 17, y: base - 29, width: 2, height: 1, color: '#f2a541' }, // a spark at the cutter
    ];
}

/** A small 3D printer frame with its gantry, standing on the bench at `left`. */
function printer(left: number): WallpaperShape[] {
    const base = HORIZON;
    return [
        { x: left, y: base - 40, width: 4, height: 40, color: SHADOW }, // left upright
        { x: left + 34, y: base - 40, width: 4, height: 40, color: SHADOW }, // right upright
        { x: left, y: base - 42, width: 38, height: 4, color: SHADOW }, // top bar
        { x: left, y: base - 42, width: 38, height: 1, color: RIM },
        { x: left + 4, y: base - 26, width: 30, height: 2, color: SHADOW }, // gantry
        { x: left + 15, y: base - 30, width: 7, height: 9, color: SHADOW }, // hot end
        { x: left + 6, y: base - 8, width: 26, height: 3, color: SHADOW }, // bed
        { x: left + 14, y: base - 14, width: 10, height: 6, color: SHADOW }, // a part on the bed
        { x: left - 4, y: base - 5, width: 46, height: 5, color: SHADOW }, // base
        { x: left + 28, y: base - 4, width: 6, height: 2, color: '#35c2b1' }, // screen
    ];
}

/** The bench: top, front rail, legs, a low shelf with a toolbox and a crate, and the floor. */
function bench(): WallpaperShape[] {
    const top = HORIZON;
    const shelf = 186;
    return [
        { x: 0, y: top + 3, width: WALLPAPER_SIZE.width, height: WALLPAPER_SIZE.height - top - 3, color: '#0a0c1c' }, // floor in shadow
        { x: 0, y: top, width: WALLPAPER_SIZE.width, height: 3, color: '#3a3159' }, // top
        { x: 0, y: top, width: WALLPAPER_SIZE.width, height: 1, color: '#5a4471' },
        { x: 0, y: top + 3, width: WALLPAPER_SIZE.width, height: 7, color: '#1a1c38' }, // front rail
        { x: 0, y: top + 3, width: WALLPAPER_SIZE.width, height: 1, color: '#25284a' },
        { x: 0, y: top + 9, width: WALLPAPER_SIZE.width, height: 1, color: SHADOW },
        { x: 0, y: top + 10, width: WALLPAPER_SIZE.width, height: 2, color: '#1a1c38', dither: true },
        ...[[8, 10], [154, 10], [302, 10]].map(([x, width]) => ({ x: x ?? 0, y: top + 10, width: width ?? 0, height: shelf - top - 10, color: '#15172f' })), // legs
        ...[8, 154, 302].map(x => ({ x, y: top + 10, width: 1, height: shelf - top - 10, color: '#23264a' })),
        { x: 0, y: shelf, width: WALLPAPER_SIZE.width, height: 3, color: '#1f2142' }, // shelf
        { x: 0, y: shelf, width: WALLPAPER_SIZE.width, height: 1, color: '#2e3160' },
        { x: 222, y: shelf - 14, width: 46, height: 14, color: '#4a2430' }, // toolbox
        { x: 222, y: shelf - 14, width: 46, height: 1, color: '#7a3a3f' },
        { x: 222, y: shelf - 9, width: 46, height: 1, color: '#2a1520' },
        { x: 238, y: shelf - 18, width: 14, height: 2, color: '#4a2430' },
        { x: 238, y: shelf - 17, width: 2, height: 3, color: '#4a2430' },
        { x: 250, y: shelf - 17, width: 2, height: 3, color: '#4a2430' },
        { x: 243, y: shelf - 8, width: 4, height: 2, color: '#b3b8cf' }, // latch
        { x: 30, y: shelf - 16, width: 34, height: 16, color: '#2c2340' }, // crate
        { x: 30, y: shelf - 16, width: 34, height: 1, color: '#43365c' },
        { x: 30, y: shelf - 8, width: 34, height: 1, color: '#1c162b' },
        { x: 46, y: shelf - 16, width: 1, height: 16, color: '#1c162b' },
        { x: 70, y: shelf - 6, width: 18, height: 6, color: '#252a4a' }, // spare stock
        { x: 70, y: shelf - 6, width: 18, height: 1, color: '#5b6285' },
    ];
}

/** Every shape of the wallpaper, back to front. */
export function wallpaper_shapes(): WallpaperShape[] {
    return [...sky(), ...stars(), ...moon(262, 38, 11), ...bench(), ...printer(86), ...mill(196)];
}
