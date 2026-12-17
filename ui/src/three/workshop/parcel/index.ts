// External
import type * as THREE from 'three';

// Ours
import type { Item, ShopEntry } from '@shared-types/generated';
import { build_carton } from './carton';
import type { CartonStyle } from './faces';
import { build_crate, build_envelope, build_tube } from './others';

/** What a parcel's look is built from: its item (for the seed and contents) and its catalogue entry. */
export interface ParcelSource {
    item_id: string;
    catalogue_id: string;
    size_mm: readonly [number, number, number];
    mass_g: number;
    contents: number;
}

export function parcel_source(item: Item, entry: ShopEntry): ParcelSource {
    return { item_id: item.item_id, catalogue_id: entry.id, size_mm: entry.size_mm as [number, number, number], mass_g: entry.mass_g, contents: item.state.parcel_contents.length };
}

/** The style of carton for a parcel id, or null for the envelope, tube and crate. */
export function carton_style(catalogue_id: string): CartonStyle | null {
    if (catalogue_id === 'parcel_machine') return 'machine';
    if (catalogue_id === 'parcel_pallet') return 'pallet';
    if (['parcel_envelope', 'parcel_tube', 'parcel_crate'].includes(catalogue_id)) return null;
    return 'carton';
}

/** The 3D look of a sealed parcel: same seed, same dents, stickers and tape after every room rebuild. */
export function build_parcel_visual(source: ParcelSource): THREE.Group {
    const contents = source.contents > 1 ? `Workshop order, ${source.contents} items` : source.catalogue_id === 'parcel_machine' || source.catalogue_id === 'parcel_pallet' ? 'Machine tool' : 'Workshop order';
    const look = { seed: source.item_id, size_mm: source.size_mm, weight_kg: Math.max(0.2, source.mass_g / 1000), contents };
    const style = carton_style(source.catalogue_id);
    if (style !== null) return build_carton({ ...look, style }).group;
    if (source.catalogue_id === 'parcel_envelope') return build_envelope(look);
    if (source.catalogue_id === 'parcel_tube') return build_tube(look);
    return build_crate(look);
}
