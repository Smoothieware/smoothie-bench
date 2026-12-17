// External
import { defineStore } from 'pinia';
import { reactive } from 'vue';

// Ours
import type { RecentEntry, StoredRecents } from '../persistence/workshop_desktop';
import { use_services } from '../services';
import { DEFAULT_WORKSHOP_ID } from '../workshop/machine_contents';

/** Entries kept per board and per laptop. */
export const RECENT_LIMITS: Readonly<Record<StoredRecents['kind'], number>> = { programs: 10, machines: 6 };

/** A list with one entry moved to the front. */
export function with_recent(entries: readonly RecentEntry[], entry: RecentEntry, limit: number): RecentEntry[] {
    return [entry, ...entries.filter(existing => existing.id !== entry.id)].slice(0, limit);
}

/** Recently used card files per board and machines per laptop. Opening an entry never starts anything. */
export const use_workshop_recents = defineStore('workshop_recents', () => {
    const storage = use_services().workshop_desktops;
    const lists = reactive(new Map<string, RecentEntry[]>());
    const key_of = (kind: StoredRecents['kind'], owner_id: string): string => `${kind}/${owner_id}`;
    let loading: Promise<void> | null = null;

    /** Reads the stored lists once. Entries noted meanwhile stay in front. */
    function load(): Promise<void> {
        loading ??= (async () => {
            for (const row of await storage.load_recents(DEFAULT_WORKSHOP_ID)) {
                const key = key_of(row.kind, row.owner_id);
                const newer = lists.get(key) ?? [];
                const older = row.entries.filter(entry => !newer.some(current => current.id === entry.id));
                lists.set(key, [...newer, ...older].slice(0, RECENT_LIMITS[row.kind]));
            }
        })();
        return loading;
    }

    /** Stores a list after the earlier ones have been read, so none of them is lost. */
    function change(kind: StoredRecents['kind'], owner_id: string, update: (entries: RecentEntry[]) => RecentEntry[]): void {
        const key = key_of(kind, owner_id);
        lists.set(key, update(lists.get(key) ?? []));
        void load().then(() => storage.save_recents({ workshop_id: DEFAULT_WORKSHOP_ID, kind, owner_id, entries: lists.get(key) ?? [] }));
    }

    /** Notes a card file that was opened or saved. */
    function note_program(board_id: string, name: string): void {
        change('programs', board_id, entries => with_recent(entries, { id: name, at_ms: Date.now() }, RECENT_LIMITS.programs));
    }

    /** Notes a machine this laptop was really connected to. */
    function note_machine(laptop_id: string, item_id: string): void {
        change('machines', laptop_id, entries => with_recent(entries, { id: item_id, at_ms: Date.now() }, RECENT_LIMITS.machines));
    }

    /** Takes an entry off a list. */
    function forget(kind: StoredRecents['kind'], owner_id: string, id: string): void {
        change(kind, owner_id, entries => entries.filter(entry => entry.id !== id));
    }

    /** A list, newest first. */
    function recent(kind: StoredRecents['kind'], owner_id: string): readonly RecentEntry[] {
        return lists.get(key_of(kind, owner_id)) ?? [];
    }

    return { load, note_program, note_machine, forget, recent };
});
