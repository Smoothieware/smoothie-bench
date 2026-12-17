/** The pointer is the player's hand: each is a small drawing with its hot spot, so what a click does shows before it. */
const SKIN = '#ffd9b0';
const LINE = '#3a2413';

function cursor(body: string, x: number, y: number, fallback: string): string {
    const svg = `<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32' viewBox='0 0 32 32' fill='${SKIN}' stroke='${LINE}' stroke-width='1.6' stroke-linejoin='round' stroke-linecap='round'>${body}</svg>`;
    return `url("data:image/svg+xml,${encodeURIComponent(svg)}") ${x} ${y}, ${fallback}`;
}

export const CURSORS = {
    /** Open hand: this can be picked up. */
    grab: cursor("<path d='M9 28c-3-5-6-8-6-11 0-2 3-2 4 0l2 3V8c0-2.5 3.5-2.5 3.5 0v7V5c0-2.5 3.5-2.5 3.5 0v10V7c0-2.5 3.5-2.5 3.5 0v9v-5c0-2.5 3.5-2.5 3.5 0v9c0 4-2 6-3 8z'/>", 14, 14, 'grab'),
    /** Fist: carrying it. */
    grabbing: cursor("<path d='M9 28c-2-4-5-6-5-10 0-3 4-3 4-1v-4c0-2.5 4-2.5 4 0c0-2.5 4-2.5 4 0c0-2.5 4-2.5 4 0c0-2 4-2 4 1v7c0 3-2 5-3 7z'/>", 14, 16, 'grabbing'),
    /** The current target cannot take the held item. */
    blocked: cursor("<path d='M9 28c-2-4-5-6-5-10 0-3 4-3 4-1v-5c0-3 4-3 4 0c0-3 4-3 4 0v9z'/><circle cx='21' cy='11' r='9' fill='#fff4d6' stroke='#9d1717' stroke-width='3'/><path d='M15 5l12 12' stroke='#9d1717' stroke-width='3'/>", 14, 16, 'not-allowed'),
    /** Pointing finger: press this. */
    point: cursor("<path d='M10 29c-3-5-6-8-6-10 0-2 3-2 4 0l2 2V4c0-3 4-3 4 0v10c0-2.5 3.5-2.5 3.5 0c0-2.5 3.5-2 3.5 .5c0-2.5 3.5-2 3.5 .5v7c0 3-1 5-2 7z'/>", 12, 2, 'pointer'),
    /** Magnifier: step up closer. */
    look: cursor("<circle cx='13' cy='13' r='9' fill='#cfe8ff' fill-opacity='.75'/><path d='M20 20l8 8' stroke-width='4.5'/><path d='M9 13h8M13 9v8' fill='none'/>", 13, 13, 'zoom-in'),
} as const;
