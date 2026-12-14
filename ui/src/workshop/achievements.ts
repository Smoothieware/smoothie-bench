// Ours
import type { Workshop } from '@shared-types/generated';

/** One thing the player has done for the first time. */
export interface Achievement { id: string; title: string; detail: string }

const ALL: readonly (Achievement & { is_earned: (workshop: Workshop) => boolean })[] = [
    { id: 'first_order', title: 'Window shopper', detail: 'Placed a first order', is_earned: w => (w.orders ?? []).length > 0 },
    { id: 'first_machine', title: 'It followed me home', detail: 'Unpacked a first machine', is_earned: w => machines(w).length > 0 },
    { id: 'first_power', title: 'It lives', detail: 'Switched a machine on', is_earned: w => machines(w).some(item => item.state.powered) },
    { id: 'two_machines', title: 'Small factory', detail: 'Two machines running at once', is_earned: w => machines(w).filter(item => item.state.powered).length > 1 },
    { id: 'fitted', title: 'Tooled up', detail: 'Fitted something to a machine', is_earned: w => items(w).some(item => typeof item.location !== 'string' && 'on_machine' in item.location) },
    { id: 'pegboard', title: 'A place for everything', detail: 'Hung something on the pegboard', is_earned: w => items(w).some(item => typeof item.location !== 'string' && 'wall' in item.location) },
    { id: 'binned', title: 'Nothing is lost', detail: 'Threw something away', is_earned: w => items(w).some(item => item.location === 'trash' && item.kind !== 'parcel') },
    { id: 'expansion', title: 'Needs more room', detail: 'Added a second bench', is_earned: w => w.slots.length > 1 },
];

function items(workshop: Workshop) { return Object.values(workshop.items).filter(item => item !== undefined); }
function machines(workshop: Workshop) { return items(workshop).filter(item => typeof item.kind !== 'string' && 'machine' in item.kind); }

export const PLACES = ALL.length;

/** Everything the workshop shows has been done at least once now. */
export function earned(workshop: Workshop): Achievement[] {
    return ALL.filter(entry => entry.is_earned(workshop)).map(({ id, title, detail }) => ({ id, title, detail }));
}

const KEY = 'workshop.achievements';

/** The ones already celebrated in this browser. */
export function load_seen(): Set<string> | null {
    try {
        const stored: unknown = JSON.parse(globalThis.localStorage?.getItem(KEY) ?? 'null');
        return Array.isArray(stored) ? new Set(stored.filter((id): id is string => typeof id === 'string')) : null;
    } catch { return null; }
}

export function save_seen(seen: ReadonlySet<string>): void { globalThis.localStorage?.setItem(KEY, JSON.stringify([...seen])); }
