/** Surface colour per material id prefix (stock reads as the material it is made of). */
const MATERIAL_COLORS: readonly (readonly [string, number])[] = [
    ['aluminium', 0xb8c0c8],
    ['steel', 0x7d8590],
    ['brass', 0xc9a64a],

    ['aluminum', 0xb8c0c8],
    ['pla', 0xe8e4d8],
    ['abs', 0xd9d2c5],
    ['petg', 0x9fd3d8],
];

/** Stock identifiers include hardwood_oak as well as generic wood. */
export function is_wood(id: string): boolean {
    return /^(hardwood|softwood|plywood|wood)(?:_|$)/i.test(id);
}

/** Colour used for a material the table does not know. */
export const DEFAULT_MATERIAL_COLOR = 0xa9b4bf;

/** Colour of the first material present in a workpiece. */
export function material_color(material_ids: readonly string[]): number {
    const id = (material_ids[0] ?? '').toLowerCase();
    if (is_wood(id)) return 0xc59a63;
    return MATERIAL_COLORS.find(([prefix]) => id.startsWith(prefix))?.[1] ?? DEFAULT_MATERIAL_COLOR;
}
