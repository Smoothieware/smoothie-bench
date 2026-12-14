import { describe, expect, it } from 'vitest';
import type { ShopEntry } from '@shared-types/generated';
import { provided_keys, related, search_shop, shop_categories, shop_subcategories, support_label } from '../workshop/shop_search';

function entry(id: string, name: string, category: string, extra: Partial<ShopEntry> = {}): ShopEntry {
    return {
        id, name, category, subcategory: '', blurb: '', tags: [], kind: 'tool', size_mm: [1, 1, 1], mass_g: 1, allowed: { surface: true, wall: false, drawer: true, floor: false, machine_mount: false },
        support: 'simulated', warning: null, compat: [], machine: null, material: null, visual: { shape: 'box', accent: 0 }, for_sale: true, stackable: false, bundle: [], is_machine: false, is_computer: false, ...extra,
    } as unknown as ShopEntry;
}

describe('search_shop', () => {
    const list = [entry('a', '3 mm end mill', 'cutters', { tags: ['milling'] }), entry('b', 'Vise', 'holding'), entry('c', 'Planned thing', 'cutters', { for_sale: false }), entry('d', 'Mill vise jaws', 'holding', { support: 'visual_only' })];
    it('hides items that are not for sale', () => expect(search_shop(list, { text: '', category: null, only_working: false }).map(e => e.id)).toEqual(['a', 'b', 'd']));
    it('needs every word and ranks names that start with the first word', () => {
        expect(search_shop(list, { text: 'vise', category: null, only_working: false }).map(e => e.id)).toEqual(['b', 'd']);
        expect(search_shop(list, { text: 'mill vise', category: null, only_working: false }).map(e => e.id)).toEqual(['d']);
        expect(search_shop(list, { text: 'milling', category: null, only_working: false }).map(e => e.id)).toEqual(['a']);
    });
    it('puts whole-word matches first and words that merely contain the text last', () => {
        const lamps = [
            entry('clamp', 'C-clamp 100 mm', 'holding'),
            entry('tagged', 'Radio', 'furniture', { tags: ['lamp'] }),
            entry('lampshade', 'Lampshade', 'furniture'),
            entry('desk', 'Swing-arm lamp', 'furniture'),
            entry('gooseneck', 'Gooseneck lamp', 'furniture'),
            entry('mill', 'Mill clamps', 'holding'),
        ];
        expect(search_shop(lamps, { text: 'lamp', category: null, only_working: false }).map(e => e.id)).toEqual(['gooseneck', 'desk', 'lampshade', 'tagged', 'clamp', 'mill']);
    });
    it('filters by category and by working support', () => {
        expect(search_shop(list, { text: '', category: 'holding', only_working: true }).map(e => e.id)).toEqual(['b']);
    });
    it('counts categories', () => expect(shop_categories(list)).toEqual([{ category: 'holding', count: 2 }, { category: 'cutters', count: 1 }]));
    it('names every support level', () => expect(support_label('visual_only')).toBe('Looks only'));
    it('tolerates one typo in a long word but not in a short one', () => {
        expect(search_shop(list, { text: 'milling', category: null, only_working: false }).length).toBe(1);
        expect(search_shop(list, { text: 'millling', category: null, only_working: false }).map(e => e.id)).toEqual(['a']);
        expect(search_shop(list, { text: 'viss', category: null, only_working: false })).toEqual([]);
    });
    it('counts two swapped letters as one typo', () => {
        const target = list[0];
        const word = target?.name.toLowerCase().split(' ').find(part => part.length >= 5) ?? '';
        const swapped = word.slice(0, -3) + word.charAt(word.length - 2) + word.charAt(word.length - 3) + word.slice(-1);
        expect(search_shop(list, { text: swapped, category: null, only_working: false }).map(e => e.id)).toContain(target?.id);
    });
    it('sorts by name, size and mass', () => {
        const sized = [entry('x', 'Zed', 'c', { mass_g: 5, size_mm: [9, 9, 9] }), entry('y', 'Alpha', 'c', { mass_g: 9, size_mm: [1, 1, 1] })];
        expect(search_shop(sized, { text: '', category: null, only_working: false, sort: 'name' }).map(e => e.id)).toEqual(['y', 'x']);
        expect(search_shop(sized, { text: '', category: null, only_working: false, sort: 'size' }).map(e => e.id)).toEqual(['y', 'x']);
        expect(search_shop(sized, { text: '', category: null, only_working: false, sort: 'mass' }).map(e => e.id)).toEqual(['x', 'y']);
    });
    it('hides items whose compatibility the owned machine does not provide', () => {
        const parts = [entry('er', 'Collet', 'c', { compat: ['collet:er11'] }), entry('sp', 'Spool', 'c', { compat: ['spool:1.75'] }), entry('any', 'Anything', 'c')];
        const ids = (tags: string[]): string[] => search_shop(parts, { text: '', category: null, only_working: false, fits: provided_keys(tags) }).map(e => e.id);
        expect(ids(['mill'])).toEqual(['er', 'any']);
        expect(ids(['fdm'])).toEqual(['sp', 'any']);
    });
    it('lists subcategories and related items', () => {
        const two = [entry('p', 'P', 'c', { subcategory: 's' }), entry('q', 'Q', 'c', { subcategory: 's' }), entry('r', 'R', 'c', { subcategory: 't' })];
        expect(shop_subcategories(two, 'c')).toEqual([{ subcategory: 's', count: 2 }, { subcategory: 't', count: 1 }]);
        expect(related(two, two[0] as ShopEntry).map(e => e.id)).toEqual(['q']);
    });
});
