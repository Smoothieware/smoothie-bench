// Ours
import type { RoomHit } from './room_pick';

/** What decides the words under the pointer. */
export interface HoverWordsInput {
    is_table: boolean;
    /** A surface sample reading, which wins over every other hint. */
    sample: string | null;
    is_stage: boolean;
    hit: RoomHit | null;
    /** The hint of the prop under the pointer, or null when there is none. */
    prop_hint: string | null;
    is_free_camera: boolean;
    hint: (hit: RoomHit) => string | null;
}

/** The hint to show next to the pointer, or null for none. */
export function hover_words(input: HoverWordsInput): string | null {
    if (input.is_table) return 'Select table · Drag to orbit';
    if (input.sample !== null) return input.sample;
    const { hit } = input;
    if (input.is_stage && !hit?.panel && !hit?.control && !input.is_free_camera) return null;
    if (input.prop_hint !== null) return input.prop_hint;
    return hit === null ? null : input.hint(hit);
}
