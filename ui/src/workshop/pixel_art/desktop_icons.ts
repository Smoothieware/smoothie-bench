/**
 * The desktop's icons, drawn on a 16 x 16 grid with a black outline and light falling from the top left.
 * Window and tray glyphs are 8 x 8 and use cream only, so they take the colour of the bar they sit on.
 */

// Ours
import { DESKTOP_PALETTE } from './sprite';
import type { PixelSprite } from './sprite';

/** A 16 x 16 icon in the shared palette. */
function icon(rows: string[]): PixelSprite {
    return { rows, palette: DESKTOP_PALETTE };
}

const shop = icon([
    '................',
    '................',
    '.kkkkkkkkkkkkkk.',
    '.krrwwrrwwrrwwk.',
    '.krrwwrrwwrrwwk.',
    '..kRRkkRRkkRRk..',
    '..kgggggggggdk..',
    '..kgkkkkgkkkdk..',
    '..kgkbbkgkakdk..',
    '..kgkbBkgkakdk..',
    '..kgkkkkgkykdk..',
    '..kggggggkakdk..',
    '..kggggggkakdk..',
    '..kkkkkkkkkkkk..',
    '................',
    '................',
]);

const control = icon([
    '................',
    '.kkkkkkkkkkkkkk.',
    '.kggggggggggggk.',
    '.kgkkkkkkkkkkdk.',
    '.kgkTTTTTTTTkdk.',
    '.kgkTtTTTTTTkdk.',
    '.kgkTtTTTaTTkdk.',
    '.kgkTtTTaTTTkdk.',
    '.kgkTtTaTTTTkdk.',
    '.kgkTtttttttkdk.',
    '.kgkkkkkkkkkkdk.',
    '.kddddddddddddk.',
    '.kkkkkkkkkkkkkk.',
    '......kddk......',
    '....kkkkkkkk....',
    '................',
]);

const inventory = icon([
    '................',
    '................',
    '..kkkkkkkkkkkk..',
    '..kyyyyywwyyyk..',
    '.kkkkkkkkkkkkkk.',
    '.kyaaaaawwaaaAk.',
    '.kyaaaaawwaaaAk.',
    '.kyaaaaaaaaaaAk.',
    '.kyaakkkkaaaaAk.',
    '.kyaakwwkaaaaAk.',
    '.kyaakkkkaaaaAk.',
    '.kyaaaaaaaaaaAk.',
    '.kAAAAAAAAAAAAk.',
    '.kkkkkkkkkkkkkk.',
    '................',
    '................',
]);

const camera = icon([
    '................',
    '................',
    '....kkkk........',
    '...kddddk.......',
    '.kkkkkkkkkkkkkk.',
    '.kggggggggggrgk.',
    '.kgggkkkkggggdk.',
    '.kggkbbbBkgggdk.',
    '.kggkbwbBkgggdk.',
    '.kggkbbBBkgggdk.',
    '.kgggkkkkggggdk.',
    '.kddddddddddddk.',
    '.kkkkkkkkkkkkkk.',
    '................',
    '................',
    '................',
]);

const simulation = icon([
    '................',
    '.......kk.......',
    '.....kkwwkk.....',
    '...kkwwwwwwkk...',
    '.kkwwwwwwwwwwkk.',
    '.kbkkwwwwwwkkTk.',
    '.kbbbkkwwkkTTTk.',
    '.kbbbbbkkTTTTTk.',
    '.kbbbbbbkTTTTTk.',
    '.kbbbbbbkTTTTTk.',
    '.kbbbbbbkTTTTTk.',
    '.kkbbbbbkTTTTkk.',
    '...kkbbbkTTkk...',
    '.....kkbkkk.....',
    '.......kk.......',
    '................',
]);

const builder = icon([
    '................',
    '..........kk.kk.',
    '.........kgk.kgk',
    '.........kgkkkgk',
    '........kggggggk',
    '.......kggggddk.',
    '......kgggddkk..',
    '.....kgggdk.....',
    '....kgggdk......',
    '...kaaaAk.......',
    '..kaaaAk........',
    '.kaaaAk.........',
    'kaaAAk..........',
    'kaAAk...........',
    '.kkk............',
    '................',
]);

