// Ours
import type { MachineDefinition } from '@shared-types/generated';
import type { MachineDefinitionStore, StoredDefinitionRow } from '../persistence/machine_definition_store';
import type { ServiceResult } from '../services/result';

/** A definition as the room uses it, with the text that identifies it (equal text, equal machine). */
export interface KnownDefinition {
    definition: MachineDefinition;
    text: string;
    /** Where it came from: the browser's stored copy (possibly stale) or the server. */
    source: 'stored' | 'server';
}

/** What the loader needs: the server request and, optionally, the browser store. */
export interface DefinitionLoaderDeps {
    read_server: (machine_id: string) => Promise<ServiceResult<MachineDefinition>>;
    store: MachineDefinitionStore | null;
    now: () => number;
    /** The stored copies if app start already began reading them (`early_reads`), else null. */
    early_stored?: () => Promise<StoredDefinitionRow[]> | null;
    /** Told once per failed server read (the page says so when that machine is in view). */
    on_failure?: (machine_id: string, message: string) => void;
}

/** After a failed server read, the same definition is not asked again for this long. */
export const DEFINITION_RETRY_MS = 5000;

/**
 * Loads machine definitions for the workshop room ahead of the snapshot schedule: every machine of the workshop is
 * requested as soon as the workshop is known, all in parallel, the stored copy first and the server's right behind it.
 * Each definition is read from the server once per page (until `invalidate`), and listeners hear every distinct text.
 */
export class MachineDefinitionLoader {
    private readonly known = new Map<string, KnownDefinition>();
    private readonly fetched = new Set<string>();
    private readonly in_flight = new Map<string, Promise<void>>();
    private readonly retry_at = new Map<string, number>();
    private readonly failures = new Map<string, string>();
    private readonly listeners = new Set<(machine_id: string, known: KnownDefinition) => void>();

    /** Creates the loader; nothing is read until a request. */
    public constructor(private readonly deps: DefinitionLoaderDeps) {}

    /** What is known now (stored or server copy), without waiting. */
    public peek(machine_id: string): KnownDefinition | undefined { return this.known.get(machine_id); }

    /** The last server failure for a machine, until a read succeeds. */
    public failure(machine_id: string): string | null { return this.failures.get(machine_id) ?? null; }

    /** Hears every new definition text; returns the unsubscribe function. */
    public subscribe(listener: (machine_id: string, known: KnownDefinition) => void): () => void {
        this.listeners.add(listener);
        return () => { this.listeners.delete(listener); };
    }

    /** Starts loading every listed machine that is not loaded or loading (cheap to call on every tick). */
    public request_all(machine_ids: Iterable<string>): void {
        for (const machine_id of machine_ids) void this.request(machine_id);
    }

    /** Loads one machine: stored copy (when nothing is known yet), then the server's. Resolves when both settled. */
    public request(machine_id: string): Promise<void> {
        const running = this.in_flight.get(machine_id);
        if (running !== undefined) return running;
        if (this.fetched.has(machine_id) || (this.retry_at.get(machine_id) ?? 0) > this.deps.now()) return Promise.resolve();
        const job = this.load(machine_id).finally(() => { this.in_flight.delete(machine_id); });
        this.in_flight.set(machine_id, job);
        return job;
    }

    /**
     * Publishes every definition the browser has stored, read in one go and without waiting for machine ids, so a
     * reopened workshop has its machines before the room is first built. Never replaces a copy already known.
     */
    public async preload_stored(): Promise<void> {
        if (this.deps.store === null) return;
        for (const { machine_id, definition, text } of await (this.deps.early_stored?.() ?? this.deps.store.load_all())) {
            if (!this.known.has(machine_id)) this.publish(machine_id, { definition, text, source: 'stored' });
        }
    }

    /** The machine changed on the server (its revision moved): forget the copy so the next request reads it again. */
    public invalidate(machine_id: string): void {
        this.fetched.delete(machine_id);
        this.known.delete(machine_id);
        this.retry_at.delete(machine_id);
    }

    /** Reads the stored copy and the server copy in parallel and publishes each distinct text. */
    private async load(machine_id: string): Promise<void> {
        const stored = this.known.has(machine_id) || this.deps.store === null ? Promise.resolve(null) : this.deps.store.load(machine_id);
        const server = this.deps.read_server(machine_id);
        const copy = await stored;
        // The server may already have answered; a stored copy never replaces a server one.
        if (copy !== null && !this.known.has(machine_id)) this.publish(machine_id, { ...copy, source: 'stored' });
        const result = await server;
        if (!result.is_ok) {
            this.failures.set(machine_id, result.error.message);
            this.retry_at.set(machine_id, this.deps.now() + DEFINITION_RETRY_MS);
            this.deps.on_failure?.(machine_id, result.error.message);
            return;
        }
        this.failures.delete(machine_id);
        this.retry_at.delete(machine_id);
        this.fetched.add(machine_id);
        const text = JSON.stringify(result.value);
        const previous = this.known.get(machine_id);
        if (previous?.text === text) { this.known.set(machine_id, { ...previous, source: 'server' }); return; }
        this.publish(machine_id, { definition: result.value, text, source: 'server' });
        void this.deps.store?.save(machine_id, text);
    }

    /** Records a definition and tells every listener. */
    private publish(machine_id: string, known: KnownDefinition): void {
        this.known.set(machine_id, known);
        for (const listener of this.listeners) listener(machine_id, known);
    }
}
