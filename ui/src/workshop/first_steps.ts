// Ours
import type { Workshop } from '@shared-types/generated';

/** One step of the first-steps checklist. */
export interface FirstStep {
    id: string;
    text: string;
    done: boolean;
}

/** The checklist, with each step's progress read from the workshop itself (nothing extra is stored but "hidden"). */
export function first_steps(workshop: Workshop | null): FirstStep[] {
    const items = Object.values(workshop?.items ?? {}).filter(item => item !== undefined);
    const has_order = (workshop?.orders ?? []).length > 0;
    const opened = has_order && !items.some(item => item.state.sealed);
    const has_machine = items.some(item => typeof item.kind !== 'string' && 'machine' in item.kind);
    const powered = items.some(item => typeof item.kind !== 'string' && 'machine' in item.kind && item.state.powered);
    const placed = items.some(item => typeof item.location !== 'string' && ('wall' in item.location || 'drawer' in item.location));
    return [
        { id: 'order', text: 'Open the laptop and order something from the shop', done: has_order },
        { id: 'unbox', text: 'Open the parcel when it arrives', done: opened },
        { id: 'machine', text: 'Unpack a machine', done: has_machine },
        { id: 'power', text: 'Switch the machine on', done: powered },
        { id: 'tidy', text: 'Hang a tool on the pegboard or put it in a drawer', done: placed },
    ];
}
