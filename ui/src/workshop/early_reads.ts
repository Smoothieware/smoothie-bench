// Ours
import type { ListPage, MachineDefinition, ShopEntry, Workshop } from '@shared-types/generated';
import type { Services } from '../services';
import type { ServiceResult } from '../services/result';
import { DexieMachineDefinitionStore } from '../persistence/machine_definition_store';
import type { StoredDefinitionRow } from '../persistence/machine_definition_store';
import { DEFAULT_WORKSHOP_ID } from './workshop_id';
import { DexieModelBakeStore } from '../persistence/model_bake_store';

/**
 * Reads the workshop page needs, started at app start when the address is the workshop, so they run while the page's
 * code is still downloading instead of after it: the room data, the machine definitions and pre-built models the browser
 * stored and, as soon
 * as the room data names them, the server's definitions of its machines. Each
 * answer is taken once by the page; an answer nobody took within `EARLY_READ_TTL_MS` is dropped and read again.
 */

/** An early answer older than this is not used (the page reads again). */
export const EARLY_READ_TTL_MS = 10_000;

/** The room data as the workshop store reads it. */
export interface WorkshopRead { state: ServiceResult<Workshop>; shop: ServiceResult<ListPage<ShopEntry>> }

let early_workshop: { started_ms: number; read: Promise<WorkshopRead> } | null = null;
let early_definitions: { started_ms: number; read: Promise<StoredDefinitionRow[]> } | null = null;
let early_bakes: Promise<Map<string, unknown>> | null = null;
const early_server = new Map<string, { started_ms: number; read: Promise<ServiceResult<MachineDefinition>> }>();

/**
 * Starts the early reads when the app opens on the workshop page.
 *
 * @param services The app's services.
 * @param path The address path the app opened on.
 * @param now Clock in milliseconds (tests pass their own).
 */
export function start_early_reads(services: Pick<Services, 'workshop' | 'api'>, path: string, now: () => number = () => performance.now()): void {
    if (!/^\/workshop(\/|$)/.test(path)) return;
    const started_ms = now();
    const room = services.workshop.get(DEFAULT_WORKSHOP_ID);
    early_workshop = { started_ms, read: Promise.all([room, services.workshop.catalogue()]).then(([state, shop]) => ({ state, shop })) };
    early_definitions = { started_ms, read: new DexieMachineDefinitionStore().load_all() };
    if (typeof indexedDB !== 'undefined') early_bakes = new DexieModelBakeStore().load_all();
    void room.then(state => {
        if (!state.is_ok) return;
        for (const machine_id of room_machine_ids(state.value)) {
            if (!early_server.has(machine_id)) early_server.set(machine_id, { started_ms: now(), read: services.api.get_machine(machine_id) });
        }
    });
}

/**
 * The stored pre-built models read at app start, once (they stay valid however late the room asks: each is checked).
 *
 * @returns The read, or null when the room must read them itself.
 */
export function take_model_bakes(): Promise<Map<string, unknown>> | null {
    const read = early_bakes;
    early_bakes = null;
    return read;
}

/**
 * The machine definitions a workshop's room draws: every machine item that is not in the bin.
 *
 * @param workshop The workshop state.
 * @returns Distinct machine ids.
 */
export function room_machine_ids(workshop: Workshop): string[] {
    const ids = new Set<string>();
    for (const item of Object.values(workshop.items)) {
        if (item === undefined || item.location === 'trash' || typeof item.kind === 'string' || !('machine' in item.kind)) continue;
        const machine_id = item.kind.machine.machine_id;
        if (machine_id) ids.add(machine_id);
    }
    return [...ids];
}

/**
 * The early server read of one machine definition, once, if it was started recently.
 *
 * @param machine_id The machine whose definition the loader wants.
 * @param now Clock in milliseconds.
 * @returns The read, or null when the loader must ask the server itself.
 */
export function take_server_definition(machine_id: string, now: () => number = () => performance.now()): Promise<ServiceResult<MachineDefinition>> | null {
    const early = early_server.get(machine_id);
    early_server.delete(machine_id);
    return early !== undefined && now() - early.started_ms < EARLY_READ_TTL_MS ? early.read : null;
}

/**
 * The early room data read, once, if it was started recently for this workshop.
 *
 * @param workshop_id The workshop the store is loading.
 * @param now Clock in milliseconds.
 * @returns The read, or null when the store must read itself.
 */
export function take_workshop_read(workshop_id: string, now: () => number = () => performance.now()): Promise<WorkshopRead> | null {
    const early = early_workshop;
    early_workshop = null;
    return early !== null && workshop_id === DEFAULT_WORKSHOP_ID && now() - early.started_ms < EARLY_READ_TTL_MS ? early.read : null;
}

/**
 * The early read of the stored machine definitions, once, if it was started recently.
 *
 * @param now Clock in milliseconds.
 * @returns The read, or null when the loader must read the store itself.
 */
export function take_stored_definitions(now: () => number = () => performance.now()): Promise<StoredDefinitionRow[]> | null {
    const early = early_definitions;
    early_definitions = null;
    return early !== null && now() - early.started_ms < EARLY_READ_TTL_MS ? early.read : null;
}
