/** The one pointer grammar of the room (spec 07 section 7.32.1): a frame selects, a core goes in. */
export type ItemPart = 'core' | 'frame';

/** On the generic placeholder machine (no drawn model), the parts you work with. */
const PLACEHOLDER_CORE: readonly string[] = ['bed', 'head'];

/**
 * Whether a mesh is a working part of a machine: the link that carries the work (bed, table) or the tool (spindle, extruder, head).
 * Drawn models flag each link group with `userData.core`; the nearest flagged link above the mesh decides. The frame, the axes
 * and the control panel are not.
 */
export function is_core_part(node: { name: string; parent: unknown; userData: Record<string, unknown> } | undefined): boolean {
    type Node = { name: string; parent: unknown; userData: Record<string, unknown> };
    for (let at: Node | null = node ?? null; at !== null; at = at.parent as Node | null) {
        if (typeof at.userData['core'] === 'boolean') return at.userData['core'];
        if (at.name === 'model') return false;
    }
    return node !== undefined && PLACEHOLDER_CORE.includes(node.name);
}

/** The meshes that are the part you work with, per visual shape. */
const CORES: Readonly<Record<string, readonly string[]>> = {
    machine: [],
    laptop: ['screen', 'display'],
};

/**
 * Which part a pointer is on. A machine's core is what you work with: its work area (the bed surface, or the link that carries
 * the work) and its tool (spindle, extruder, head). Everything else is frame: the frame itself, the axes, the control panel,
 * the signal tower. Other shapes name their core meshes.
 */
export function part_of(shape: string, mesh_name: string | null, is_on_bed: boolean, is_core = false): ItemPart {
    if (shape === 'machine') return is_on_bed || is_core ? 'core' : 'frame';
    return mesh_name !== null && (CORES[shape]?.includes(mesh_name) ?? false) ? 'core' : 'frame';
}
