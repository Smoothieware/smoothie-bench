// External
import { describe, expect, it, vi } from 'vitest';

// Ours
import type { MachineDefinition, Workshop } from '@shared-types/generated';
import type { ServiceResult } from '../services/result';

vi.mock('../persistence/machine_definition_store', () => ({
    DexieMachineDefinitionStore: class { public load_all = async (): Promise<unknown[]> => [{ machine_id: 'm1' }]; },
}));

const { start_early_reads, take_server_definition, take_stored_definitions, take_workshop_read, room_machine_ids, EARLY_READ_TTL_MS } = await import('../workshop/early_reads');

/** A workshop with a mill on a bench, a printer in the bin and a lamp. */
function room(): Workshop {
    return {
        items: {
            a: { item_id: 'a', location: { surface: {} }, kind: { machine: { machine_id: 'mill' } } },
            b: { item_id: 'b', location: 'trash', kind: { machine: { machine_id: 'printer' } } },
            c: { item_id: 'c', location: { surface: {} }, kind: 'tool' },
        },
    } as unknown as Workshop;
}

/** Fake services that count their reads. */
function services() {
    const ok = <T>(value: T): ServiceResult<T> => ({ is_ok: true, value }) as ServiceResult<T>;
    return {
        workshop: { get: vi.fn(async () => ok(room())), catalogue: vi.fn(async () => ok({ items: [] })) },
        api: { get_machine: vi.fn(async (id: string) => ok({ machine_id: id } as unknown as MachineDefinition)) },
    };
}

describe('workshop early reads', () => {
    it('lists the machines of the room that are not in the bin', () => {
        expect(room_machine_ids(room())).toEqual(['mill']);
    });

    it('reads nothing when the app opens on another page', () => {
        const fake = services();
        start_early_reads(fake as never, '/boards');
        expect(fake.workshop.get).not.toHaveBeenCalled();
        expect(take_workshop_read('default')).toBeNull();
    });

    it('hands each early read over once, then asks for the room machines as soon as the room is known', async () => {
        const fake = services();
        start_early_reads(fake as never, '/workshop', () => 0);
        const read = take_workshop_read('default', () => 100);
        expect(read).not.toBeNull();
        expect((await read)?.state.is_ok).toBe(true);
        expect(take_workshop_read('default', () => 100)).toBeNull();
        expect(await take_stored_definitions(() => 100)).toEqual([{ machine_id: 'm1' }]);
        expect(take_stored_definitions(() => 100)).toBeNull();
        await Promise.resolve();
        expect(fake.api.get_machine).toHaveBeenCalledTimes(1);
        expect(fake.api.get_machine).toHaveBeenCalledWith('mill');
        expect(take_server_definition('printer', () => 100)).toBeNull();
        expect(take_server_definition('mill', () => 100)).not.toBeNull();
        expect(take_server_definition('mill', () => 100)).toBeNull();
    });

    it('drops an answer nobody took in time', async () => {
        start_early_reads(services() as never, '/workshop', () => 0);
        await Promise.resolve();
        await Promise.resolve();
        expect(take_workshop_read('default', () => EARLY_READ_TTL_MS + 1)).toBeNull();
        expect(take_stored_definitions(() => EARLY_READ_TTL_MS + 1)).toBeNull();
        expect(take_server_definition('mill', () => EARLY_READ_TTL_MS + 1)).toBeNull();
    });
});
