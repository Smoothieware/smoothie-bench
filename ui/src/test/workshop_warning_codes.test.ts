import { describe, expect, it } from 'vitest';

import { power_failure, restore_failure } from '../workshop/warning_codes';

const ERROR = { code: 'board_not_found', message: 'no such board', is_retryable: false };

describe('workshop warning codes', () => {
    it('names a vanished machine and says what to do', () => {
        expect(power_failure(ERROR, 'Little mill').message).toMatch(/^WKS_MISSING_DEFINITION: .*Little mill.*order it again/);
    });
    it('leaves other power failures alone', () => {
        const busy = { ...ERROR, code: 'conflict' };
        expect(power_failure(busy, 'Little mill')).toBe(busy);
    });
    it('names a part that cannot be restored, with the cause', () => {
        expect(restore_failure(ERROR, 'Block').message).toBe('WKS_RESTORE_FAILED: Block could not be restored from its saved shape (no such board).');
    });
});
