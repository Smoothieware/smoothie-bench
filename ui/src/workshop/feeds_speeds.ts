/** Inputs of the feeds and speeds calculator, in the units a workshop uses. */
export interface CutInputs {
    /** Cutter diameter in millimetres. */
    diameter_mm: number;
    /** Number of flutes. */
    flutes: number;
    /** Surface speed in metres per minute. */
    surface_speed_m_min: number;
    /** Chip load per tooth in millimetres. */
    chip_load_mm: number;
}

/** Spindle speed and feed that follow from the inputs; null when an input is not a positive number. */
export interface CutResult {
    /** Spindle speed in revolutions per minute. */
    rpm: number;
    /** Table feed in millimetres per minute. */
    feed_mm_min: number;
}

/** rpm = 1000 vc / (pi d); feed = rpm z fz. Returns null for a non-positive or non-finite input. */
export function feeds_and_speeds(input: CutInputs): CutResult | null {
    const values = [input.diameter_mm, input.flutes, input.surface_speed_m_min, input.chip_load_mm];
    if (values.some(value => !Number.isFinite(value) || value <= 0)) return null;
    const rpm = (1000 * input.surface_speed_m_min) / (Math.PI * input.diameter_mm);
    return { rpm: Math.round(rpm), feed_mm_min: Math.round(rpm * input.flutes * input.chip_load_mm) };
}
