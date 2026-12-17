// External
import { describe, expect, it } from 'vitest';

// Ours
import { MotionSchedule } from '../workshop/motion_schedule';

/** A schedule on a clock the test moves by hand. */
function make(): { clock: { now: number }; schedule: MotionSchedule } {
    const clock = { now: 0 };
    return { clock, schedule: new MotionSchedule(() => clock.now) };
}
const ids = (count: number): { id: string; binding: string }[] => Array.from({ length: count }, (_, i) => ({ id: `m${i}`, binding: 's' }));

describe('motion schedule', () => {
    it('never runs more than four reads and serves every machine in turn', () => {
        const { clock, schedule } = make();
        schedule.reconcile(ids(12));
        const served = new Set<string>();
        for (let step = 0; step < 40; step++) {
            const { start } = schedule.plan(null);
            expect(schedule.active_count).toBeLessThanOrEqual(4);
            for (const ticket of start) { served.add(ticket.id); schedule.finish(ticket, 'ok'); }
            clock.now += 250;
        }
        expect(served.size).toBe(12);
    });

    it('keeps one slot for the focused machine', () => {
        const { schedule } = make();
        schedule.reconcile(ids(12));
        const { start } = schedule.plan('m11');
        expect(start.map(t => t.id)).toContain('m11');
        expect(start).toHaveLength(4);
    });

    it('backs off 0.5, 1, 2 then 5 s and resets after a good reading', () => {
        const { clock, schedule } = make();
        schedule.reconcile(ids(1));
        const gaps: number[] = [];
        let ticket = schedule.plan(null).start[0]!;
        for (let failure = 0; failure < 5; failure++) {
            const at = clock.now;
            schedule.finish(ticket, 'transport');
            let started = schedule.plan(null).start;
            while (started.length === 0) { clock.now += 50; started = schedule.plan(null).start; }
            gaps.push(clock.now - at);
            ticket = started[0]!;
        }
        expect(gaps).toEqual([500, 1000, 2000, 5000, 5000]);
        schedule.finish(ticket, 'ok');
        clock.now += 250;
        expect(schedule.plan(null).start).toHaveLength(1);
    });

    it('asks a read past its 5 s deadline to abort but keeps its slot until it settles', () => {
        const { clock, schedule } = make();
        schedule.reconcile(ids(1));
        const [ticket] = schedule.plan(null).start;
        clock.now += 5000;
        expect(schedule.plan(null).abort).toEqual([ticket]);
        expect(schedule.active_count).toBe(1);
        schedule.finish(ticket!, 'aborted');
        expect(schedule.active_count).toBe(0);
    });

    it('ignores a reply that arrives after its machine was rebound', () => {
        const { schedule } = make();
        schedule.reconcile([{ id: 'a', binding: 'one' }]);
        const [ticket] = schedule.plan(null).start;
        schedule.reconcile([{ id: 'a', binding: 'two' }]);
        expect(schedule.is_current(ticket!)).toBe(false);
        expect(schedule.active_count).toBe(1);
        schedule.finish(ticket!, 'ok');
        expect(schedule.stats().ignored_completions).toBe(1);
        expect(schedule.active_count).toBe(0);
    });

    it('does not burst after a hidden tab comes back', () => {
        const { clock, schedule } = make();
        schedule.reconcile(ids(8));
        schedule.suspend();
        clock.now += 60000;
        schedule.resume();
        expect(schedule.plan(null).start.length).toBeLessThanOrEqual(4);
    });

    it('serves healthy machines on time for 30 s while three fail and one hangs (twelve machines)', () => {
        const { clock, schedule } = make();
        schedule.reconcile(ids(12));
        const reads = new Map<string, number>();
        const pending: { ticket: ReturnType<MotionSchedule['plan']>['start'][number]; done_at: number; outcome: 'ok' | 'transport' | 'aborted' }[] = [];
        let max_active = 0;
        for (; clock.now <= 30000; clock.now += 50) {
            for (const entry of [...pending]) {
                if (entry.done_at > clock.now) continue;
                pending.splice(pending.indexOf(entry), 1);
                schedule.finish(entry.ticket, entry.outcome);
                if (entry.outcome === 'ok') reads.set(entry.ticket.id, (reads.get(entry.ticket.id) ?? 0) + 1);
            }
            const { start, abort } = schedule.plan('m0');
            for (const ticket of abort) { const hung = pending.find(p => p.ticket === ticket); if (hung) { hung.done_at = clock.now; hung.outcome = 'aborted'; } }
            for (const ticket of start) {
                const index = Number(ticket.id.slice(1));
                if (index === 11) pending.push({ ticket, done_at: Infinity, outcome: 'ok' });
                else if (index >= 8) pending.push({ ticket, done_at: clock.now + 100, outcome: 'transport' });
                else pending.push({ ticket, done_at: clock.now + 100, outcome: 'ok' });
            }
            max_active = Math.max(max_active, schedule.active_count);
        }
        expect(max_active).toBeLessThanOrEqual(4);
        // Eight healthy machines share the free slots: each is read at least 10 times in 30 s and the focused one most.
        for (let index = 0; index < 8; index++) expect(reads.get(`m${index}`) ?? 0).toBeGreaterThanOrEqual(10);
        expect(reads.get('m0') ?? 0).toBeGreaterThan(reads.get('m7') ?? 0);
        expect(reads.get('m11') ?? 0).toBe(0);
    });
});
