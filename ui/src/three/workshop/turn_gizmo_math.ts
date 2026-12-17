/** Degrees of one notch of the turn handle, and the coarser notch held with Shift (an eighth of a turn, as on the ring buttons). */
export const TURN_SNAP_DEG = 5;
export const TURN_SNAP_COARSE_DEG = 45;

/** The signed shortest difference `to - from` of two angles in radians, in -PI..PI. */
export function angle_between(from: number, to: number): number {
    return Math.atan2(Math.sin(to - from), Math.cos(to - from));
}

/** An angle in degrees brought to -180..180, the range the server keeps. */
export function wrap_deg(degrees: number): number {
    return ((((degrees + 180) % 360) + 360) % 360) - 180;
}

/** An angle in degrees rounded to the nearest notch. */
export function snap_deg(degrees: number, notch_deg: number): number {
    return Math.round(degrees / notch_deg) * notch_deg + 0; // + 0 turns a negative zero into zero
}

/**
 * The heading a turn drag asks for. `swept_rad` is how far the pointer has gone round the item's centre since the press (seen from
 * above, counter-clockwise positive on the floor plane x right, z towards the viewer), which is how many degrees the heading
 * changes, because the stored heading counts the opposite way to the scene's rotation about the vertical.
 */
export function turned_heading(start_deg: number, swept_rad: number, is_coarse: boolean): number {
    return wrap_deg(snap_deg(start_deg + (swept_rad * 180) / Math.PI, is_coarse ? TURN_SNAP_COARSE_DEG : TURN_SNAP_DEG));
}

/** The scene's rotation about the vertical for a stored heading in degrees. */
export function rotation_of_heading(heading_deg: number): number {
    return -(heading_deg * Math.PI) / 180;
}

/** The place on the floor plane, relative to the item's centre, where a heading points (the item's front is its +z side). */
export function front_of_heading(heading_deg: number, radius: number): { x: number; z: number } {
    const rotation = rotation_of_heading(heading_deg);
    return { x: radius * Math.sin(rotation), z: radius * Math.cos(rotation) };
}

/** Which part of the turn gizmo a point of the floor plane (relative to the item's centre) lies on. */
export type GizmoPart = 'ring' | 'knob' | 'arrow';

/** Positions and sizes of the gizmo parts in metres on the floor plane. */
export interface GizmoLayout {
    radius: number;
    heading_deg: number;
    /** Half the width, in metres, that counts as on the ring or on a handle. */
    reach: number;
    /** Distance of the move arrows from the centre. */
    arrow_radius: number;
}

/** The unit directions of the four move arrows, on the scene's axes. */
export const ARROW_DIRECTIONS: readonly { x: number; z: number }[] = [{ x: 1, z: 0 }, { x: 0, z: 1 }, { x: -1, z: 0 }, { x: 0, z: -1 }];

/** The part of the gizmo under a floor-plane point, if any; knobs and arrows win over the ring they sit on. */
export function part_at(point: { x: number; z: number }, layout: GizmoLayout): GizmoPart | null {
    const knob = front_of_heading(layout.heading_deg, layout.radius);
    if (Math.hypot(point.x - knob.x, point.z - knob.z) <= layout.reach * 1.6) return 'knob';
    for (const direction of ARROW_DIRECTIONS) {
        if (Math.hypot(point.x - direction.x * layout.arrow_radius, point.z - direction.z * layout.arrow_radius) <= layout.reach * 1.4) return 'arrow';
    }
    return Math.abs(Math.hypot(point.x, point.z) - layout.radius) <= layout.reach ? 'ring' : null;
}
