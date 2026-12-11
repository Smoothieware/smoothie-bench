// External
import { createPinia, setActivePinia } from 'pinia';
import { describe, expect, it, vi } from 'vitest';

// Ours
import * as services from '../services';
import { use_tool_wear_store } from '../stores/tool_wear';

describe('saving tool wear', () => {
    it('should store the wear on a user tool and refuse a built-in one', async () => {
        setActivePinia(createPinia());
        const put_tool = vi.fn().mockResolvedValue({ is_ok: true, value: {} });
        const items = [{ tool: { id: 'mine' }, is_builtin: false }, { tool: { id: 'stock' }, is_builtin: true }];
        const library = { tools: vi.fn().mockResolvedValue({ is_ok: true, value: { items } }), put_tool };
        vi.spyOn(services, 'use_services').mockReturnValue({ library } as never);
        const wear = use_tool_wear_store();
        await wear.save('mine', 12.5);
        expect(put_tool).toHaveBeenCalledWith({ id: 'mine', used_mm3: 12.5 });
        await wear.save('stock', 1);
        expect(put_tool).toHaveBeenCalledTimes(1);
        expect(wear.message).toContain('copy it');
        vi.restoreAllMocks();
    });
});
