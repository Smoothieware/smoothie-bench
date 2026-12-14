/** The one pointer grammar of the room (spec 07 section 7.32.1): a frame selects, a core goes in. */
export type ItemPart = 'core' | 'frame';

/** The meshes that are the part you work with, per visual shape. */
const CORES: Readonly<Record<string, readonly string[]>> = {
    machine: [],
    laptop: ['screen', 'display'],
};

/**
 * Which part a pointer is on. A machine's core is the machine itself: its work area (the ray crosses the bed) or any part of
 * its drawn model (gantry, column, door, table), because the drawn models name their parts freely. Its frame is what is
 * only around it (control panel, signal tower, an open box). Other shapes name their core meshes.
 */
export function part_of(shape: string, mesh_name: string | null, is_over_bed: boolean, is_model = false): ItemPart {
    if (shape === 'machine') return is_over_bed || is_model ? 'core' : 'frame';
    return mesh_name !== null && (CORES[shape]?.includes(mesh_name) ?? false) ? 'core' : 'frame';
}