const boards = icon([
    '................',
    '...gg..gg..gg...',
    '..kkkkkkkkkkkk..',
    '..kgnnnnnnnnnk..',
    'ggknnnnnnnnnnkgg',
    '..knnnnnnnnnnk..',
    '..knnttttttnnk..',
    'ggknntTTTTtnnkgg',
    '..knntTTTTtnnk..',
    'ggknnttttttnnkgg',
    '..knnnnnnnnnnk..',
    '..knnnnnnnnnnk..',
    '..kkkkkkkkkkkk..',
    '...gg..gg..gg...',
    '................',
    '................',
]);

const recordings = icon([
    '................',
    '................',
    '.kkkkkkkkkkkkkk.',
    '.kddddddddddddk.',
    '.kdwwwwwwwwwwdk.',
    '.kdwrrrrrrrrwdk.',
    '.kdwkkwwwwkkwdk.',
    '.kdkggkwwkggkdk.',
    '.kdwkkwwwwkkwdk.',
    '.kdwwwwwwwwwwdk.',
    '.kddddddddddddk.',
    '.kdddkkkkkkdddk.',
    '.kddkggggggkddk.',
    '.kkkkkkkkkkkkkk.',
    '................',
    '................',
]);

const settings = icon([
    '................',
    '......kkkk......',
    '..kk..kggk..kk..',
    '..kgkkggggkkdk..',
    '...kggggggggk...',
    '..kgggkkkkgddk..',
    'kkkggk....kddkkk',
    'kgggk......kdddk',
    'kggdk......kdddk',
    'kkkgdk....kddkkk',
    '..kgddkkkkdddk..',
    '...kddddddddk...',
    '..kdkkddddkkdk..',
    '..kk..kddk..kk..',
    '......kkkk......',
    '................',
]);

const feeds = icon([
    '......kkkk......',
    '......kggk......',
    '......kgdk......',
    '......kgdk......',
    '......kgdk......',
    '.....kkkkkk.....',
    '......kwgk......',
    '..dd..kgwk..dd..',
    '......kwgk......',
    '...dd.kgwk.dd...',
    '......kwgk......',
    '......kkkk......',
    '...a.......a....',
    '.kkkkkkkkkkkkkk.',
    '.kgggggggggggdk.',
    '.kkkkkkkkkkkkkk.',
]);

const notes = icon([
    '................',
    '...k.k.k.k.k....',
    '..kkkkkkkkkkkk..',
    '..kwwwwwwwwwgk..',
    '..kwbbbbbbbwgk..',
    '..kwwwwwwwwwgk..',
    '..kwbbbbbbwwgk..',
    '..kwwwwwwwwwgk..',
    '..kwbbbbbbbwgk..',
    '..kwwwwwwwwwgk..',
    '..kwbbbbwwwwgk..',
    '..kwwwwwwwwwgk..',
    '..kwwwwwwwwkkk..',
    '..kgggggggkgk...',
    '..kkkkkkkkkk....',
    '................',
]);

const calculator = icon([
    '................',
    '...kkkkkkkkkk...',
    '...kddddddddk...',
    '...kdkkkkkkdk...',
    '...kdkGGGGkdk...',
    '...kdkkkkkkdk...',
    '...kddddddddk...',
    '...kdwdwdwdak...',
    '...kddddddddk...',
    '...kdwdwdwdak...',
    '...kddddddddk...',
    '...kdwdwdwdrk...',
    '...kddddddddk...',
    '...kkkkkkkkkk...',
    '................',
    '................',
]);

