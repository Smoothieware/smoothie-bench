// External
import type { SlotProposal, ToolSelection, ToolSlot } from '@shared-types/generated';

/** One more empty slot, with an id no slot has. */
export function with_new_slot(slots: readonly ToolSlot[]): ToolSlot[] {
    let number = slots.length + 1;
    while (slots.some(slot => slot.slot_id === `slot_${number}`)) number += 1;
    return [...slots, { slot_id: `slot_${number}`, position_mm: [0, 0, 0], tool_id: null, occupied: false }];
}

/** Slots at the proposed places; tools already assigned stay in their slot number. */
export function laid_out(slots: readonly ToolSlot[], proposals: readonly SlotProposal[]): ToolSlot[] {
    return proposals.reduce<ToolSlot[]>((done, proposal, index) => {
        const kept = slots[index] ?? with_new_slot(done).at(-1)!;
        return [...done, { ...kept, position_mm: proposal.position_mm }];
    }, []);
}

/** Preserve existing assignments and allocate unused positive numbers only for new pockets. */
export function resized_selection(selection: ToolSelection, slots: readonly ToolSlot[]): ToolSelection {
    const reserved = new Set([selection.unload, ...Object.values(selection.numbers)]);
    const entries: [string, number][] = [];
    let candidate = 1;
    for (const slot of slots) {
        const previous = selection.numbers[slot.slot_id];
        if (typeof previous === 'number') {
            entries.push([slot.slot_id, previous]);
            continue;
        }
        while (reserved.has(candidate)) candidate += 1;
        entries.push([slot.slot_id, candidate]);
        candidate += 1;
    }
    return { numbers: Object.fromEntries(entries), unload: selection.unload };
}
