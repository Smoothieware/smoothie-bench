// Ours
import type { Item } from '@shared-types/generated';
import { read_preference, write_preference } from '../services/local_preferences';

/** A blank panel from the pile: what the plate is made of, before anything is written on it. */
export interface BlankPanel {
    id: string;
    name: string;
    /** Face colour. */
    face: string;
    /** Border colour, and the width of the border in canvas pixels. */
    edge: string;
    edge_px: number;
    /** Whether small screws sit in the corners. */
    has_screws: boolean;
}

/** A stencil: one lettering face. */
export interface Stencil {
    id: string;
    name: string;
    /** CSS font family stack. */
    family: string;
    weight: number;
    is_italic: boolean;
}

/** A pen: one ink. */
export interface Pen {
    id: string;
    name: string;
    colour: string;
}

/** How one bench's plate looks; its text is the bench's name. */
export interface PlateLook {
    panel_id: string;
    stencil_id: string;
    pen_id: string;
}

/** A look the player made and put on the pile of panels, to reuse on other benches. */
export interface SavedStyle extends PlateLook {
    id: string;
    name: string;
}

export const BLANK_PANELS: readonly BlankPanel[] = [
    { id: 'slate', name: 'Slate', face: '#20242b', edge: '#3a404b', edge_px: 4, has_screws: false },
    { id: 'birch', name: 'Birch plywood', face: '#c9a66b', edge: '#8d6e3c', edge_px: 6, has_screws: true },
    { id: 'steel', name: 'Brushed steel', face: '#9aa3ad', edge: '#5c646e', edge_px: 6, has_screws: true },
    { id: 'enamel', name: 'White enamel', face: '#eef0f2', edge: '#b8bec6', edge_px: 5, has_screws: true },
    { id: 'safety', name: 'Safety yellow', face: '#f2c230', edge: '#2a2a2a', edge_px: 8, has_screws: true },
    { id: 'board', name: 'Green circuit board', face: '#1f5a3a', edge: '#c9a24a', edge_px: 6, has_screws: true },
];

export const STENCILS: readonly Stencil[] = [
    { id: 'plain', name: 'Plain sans', family: 'sans-serif', weight: 400, is_italic: false },
    { id: 'block', name: 'Block capitals', family: 'Impact, "Arial Black", sans-serif', weight: 700, is_italic: false },
    { id: 'type', name: 'Typewriter', family: '"Courier New", monospace', weight: 700, is_italic: false },
    { id: 'serif', name: 'Workshop serif', family: 'Georgia, "Times New Roman", serif', weight: 700, is_italic: false },
    { id: 'hand', name: 'Hand lettering', family: '"Comic Sans MS", "Segoe Print", cursive', weight: 400, is_italic: true },
    { id: 'pixel', name: 'Pixel face', family: '"Press Start 2P", monospace', weight: 400, is_italic: false },
];

export const PENS: readonly Pen[] = [
    { id: 'chalk', name: 'Chalk', colour: '#e8eaed' },
    { id: 'black', name: 'Black marker', colour: '#15171b' },
    { id: 'red', name: 'Red marker', colour: '#c8322b' },
    { id: 'blue', name: 'Blue marker', colour: '#2a5fc4' },
    { id: 'green', name: 'Green marker', colour: '#2f9e57' },
    { id: 'gold', name: 'Gold paint', colour: '#d9a932' },
];

export const DEFAULT_LOOK: PlateLook = { panel_id: 'slate', stencil_id: 'plain', pen_id: 'chalk' };

const STYLES_KEY = 'workshop.plate_styles';

function is_record(value: unknown): value is Record<string, unknown> { return typeof value === 'object' && value !== null && !Array.isArray(value); }

/** Replaces any unknown id by the default, so a stale save never breaks the plate. */
export function sane_look(value: unknown): PlateLook {
    const source = is_record(value) ? value : {};
    const pick = (id: unknown, list: readonly { id: string }[], fallback: string): string => (typeof id === 'string' && list.some(entry => entry.id === id) ? id : fallback);
    return {
        panel_id: pick(source['panel_id'], BLANK_PANELS, DEFAULT_LOOK.panel_id),
        stencil_id: pick(source['stencil_id'], STENCILS, DEFAULT_LOOK.stencil_id),
        pen_id: pick(source['pen_id'], PENS, DEFAULT_LOOK.pen_id),
    };
}

export function same_look(a: PlateLook, b: PlateLook): boolean {
    return a.panel_id === b.panel_id && a.stencil_id === b.stencil_id && a.pen_id === b.pen_id;
}

export function panel_of(look: PlateLook): BlankPanel { return BLANK_PANELS.find(entry => entry.id === look.panel_id) ?? BLANK_PANELS[0]!; }
export function stencil_of(look: PlateLook): Stencil { return STENCILS.find(entry => entry.id === look.stencil_id) ?? STENCILS[0]!; }
export function pen_of(look: PlateLook): Pen { return PENS.find(entry => entry.id === look.pen_id) ?? PENS[0]!; }

/** The one entry of the pile that has this look, among the blank panels (the plain look of each) and the saved styles. */
export function pile_match(look: PlateLook, saved: readonly SavedStyle[]): string | null {
    const found = saved.find(style => same_look(style, look));
    if (found !== undefined) return found.id;
    return same_look(look, { ...DEFAULT_LOOK, panel_id: look.panel_id }) ? `blank:${look.panel_id}` : null;
}

/**
 * Puts the look on the pile of panels when no entry has it yet, named after its parts. Returns the new list, and
 * the same list when the look is already there.
 */
export function with_saved_look(saved: readonly SavedStyle[], look: PlateLook): SavedStyle[] {
    if (pile_match(look, saved) !== null) return [...saved];
    const name = `${panel_of(look).name}, ${stencil_of(look).name.toLowerCase()}, ${pen_of(look).name.toLowerCase()}`;
    let n = saved.length + 1;
    while (saved.some(style => style.id === `style-${n}`)) n += 1;
    return [...saved, { ...look, id: `style-${n}`, name }];
}

/** The catalogue id of a name plate. */
export const PLATE_ID = 'name_plate';

/** The look stored in a plate item's parameters; null for anything that is not a plate. */
export function look_of_item(item: Item): PlateLook | null {
    if (item.catalogue_id !== PLATE_ID) return null;
    const word = (key: string): string | undefined => { const value = item.params[key]; return typeof value === 'string' ? value : undefined; };
    return sane_look({ panel_id: word('plate_panel'), stencil_id: word('plate_stencil'), pen_id: word('plate_pen') });
}

export function load_styles(): SavedStyle[] {
    const stored = read_preference(STYLES_KEY, (value): value is unknown[] => Array.isArray(value)) ?? [];
    return stored.filter(is_record).map((entry, index) => ({ ...sane_look(entry), id: typeof entry['id'] === 'string' ? entry['id'] : `style-${index + 1}`, name: typeof entry['name'] === 'string' ? entry['name'] : `Style ${index + 1}` }));
}
export function save_styles(styles: readonly SavedStyle[]): void { write_preference(STYLES_KEY, styles); }