/** The bench mark on the start button. */
export const BENCH_LOGO = icon([
    '................',
    '..kkkkkkkkkkkk..',
    '.kttttttttttttk.',
    '.kttwwwwwwwwtTk.',
    '.ktwwttttttttTk.',
    '.ktwwttttttttTk.',
    '.kttwwwwwwwttTk.',
    '.kttttttttwwtTk.',
    '.kttttttttwwtTk.',
    '.ktwwwwwwwwttTk.',
    '.kTTTTTTTTTTTTk.',
    '..kkkkkkkkkkkk..',
    '................',
    '................',
    '................',
    '................',
]);
/** Three machines on one screen: a lamp and a bar each. */
const monitor = icon([
    '................',
    '.kkkkkkkkkkkkkk.',
    '.kwwwwwwwwwwwwk.',
    '.kwrrkgggggggwk.',
    '.kwrrkgggkkkkwk.',
    '.kwwwwwwwwwwwwk.',
    '.kwyykggggggkwk.',
    '.kwyykggggkkkwk.',
    '.kwwwwwwwwwwwwk.',
    '.kwbbkgggggggwk.',
    '.kwbbkgkkkkkkwk.',
    '.kwwwwwwwwwwwwk.',
    '.kkkkkkkkkkkkkk.',
    '......kddk......',
    '....kkkkkkkk....',
    '................',
]);

/** The icon of each app id; apps without their own art use the notes page. */
export const APP_ICONS: Readonly<Record<string, PixelSprite>> = {
    browser: shop,
    control,
    monitor,
    inventory,
    camera,
    simulation,
    builder,
    boards,
    recordings,
    settings,
    feeds,
    notes,
    calculator,
};

/** The icon of an app. */
export function app_icon(id: string): PixelSprite {
    return APP_ICONS[id] ?? notes;
}

/** An 8 x 8 cream glyph. */
function glyph(rows: string[]): PixelSprite {
    return { rows, palette: { w: DESKTOP_PALETTE.w ?? '#f2e6c9' } };
}

/** Window-control and tray glyphs. */
export const GLYPHS = {
    minimise: glyph(['........', '........', '........', '........', '........', '.wwwwww.', '.wwwwww.', '........']),
    maximise: glyph(['.wwwwww.', '.wwwwww.', '.w....w.', '.w....w.', '.w....w.', '.wwwwww.', '........', '........']),
    restore: glyph(['...wwwww', '...wwwww', '.wwwww.w', '.wwwww.w', '.w...www', '.w...w..', '.wwwww..', '........']),
    close: glyph(['........', '.ww..ww.', '..wwww..', '...ww...', '..wwww..', '.ww..ww.', '........', '........']),
    speaker: glyph(['...w....', '..ww..w.', 'wwww...w', 'wwww.w.w', 'wwww.w.w', 'wwww...w', '..ww..w.', '...w....']),
    network: glyph(['......w.', '......w.', '....w.w.', '....w.w.', '..w.w.w.', '..w.w.w.', 'w.w.w.w.', 'w.w.w.w.']),
    grip: glyph(['........', '......w.', '........', '....w.w.', '........', '..w.w.w.', '........', '........']),
} as const;

/** The mouse pointer on the desktop. */
export const ARROW_CURSOR: PixelSprite = {
    palette: DESKTOP_PALETTE,
    rows: [
        'k..........',
        'kk.........',
        'kwk........',
        'kwwk.......',
        'kwwwk......',
        'kwwwwk.....',
        'kwwwwwk....',
        'kwwwwwwk...',
        'kwwwwwwwk..',
        'kwwwwwwwwk.',
        'kwwwwwkkkkk',
        'kwwkwwk....',
        'kwk.kwwk...',
        'kk..kwwk...',
        'k....kwwk..',
        '.....kkk...',
    ],
};

/** The pointer over things that can be clicked. */
export const HAND_CURSOR: PixelSprite = {
    palette: DESKTOP_PALETTE,
    rows: [
        '.....kk.......',
        '....kwwk......',
        '....kwwk......',
        '....kwwk......',
        '....kwwkkk....',
        '....kwwkwwkk..',
        '.kk.kwwkwwkwwk',
        'kwwkkwwwwwwwwk',
        'kwwwkwwwwwwwwk',
        '.kwwwwwwwwwwwk',
        '..kwwwwwwwwwwk',
        '..kwwwwwwwwwk.',
        '...kwwwwwwwwk.',
        '....kwwwwwwk..',
        '....kwwwwwwk..',
        '....kkkkkkkk..',
    ],
};
