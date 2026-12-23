// Ours
import type { Item, MaterialView, ShopEntry, WorkpieceCreate } from '@shared-types/generated';
import type { StockRequest } from '../services/WorkpieceService';

/** Material the workpiece gets when the catalogue entry's material is not in the simulator's table, so the workpiece still exists. */
export const FALLBACK_MATERIAL = 'aluminum_6061';

/** The workpiece id a workshop stock item gets in a session (stable, so a second placement finds the first). */
export function workpiece_id_of(item_id: string): string { return `wk_${item_id}`; }

/** Gap left between the resting tool and stock that is put beside it. */
const BESIDE_TOOL_MM = 10;

/**
 * Where the box's corner goes in the part frame. It is centred under where the tool stood at power-on, unless the tool
 * rests lower than the stock is tall: then the box goes beside it, so homing does not start inside the material. Stock too
 * wide to fit there still goes beside, overhanging the cutter's reach: homing moves the tool away from that side.
 */
function stock_origin(size: readonly [number, number, number], reach: readonly [number, number, number]): [number, number, number] {
    const [x, y, z] = reach;
    const is_beside = z < size[2];
    return [is_beside ? x + BESIDE_TOOL_MM : x - size[0] / 2, y - size[1] / 2, 0];
}

/** The simulator request for a stock item: a box (or an upright cylinder for round stock) of its catalogue size, its material when known, on the table within reach of the tool. */
export function workpiece_request(item_id: string, name: string, entry: ShopEntry, materials: readonly MaterialView[], reach: readonly [number, number, number] | null = null, centre_on_mount = false): { body: StockRequest; material_note: string | null; placement_note: string | null } {
    const wanted = entry.material ?? FALLBACK_MATERIAL;
    const known = materials.some(material => material.id === wanted);
    const [x, y, z] = entry.size_mm;
    const shape: WorkpieceCreate['shape'] = entry.id === 'lathe_bar_hex_bar_24_mm'
        ? { kind: 'extrusion', height_mm: z, points_mm: [[x / 4, 0], [3 * x / 4, 0], [x, y / 2], [3 * x / 4, y], [x / 4, y], [0, y / 2]] }
        : entry.visual?.shape === 'tube' && entry.bore_mm !== null
        ? { kind: 'tube', outer_diameter_mm: x, inner_diameter_mm: entry.bore_mm, length_mm: z, axis: 'z' }
        : entry.visual?.shape === 'cylinder' ? { kind: 'cylinder', diameter_mm: x, length_mm: z, axis: 'z' } : { kind: 'box', size_mm: [x, y, z] };
    const body: StockRequest = {
        id: workpiece_id_of(item_id), name, shape,
        origin_in_machine_mm: centre_on_mount ? [-x / 2, -y / 2, 0] : reach === null ? [0, 0, 0] : stock_origin(entry.size_mm, reach), material: known ? wanted : FALLBACK_MATERIAL, resolution_mode: 'inherit', rotation_deg: [0, 0, 0],
    };
    // The tool rests mid-travel on these machines, so its x is also the travel left on the far side.
    const overhangs = !centre_on_mount && reach !== null && reach[2] < entry.size_mm[2] && entry.size_mm[0] + BESIDE_TOOL_MM > reach[0];
    return {
        body, material_note: known ? null : `The simulator has no ${wanted}; ${FALLBACK_MATERIAL} is used instead.`,
        placement_note: overhangs ? 'It stands beside the resting tool so homing does not cut into it; part of it is beyond the cutter\'s reach.' : null,
    };
}

/** Where stock or a tool goes on a machine: the middle of the work area for stock and holders, the spindle for a tool. */
export function mount_for(kind: ShopEntry['kind'], machine_size_mm: readonly [number, number, number], compat: readonly string[] = [], tags: readonly string[] = [], free_lane = 0): { work_area: { x_mm: number; y_mm: number; yaw_deg: number } } | 'tool_mount' | 'spool' | { feeder: { lane: number } } | null {
    if (tags.includes('nozzle')) return 'tool_mount';
    if (tags.includes('feeder')) return { feeder: { lane: free_lane } };
    if (kind === 'consumable') return compat.some(key => key.startsWith('spool:')) ? 'spool' : compat.includes('holder:pen') ? 'tool_mount' : null;
    if (kind === 'tool' && !tags.includes('tool_setter')) return 'tool_mount';
    if (kind === 'stock' || kind === 'workholding' || tags.includes('pcb') || tags.includes('tool_setter')) return { work_area: { x_mm: machine_size_mm[0] / 2, y_mm: machine_size_mm[1] / 2, yaw_deg: 0 } };
    return null;
}

/** A part printed here: its measured size, material, and where its box stood on the build plate. */
export interface PrintedShape { size_mm: [number, number, number]; material: string; corner_mm: [number, number, number] }

/** The printed shape an item carries, or null for bought stock. */
export function printed_shape(item: Pick<Item, 'size_mm' | 'params'>): PrintedShape | null {
    const { material, print_x_mm: x, print_y_mm: y, print_z_mm: z } = item.params;
    if (item.size_mm === null || typeof material !== 'string' || typeof x !== 'number' || typeof y !== 'number' || typeof z !== 'number') return null;
    return { size_mm: item.size_mm, material, corner_mm: [x, y, z] };
}

/** The id of a printer's build plate, both as a saved part and (with the `wk_` prefix) as a workpiece. */
export function plate_id_of(machine_item_id: string): string { return `build_${machine_item_id}`; }

/** A printer owns its build plate. Only loose workshop stock must still be mounted to be drawn. */
export function requires_mounted_stock(piece_id: string, machine_id: string): boolean {
    return piece_id.startsWith('wk_') && piece_id !== workpiece_id_of(plate_id_of(machine_id));
}

/** What a plotter's holder should draw with, from the pen clipped into it. */
export function pen_load(pen: { name: string; entry: ShopEntry | undefined } | null): { tool_id: string | null; note: string } {
    if (pen === null) return { tool_id: null, note: 'The pen holder is empty: clip a pen in before drawing.' };
    const tool_id = pen.entry?.sim_tool ?? null;
    return tool_id === null
        ? { tool_id, note: `The simulator has no model of the ${pen.name}, so it will not draw.` }
        : { tool_id, note: `${pen.name} is in the pen holder.` };
}

/** The lathe grips the bar in the spindle and the cutter in the tool post. */
export function spindle_load(cutter: { name: string; entry: ShopEntry | undefined } | null, turning = false): { tool_id: string | null; note: string } {
    if (turning && cutter === null) return { tool_id: null, note: 'The tool post is empty. Fit a turning tool before cutting.' };
    if (cutter === null) return { tool_id: null, note: 'The spindle is empty: put a cutting tool on the machine before cutting.' };
    const tool_id = cutter.entry?.sim_tool ?? null;
    if (tool_id && turning) return { tool_id, note: `Fitted ${cutter.name} to the tool post.` };
    return tool_id === null
        ? { tool_id, note: `The simulator has no model of the ${cutter.name}, so it will not cut.` }
        : { tool_id, note: `${cutter.name} is in the spindle.` };
}
