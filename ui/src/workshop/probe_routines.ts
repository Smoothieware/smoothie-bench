/**
 * Work zero and probing lines. Coordinate systems are G54 to G59 (`G10 L20 P1..6` sets the work zero of the current
 * position, Robot.cpp "G10 L2 [L20] Pn"); probing is `G38.2` (stop on contact, error when none is found:
 * modules/tools/zprobe/ZProbe.cpp). A routine is a list of lines the board runs in order; each probe line waits for
 * the machine, so they may be sent together.
 */
export const COORDINATE_SYSTEMS = [54, 55, 56, 57, 58, 59] as const;

/** Selects a coordinate system. */
export function select_line(system: number): string {
    return `G${system}`;
}

/** Zero of the given axes here, in a coordinate system (P is its position in the list, from 1). */
export function zero_line(system: number, axes: string): string {
    return `G10 L20 P${COORDINATE_SYSTEMS.indexOf(system as 54) + 1} ${axes}`;
}

/** What the operator tells a routine. */
export interface ProbeSetup {
    /** Longest travel before the routine gives up, mm. */
    travel_mm: number;
    /** Probing rate, mm/min. */
    feed_mm_min: number;
    /** Retract after touching, mm. */
    retract_mm: number;
    /** Thickness of a touch plate, or the radius of the tool for an edge, mm. */
    offset_mm: number;
    /** Coordinate system that receives the zero. */
    system: number;
}

/** Touch plate on the stock: probe down, set Z to the plate's thickness, lift. */
export function z_plate_routine(setup: ProbeSetup): string[] {
    return ['G91', `G38.2 Z-${setup.travel_mm} F${setup.feed_mm_min}`, 'G90', zero_line(setup.system, `Z${setup.offset_mm}`), 'G91', `G0 Z${setup.retract_mm}`, 'G90'];
}

/** Edge of the stock on one axis, probing toward it from the side given by `direction` (+1 moves the tool up the axis). */
export function edge_routine(setup: ProbeSetup, axis: 'X' | 'Y', direction: 1 | -1): string[] {
    const sign = direction === 1 ? '' : '-';
    const back = direction === 1 ? '-' : '';
    // Moving up the axis the tool stops one radius before the face, so the tool centre is at -radius when the face is zero.
    const face = direction === 1 ? -setup.offset_mm : setup.offset_mm;
    return ['G91', `G38.2 ${axis}${sign}${setup.travel_mm} F${setup.feed_mm_min}`, 'G90', zero_line(setup.system, `${axis}${face}`), 'G91', `G0 ${axis}${back}${setup.retract_mm}`, 'G90'];
}

/** How far the corner routine steps past a face to get beside the other one, mm. */
export const CORNER_STEP_IN_MM = 10;

/**
 * Corner of the stock: the near X face and the near Y face. The tool starts below the top, outside the corner,
 * less than the step-in from both faces. It steps in along Y to touch X, comes back, then crosses to touch Y.
 */
export function corner_routine(setup: ProbeSetup): string[] {
    const step = CORNER_STEP_IN_MM;
    return [
        'G91', `G0 Y${step}`, ...edge_routine(setup, 'X', 1),
        'G91', `G0 Y-${step}`, 'G90', `G0 X${step}`,
        ...edge_routine(setup, 'Y', 1),
    ];
}

/** Middle of a hole or a post: probe both X ways and both Y ways, then go to the middle of each pair (G10 L20 cannot average). */
export function centre_note(): string {
    return 'Centre finding needs the two touch points of each axis: probe each edge, read the work position, and zero at the middle by hand.';
}
