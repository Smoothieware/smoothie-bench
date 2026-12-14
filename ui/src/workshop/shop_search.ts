// Ours
import type { ShopEntry, Support } from '@shared-types/generated';

/** What the shop list is narrowed by. */
export interface ShopFilter {
    /** Words; every word must appear in the name, tags, blurb or category (case ignored). */
    text: string;
    /** One category, or null for all. */
    category: string | null;
    /** Only items that behave for real (simulated or rule), or everything. */
    only_working: boolean;
    /** One subcategory, or absent for all. */
    subcategory?: string | null;
    /** Keys the owned machine provides (see `provided_keys`); entries needing other keys are hidden. Absent for no filter. */
    fits?: readonly string[] | null;
    /** Order of the results; relevance by default. */
    sort?: ShopSort;
}

/** How the list is ordered. */
export type ShopSort = 'relevance' | 'name' | 'size' | 'mass';

/** Whether two words are at most `limit` edits apart; two neighbouring letters swapped count as one edit. */
function within(a: string, b: string, limit: number): boolean {
    if (Math.abs(a.length - b.length) > limit) return false;
    let previous = Array.from({ length: b.length + 1 }, (_, index) => index);
    let before: number[] = [];
    for (let i = 1; i <= a.length; i += 1) {
        const row = [i];
        for (let j = 1; j <= b.length; j += 1) row.push(Math.min((previous[j] ?? 0) + 1, (row[j - 1] ?? 0) + 1, (previous[j - 1] ?? 0) + (a[i - 1] === b[j - 1] ? 0 : 1)));
        for (let j = 2; i > 1 && j <= b.length; j += 1) {
            if (a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) row[j] = Math.min(row[j] ?? 0, (before[j - 2] ?? 0) + 1);
        }
        before = previous;
        previous = row;
    }
    return (previous[b.length] ?? limit + 1) <= limit;
}

/** A word matches when it is inside the text, or (for words of 5 letters or more) one typo away from a word of it. */
function word_matches(word: string, haystack: string, tokens: readonly string[]): boolean {
    if (haystack.includes(word)) return true;
    return word.length >= 5 && tokens.some(token => token.length >= 4 && within(word, token, 1));
}

/** Keys of `compat` that the machine kinds provide. These are workshop-rule assumptions (plan 22), not measured data. */
export function provided_keys(machine_tags: readonly string[]): string[] {
    const keys = new Set<string>();
    const has = (tag: string): boolean => machine_tags.includes(tag);
    if (has('mill') || has('router')) { keys.add('collet:er11'); keys.add('holding:vise'); keys.add('holding:jaws'); keys.add('holding:clamp'); keys.add('bench:1500'); }
    if (has('fdm') || has('printer')) { keys.add('spool:1.75'); keys.add('spool:2.85'); keys.add('material:pla'); keys.add('material:petg'); keys.add('material:abs'); keys.add('nozzle:m6'); }
    return [...keys];
}

/** Support levels that behave as the workshop says (no looks-only or planned items). */
const WORKING: readonly Support[] = ['simulated', 'partial', 'rule'];

/** Short label of a support level for badges. */
export function support_label(support: Support): string {
    switch (support) {
        case 'simulated': return 'Simulated';
        case 'partial': return 'Partly simulated';
        case 'rule': return 'Rules only';
        case 'visual_only': return 'Looks only';
        case 'planned': return 'Planned';
    }
}

/** Entries that are for sale and match the filter, best matches (name starts with the first word) first. */
export function search_shop(entries: readonly ShopEntry[], filter: ShopFilter): ShopEntry[] {
    const words = filter.text.toLowerCase().split(/\s+/).filter(word => word !== '');
    const matches = entries.filter(entry => {
        if (!entry.for_sale) return false;
        if (filter.category !== null && entry.category !== filter.category) return false;
        if (filter.subcategory != null && entry.subcategory !== filter.subcategory) return false;
        if (filter.only_working && !WORKING.includes(entry.support)) return false;
        if (filter.fits != null) {
            const needs = entry.compat.filter(key => /^(collet|holding|spool|material|nozzle|bench):/.test(key));
            if (needs.length > 0 && !needs.some(key => filter.fits?.includes(key))) return false;
        }
        const haystack = `${entry.name} ${entry.category} ${entry.subcategory} ${entry.tags.join(' ')} ${entry.blurb}`.toLowerCase();
        const tokens = haystack.split(/[^a-z0-9.]+/);
        return words.every(word => word_matches(word, haystack, tokens));
    });
    if (filter.sort === 'name') return [...matches].sort((a, b) => a.name.localeCompare(b.name));
    if (filter.sort === 'size') return [...matches].sort((a, b) => a.size_mm[0] * a.size_mm[1] * a.size_mm[2] - b.size_mm[0] * b.size_mm[1] * b.size_mm[2]);
    if (filter.sort === 'mass') return [...matches].sort((a, b) => a.mass_g - b.mass_g);
    const first = words[0];
    if (first === undefined) return matches;
    return [...matches].sort((a, b) => relevance(a, first) - relevance(b, first) || a.name.localeCompare(b.name));
}

/** How well an entry answers a word, lowest first: the name's first word, any whole word of the name, a name word that starts with it, a tag or category word, a word buried inside a name word ("clamp" for "lamp"), anything else. */
function relevance(entry: ShopEntry, word: string): number {
    const name_words = entry.name.toLowerCase().split(/[^a-z0-9.]+/).filter(part => part !== '');
    if (name_words[0] === word) return 0;
    if (name_words.includes(word)) return 1;
    if (name_words.some(name_word => name_word.startsWith(word))) return 2;
    const side_words = `${entry.category} ${entry.subcategory} ${entry.tags.join(' ')}`.toLowerCase().split(/[^a-z0-9.]+/);
    if (side_words.includes(word)) return 3;
    return entry.name.toLowerCase().includes(word) ? 4 : 5;
}

/** The categories of the for-sale entries with their counts, largest first. */
export function shop_categories(entries: readonly ShopEntry[]): Array<{ category: string; count: number }> {
    const counts = new Map<string, number>();
    for (const entry of entries) if (entry.for_sale) counts.set(entry.category, (counts.get(entry.category) ?? 0) + 1);
    return [...counts].map(([category, count]) => ({ category, count })).sort((a, b) => b.count - a.count || a.category.localeCompare(b.category));
}

/** The subcategories of a category (or of everything) with their counts. */
export function shop_subcategories(entries: readonly ShopEntry[], category: string | null): Array<{ subcategory: string; count: number }> {
    const counts = new Map<string, number>();
    for (const entry of entries) if (entry.for_sale && (category === null || entry.category === category)) counts.set(entry.subcategory, (counts.get(entry.subcategory) ?? 0) + 1);
    return [...counts].map(([subcategory, count]) => ({ subcategory, count })).sort((a, b) => a.subcategory.localeCompare(b.subcategory));
}

/** Other for-sale entries of the same subcategory, for the product page. */
export function related(entries: readonly ShopEntry[], entry: ShopEntry, count = 4): ShopEntry[] {
    return entries.filter(other => other.for_sale && other.id !== entry.id && other.subcategory === entry.subcategory).slice(0, count);
}
