// External
import Dexie from 'dexie';
import type { Table } from 'dexie';

// Ours
import { is_record } from '../services/guards';
import { PageDatabase } from './cached_page';

/** One open window as the browser keeps it: which app, where, and how. Never a URL, a command or a message. */
export interface StoredWindow {
    app_id: string;
    /** The rectangle of the normal (not maximised) window. */
    x: number;
    y: number;
    width: number;
    height: number;
    /** Stacking order, front last. */
    rank: number;
    is_minimised: boolean;
    is_maximised: boolean;
}

/** The desktop of one laptop. */
export interface StoredDesktop {
    schema: 1;
    workshop_id: string;
    laptop_id: string;
    /** Size of the desktop the rectangles were laid out on. */
    width: number;
    height: number;
    /** In taskbar order. */
    windows: StoredWindow[];
    focused_app_id: string | null;
}

/** One entry of a recent list: an identifier and when it was used. Names are looked up when shown. */
export interface RecentEntry { id: string; at_ms: number }

/** Recent card files of a board, or recent machines of a laptop. */
export interface StoredRecents {
    workshop_id: string;
    kind: 'programs' | 'machines';
    /** Board or laptop. */
    owner_id: string;
    entries: RecentEntry[];
}

/** The browser's keeping of laptop desktops and recent lists. Failures leave the laptop working without them. */
export interface WorkshopDesktops {
    load(workshop_id: string, laptop_id: string): Promise<StoredDesktop | null>;
    save(desktop: StoredDesktop): Promise<boolean>;
    /** Forgets the desktops and machine lists of laptops that are no longer in the workshop. */
    prune(workshop_id: string, laptop_ids: readonly string[]): Promise<void>;
    load_recents(workshop_id: string): Promise<StoredRecents[]>;
    save_recents(recents: StoredRecents): Promise<boolean>;
}

const is_window = (value: unknown): value is StoredWindow => is_record(value) && typeof value.app_id === 'string'
    && [value.x, value.y, value.width, value.height, value.rank].every(Number.isFinite)
    && typeof value.is_minimised === 'boolean' && typeof value.is_maximised === 'boolean';

/** The usable part of a stored desktop, or null when it is not one. A damaged window does not cost the others. */
export function read_desktop(value: unknown): StoredDesktop | null {
    if (!is_record(value) || value.schema !== 1 || typeof value.workshop_id !== 'string' || typeof value.laptop_id !== 'string') return null;
    if (![value.width, value.height].every(size => Number.isFinite(size) && Number(size) > 0) || !Array.isArray(value.windows)) return null;
    return {
        schema: 1, workshop_id: value.workshop_id, laptop_id: value.laptop_id, width: Number(value.width), height: Number(value.height),
        windows: value.windows.filter(is_window), focused_app_id: typeof value.focused_app_id === 'string' ? value.focused_app_id : null,
    };
}

/** Whether a stored row is a recent list. */
export function is_stored_recents(value: unknown): value is StoredRecents {
    return is_record(value) && typeof value.workshop_id === 'string' && (value.kind === 'programs' || value.kind === 'machines')
        && typeof value.owner_id === 'string' && Array.isArray(value.entries)
        && value.entries.every(entry => is_record(entry) && typeof entry.id === 'string' && typeof entry.at_ms === 'number');
}

/** The tables. */
class WorkshopDesktopDatabase extends Dexie {
    public desktops!: Table<StoredDesktop, [string, string]>;
    public recents!: Table<StoredRecents, [string, string, string]>;

    /** Declares the tables. */
    public constructor(name: string) {
        super(name);
        this.version(1).stores({ desktops: '[workshop_id+laptop_id]', recents: '[workshop_id+kind+owner_id], workshop_id' });
    }
}

/** `WorkshopDesktops` in IndexedDB. */
export class DexieWorkshopDesktops implements WorkshopDesktops {
    private readonly database: PageDatabase<WorkshopDesktopDatabase>;

    /** Creates the storage; the database opens on first use. */
    public constructor(name = 'smoothie-bench-workshop-desktop') {
        this.database = new PageDatabase(() => new WorkshopDesktopDatabase(name));
    }

    /** Reads a laptop's desktop. */
    public async load(workshop_id: string, laptop_id: string): Promise<StoredDesktop | null> {
        return read_desktop(await this.attempt('load', database => database.desktops.get([workshop_id, laptop_id])));
    }

    /** Stores a laptop's desktop. */
    public async save(desktop: StoredDesktop): Promise<boolean> {
        const row: StoredDesktop = {
            schema: 1, workshop_id: desktop.workshop_id, laptop_id: desktop.laptop_id, width: desktop.width, height: desktop.height,
            focused_app_id: desktop.focused_app_id, windows: desktop.windows.map(entry => ({
                app_id: entry.app_id, x: entry.x, y: entry.y, width: entry.width, height: entry.height, rank: entry.rank,
                is_minimised: entry.is_minimised, is_maximised: entry.is_maximised,
            })),
        };
        return await this.attempt('save', database => database.desktops.put(row)) !== undefined;
    }

    /** Deletes the rows of every other laptop of this workshop. */
    public async prune(workshop_id: string, laptop_ids: readonly string[]): Promise<void> {
        const is_gone = (id: string): boolean => !laptop_ids.includes(id);
        await this.attempt('prune', async database => {
            await database.desktops.filter(row => row.workshop_id === workshop_id && is_gone(row.laptop_id)).delete();
            await database.recents.filter(row => row.workshop_id === workshop_id && row.kind === 'machines' && is_gone(row.owner_id)).delete();
        });
    }

    /** Reads every recent list of a workshop. */
    public async load_recents(workshop_id: string): Promise<StoredRecents[]> {
        const rows: unknown[] = await this.attempt('load_recents', database => database.recents.where('workshop_id').equals(workshop_id).toArray()) ?? [];
        return rows.filter(is_stored_recents);
    }

    /** Stores one recent list. */
    public async save_recents(recents: StoredRecents): Promise<boolean> {
        const row: StoredRecents = {
            workshop_id: recents.workshop_id, kind: recents.kind, owner_id: recents.owner_id,
            entries: recents.entries.map(entry => ({ id: entry.id, at_ms: entry.at_ms })),
        };
        return await this.attempt('save_recents', database => database.recents.put(row)) !== undefined;
    }

    /** Runs one operation; undefined when the browser refuses it. */
    private async attempt<R>(name: string, operation: (database: WorkshopDesktopDatabase) => PromiseLike<R>): Promise<R | undefined> {
        try {
            return await this.database.run(operation);
        } catch (error: unknown) {
            console.warn(`workshop_desktop.ts:${name}, the laptop works without browser storage`, error);
            return undefined;
        }
    }
}
