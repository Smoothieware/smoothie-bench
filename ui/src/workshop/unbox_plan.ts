/**
 * How each kind of parcel is opened (plan 22 section on unboxing), the way it is done in a real workshop:
 * a carton's taped seam is slit with a utility knife and its top lifted open; a heavy carton's plastic straps are cut
 * first; a pallet carton's straps are cut and its sleeve lifted off; a padded envelope is opened by its tear strip;
 * a wooden crate's lid is unscrewed and lifted; a tube's end cap is twisted off.
 */
export type UnboxKind = 'carton' | 'strapped' | 'pallet' | 'tear' | 'crate' | 'cap';

/** One thing the player does with their hands on the parcel. */
export type UnboxStep = 'straps' | 'seam' | 'flaps' | 'lift' | 'tear' | 'screws' | 'cap';

/** What the player does for a parcel: the gesture kind, its steps in order, parts to remove one by one, and the prompt. */
export interface UnboxPlan {
    kind: UnboxKind;
    steps: readonly UnboxStep[];
    /** Items removed one by one (straps, screws); 0 when there are none. */
    count: number;
    prompt: string;
}

const STEPS: Record<UnboxKind, readonly UnboxStep[]> = {
    carton: ['seam', 'flaps'],
    strapped: ['straps', 'seam', 'flaps'],
    pallet: ['straps', 'lift'],
    tear: ['tear'],
    crate: ['screws', 'lift'],
    cap: ['cap'],
};

/** Screws holding a sheet crate's lid. */
export const CRATE_SCREWS = 10;

/** The opening gesture for a parcel catalogue id; unknown ids are ordinary cartons. */
export function unbox_plan(catalogue_id: string): UnboxPlan {
    const plan = (kind: UnboxKind, count: number, prompt: string): UnboxPlan => ({ kind, steps: STEPS[kind], count, prompt });
    switch (catalogue_id) {
        case 'parcel_envelope': return plan('tear', 0, 'Pull the red tab along the tear strip to open the envelope. Enter opens it at once.');
        case 'parcel_crate': return plan('crate', CRATE_SCREWS, 'Hold the screwdriver on each screw of the lid until it comes out, then lift the lid. Enter opens it at once.');
        case 'parcel_machine': return plan('strapped', 2, 'Cut both straps with the knife, slit the taped seam, then lift the top open. Enter opens it at once.');
        case 'parcel_pallet': return plan('pallet', 2, 'Cut both straps with the knife, then lift the carton off the pallet. Enter opens it at once.');
        case 'parcel_tube': return plan('cap', 0, 'Grab the end cap and pull it off the tube. Enter opens it at once.');
        default: return plan('carton', 0, 'Slide the knife along the taped seam, then lift the top open. Enter opens it at once.');
    }
}

/** What the next hand movement is, shown while the parcel is being opened. */
export function step_hint(step: UnboxStep | 'reveal'): string {
    switch (step) {
        case 'straps': return 'Draw the knife across a strap to cut it.';
        case 'seam': return 'Slide the knife along the tape over the seam.';
        case 'flaps': return 'Lift the top open.';
        case 'lift': return 'Lift it off.';
        case 'tear': return 'Pull the tab along the strip.';
        case 'screws': return 'Hold the screwdriver on a screw.';
        case 'cap': return 'Pull the cap off.';
        case 'reveal': return 'Open.';
    }
}
