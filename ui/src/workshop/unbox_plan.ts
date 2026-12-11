/** How each kind of parcel is opened (plan 22 section on unboxing). */
export type UnboxKind = 'tape' | 'tear' | 'screws' | 'straps' | 'cap';

/** What the player does for a parcel: the gesture kind, the number of clicks needed (screws, straps) and the prompt. */
export interface UnboxPlan {
    kind: UnboxKind;
    /** Items to remove one by one (screws, straps); 0 for drag gestures. */
    count: number;
    prompt: string;
}

/** The opening gesture for a parcel catalogue id; unknown ids use the tape. */
export function unbox_plan(catalogue_id: string): UnboxPlan {
    switch (catalogue_id) {
        case 'parcel_envelope': return { kind: 'tear', count: 0, prompt: 'Drag along the tear strip, or press Enter, to open the envelope.' };
        case 'parcel_crate': case 'parcel_machine': return { kind: 'screws', count: 4, prompt: 'Unscrew the four screws, then lift the lid.' };
        case 'parcel_pallet': return { kind: 'straps', count: 2, prompt: 'Cut both straps, then lift the cover.' };
        case 'parcel_tube': return { kind: 'cap', count: 1, prompt: 'Pull the cap off the tube.' };
        default: return { kind: 'tape', count: 0, prompt: 'Drag the blade along the tape, or press Enter, to open the parcel.' };
    }
}
