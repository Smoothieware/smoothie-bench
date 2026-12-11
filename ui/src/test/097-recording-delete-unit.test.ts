// External
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it, vi } from 'vitest';

// Ours
import { use_recordings_store } from '../stores/recordings';

const remove = vi.fn();
const list = vi.fn();
const details = vi.fn();

vi.mock('../services', () => ({ use_services: () => ({ recordings: { remove, list, details } }) }));

const item = { id: 'cut', name: 'cut' };
const listed = (...items: object[]) => ({ is_ok: true, value: { items } });

describe('deleting a recording', () => {
    beforeEach(async () => {
        setActivePinia(createPinia());
        vi.clearAllMocks();
        list.mockResolvedValue(listed(item));
        details.mockResolvedValue({ is_ok: true, value: { summary: item } });
    });

    it('removes the row and closes its details', async () => {
        const store = use_recordings_store();
        await store.load();
        await store.select('cut');
        remove.mockResolvedValue({ is_ok: true });
        list.mockResolvedValue(listed());
        await store.remove('cut');
        expect(remove).toHaveBeenCalledWith('cut');
        expect(store.recordings).toEqual([]);
        expect(store.details).toBeNull();
        expect(store.error).toBeNull();
    });

    it('keeps the row and shows the refusal of an active recording', async () => {
        const store = use_recordings_store();
        await store.load();
        await store.select('cut');
        remove.mockResolvedValue({ is_ok: false, error: { code: 'recording_active', message: 'the recording is being written' } });
        await store.remove('cut');
        expect(store.recordings).toHaveLength(1);
        expect(store.details).not.toBeNull();
        expect(store.error).toBe('the recording is being written');
        expect(store.is_busy).toBe(false);
    });
});
