/** Starting values of the workshop scene, kept in one table and tuned in the browser (plan 21). Lengths in metres. */
export const WORKSHOP_TUNING = {
    /** Gap between two benches along the row. */
    bench_gap_m: 0.0625,
    /** Top thickness. */
    top_thickness_m: 0.04,
    /** Distance between the bench top and the lowest pegboard row. */
    wall_gap_m: 0.1,
    /** Pegboard hole pitch. */
    wall_pitch_m: 0.02,
    /** Drawer unit height under the top. */
    drawer_unit_height_m: 0.45,
    /** Length of a wired pendant's cable: reaches two benches along the row, as the engine's cable rule says. */
    cable_length_m: 3.2,
    /** Camera transition time in milliseconds (0 with reduced motion). */
    camera_ms: 450,
    /** Eye height of the bench overview. */
    overview_eye_m: 1.65,
    /** Pitch of the overview camera in degrees below horizontal. */
    overview_pitch_deg: 35,
    /** Pitch of the surface camera in degrees below horizontal. */
    surface_pitch_deg: 78,
    /** Lift of a picked-up item in metres. */
    pick_lift_m: 0.012,
} as const;

/** The levels of the focus stack that have a camera pose in this slice (plan 21 section 21.2). */
export type FocusLevel = 'row' | 'overview' | 'surface' | 'wall' | 'drawers';
