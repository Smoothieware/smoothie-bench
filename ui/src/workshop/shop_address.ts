/** In-game web addresses of the pretend shop (plan 22: nothing leaves the machine). */
export const SHOP_HOST = 'robosprout.shop';

export type ShopView = 'browse' | 'orders' | 'wishlist' | 'wizard' | 'designs' | 'help';

/** What one address shows. */
export interface ShopPlace { view: ShopView; product_id: string | null; category: string | null }

export const SHOP_HOME: ShopPlace = { view: 'browse', product_id: null, category: null };

export function address_of(place: ShopPlace): string {
    if (place.view !== 'browse') return `${SHOP_HOST}/${place.view}`;
    if (place.product_id !== null) return `${SHOP_HOST}/product/${place.product_id}`;
    return place.category === null ? `${SHOP_HOST}/` : `${SHOP_HOST}/category/${encodeURIComponent(place.category)}`;
}

/** The place a typed address names, or null when the workshop has no such page. */
export function parse_address(text: string): ShopPlace | null {
    const [host, first = '', second = ''] = text.trim().replace(/^https?:\/\//, '').split('/');
    if (host !== SHOP_HOST) return null;
    if (first === '') return SHOP_HOME;
    if (first === 'product' && second !== '') return { ...SHOP_HOME, product_id: second };
    if (first === 'category' && second !== '') return { ...SHOP_HOME, category: decodeURIComponent(second) };
    if (first === 'orders' || first === 'wishlist' || first === 'wizard' || first === 'designs' || first === 'help') return { ...SHOP_HOME, view: first };
    return null;
}
