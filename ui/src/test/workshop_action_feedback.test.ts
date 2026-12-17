// External
import { describe, expect, it } from 'vitest';

// Ours
import { normalize_failure, OperationTickets, use_action_feedback } from '../workshop/action_feedback';

describe('action feedback', () => {
    it('shows the same failure once per three seconds per scope', () => {
        const clock = { now: 0 };
        const feedback = use_action_feedback(() => clock.now);
        expect(feedback.report('lost_reply')).toBe(true);
        clock.now = 2999;
        expect(feedback.report('lost_reply')).toBe(false);
        expect(feedback.report('lost_reply', 'machine:a')).toBe(true);
        clock.now = 3000;
        expect(feedback.report('lost_reply')).toBe(true);
        expect(feedback.live_text.value).toContain('did not answer');
    });
    it('normalizes failures without showing internals', () => {
        expect(normalize_failure(new Error('revision 4 != 5'))).toBe('revision_conflict');
        expect(normalize_failure(new Error('QuotaExceededError'))).toBe('storage_unavailable');
        expect(normalize_failure('boom')).toBe('other');
    });
    it('drops the reply of an older operation on the same target', () => {
        const tickets = new OperationTickets();
        const first = tickets.begin('item:a');
        const second = tickets.begin('item:a');
        expect(tickets.is_current(first)).toBe(false);
        expect(tickets.is_current(second)).toBe(true);
        tickets.end(second);
        expect(tickets.pending).toBe(0);
    });
});

describe('failure codes from the store', () => {
    it('reads a structured error by its code', () => {
        expect(normalize_failure({ code: 'workshop.revision_conflict', message: 'x' })).toBe('revision_conflict');
        expect(normalize_failure({ code: 'WKS_BOARD_GENERATION', message: 'gone' })).toBe('board_changed');
        expect(normalize_failure({ code: 'workshop.stale_stock', message: 'used' })).toBe('stale_stock');
    });
    it('maps storage and lost-reply failures', () => {
        expect(normalize_failure(new Error('QuotaExceededError'))).toBe('storage_unavailable');
        expect(normalize_failure(new Error('fetch failed'))).toBe('lost_reply');
    });
});
