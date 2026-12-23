/**
 * The bed of a machine as the room draws it, in the machine's own frame: offsets in millimetres from the bed centre,
 * +x to the right and +y to the back. An offset is stored as the item's `table_placement` and the simulator gets the
 * same number, so the room and the cut agree.
 */

// Ours
import { rotated_extent } from '../../workshop/pile';

/** A place on a bed, from its centre. */
export interface Offset { x_mm: number; y_mm: number }

/** The bed of a drawn model: half extents, top above the item's centre (m) and centre from the item's centre. */
export interface BedPlace { half: Offset; top_m: number; centre: Offset; rotation?: readonly [number, number, number, number] }

type Size = readonly [number, number, number];
const MM = 0.001;

/** Half width and half depth of the bed (the bed mesh of `item_visual`). */
export function bed_half_mm(host_size_mm: Size): Offset { return { x_mm: host_size_mm[0] * 0.35, y_mm: host_size_mm[1] * 0.35 }; }

/** Height of the bed surface above the machine's feet, metres. */
export function bed_top_m(host_size_mm: Size): number { return host_size_mm[2] * 0.17 * MM; }

/** Whether a point lies over the bed. */
export function is_over_bed(offset: Offset, host_size_mm: Size, half = bed_half_mm(host_size_mm)): boolean {
    return Math.abs(offset.x_mm) <= half.x_mm && Math.abs(offset.y_mm) <= half.y_mm;
}

/** Axis-aligned extent of a rotated rectangular footprint in machine coordinates. */
export function footprint(size: Size, angle_rad: number): Size {
    return [...rotated_extent(size, angle_rad * 180 / Math.PI), size[2]];
}

/** Keep a blank on the bed, rounding inward when the last tenth would cross an edge. */
export function clamp_to_bed(offset: Offset, host_size_mm: Size, item_size_mm: Size, half = bed_half_mm(host_size_mm)): Offset {
    const keep = (value: number, limit: number): number => {
        const tenths = Math.max(0, Math.floor(limit * 10 + 1e-8));
        return Math.max(-tenths, Math.min(tenths, Math.round(value * 10))) / 10 + 0;
    };
    return { x_mm: keep(offset.x_mm, half.x_mm - item_size_mm[0] / 2), y_mm: keep(offset.y_mm, half.y_mm - item_size_mm[1] / 2) };
}

/** The grip follows the pointer by deltas, so changing precision never snaps to a new origin. */
export class BedGrip {
    private machine: string | null = null;
    private previous: Offset | null = null;
    private centre: Offset | null = null;

    /** A tray or a different receiver ends the precision run. */
    public reset(): void { this.machine = null; this.previous = null; this.centre = null; }

    /** An already fitted blank starts at its saved centre, even when grabbed near a corner. */
    public begin(machine: string, pointer: Offset, centre: Offset): void {
        this.machine = machine;
        this.previous = pointer;
        this.centre = centre;
    }

    /** Keep sub-millimetre deltas until the final placement is rounded for the card. */
    public move(machine: string, pointer: Offset, fine: boolean): Offset {
        if (this.machine !== machine || !this.previous || !this.centre) {
            this.begin(machine, pointer, pointer);
            return pointer;
        }
        const gain = fine ? 0.1 : 1;
        this.centre = {
            x_mm: this.centre.x_mm + (pointer.x_mm - this.previous.x_mm) * gain,
            y_mm: this.centre.y_mm + (pointer.y_mm - this.previous.y_mm) * gain,
        };
        this.previous = pointer;
        return this.centre;
    }
}

/** A world point seen from a machine standing at `host` and turned by `rotation_y` radians. */
export function offset_of(point: { x: number; z: number }, host: { x: number; z: number }, rotation_y: number): Offset {
    const dx = point.x - host.x;
    const dz = point.z - host.z;
    const [cos, sin] = [Math.cos(rotation_y), Math.sin(rotation_y)];
    return { x_mm: (dx * cos - dz * sin) / MM, y_mm: -(dx * sin + dz * cos) / MM };
}

/** The world x and z of a bed offset; the inverse of [`offset_of`]. */
export function point_of(offset: Offset, host: { x: number; z: number }, rotation_y: number): { x: number; z: number } {
    const x = offset.x_mm * MM;
    const z = -offset.y_mm * MM;
    const [cos, sin] = [Math.cos(rotation_y), Math.sin(rotation_y)];
    return { x: host.x + x * cos + z * sin, z: host.z - x * sin + z * cos };
}
