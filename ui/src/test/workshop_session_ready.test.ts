import { describe, expect, it, vi } from 'vitest';

import type { Services } from '../services';
import { session_ready } from '../workshop/session_ready';

describe('waiting for a starting simulator', () => {
    it('asks until the session has left starting', async () => {
        const states = ['starting', 'starting', 'running'];
        const get_session = vi.fn(async () => ({ is_ok: true, value: { state: states.shift() } }));
        await session_ready({ api: { get_session } } as unknown as Pick<Services, 'api'>, 'live', 0);
        expect(get_session).toHaveBeenCalledTimes(3);
    });
});
