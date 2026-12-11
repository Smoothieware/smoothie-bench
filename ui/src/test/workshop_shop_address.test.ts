import { describe, expect, it } from 'vitest';
import { SHOP_HOME, address_of, parse_address } from '../workshop/shop_address';

describe('shop addresses', () => {
    it('round-trips every kind of page', () => {
        for (const place of [SHOP_HOME, { ...SHOP_HOME, view: 'orders' as const }, { ...SHOP_HOME, product_id: 'endmill_3mm' }, { ...SHOP_HOME, category: 'hand tools' }]) {
            expect(parse_address(address_of(place))).toEqual(place);
        }
    });
    it('has no page outside the shop', () => {
        expect(parse_address('example.com')).toBeNull();
        expect(parse_address('robosprout.shop/nothing')).toBeNull();
    });
});
