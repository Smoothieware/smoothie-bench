// External
import { describe, expect, it, vi } from 'vitest';

// Ours
import { use_keyboard_move } from '../workshop/use_keyboard_move';

describe('keyboard move Escape', () => {
    it('sends exactly one move back to the original place and ends the mode', async () => {
        const from = { surface: { slot: 'slot_1', x_mm: 100, y_mm: 200, yaw_deg: 0, stacked_on: null } };
        let at: unknown = from;
        const move = vi.fn(async (_id: string, to: unknown) => { at = to; });
        const mover = use_keyboard_move({ where: () => at as never, move: move as never, shift: vi.fn(async () => undefined) });
        mover.begin('item_1');
        expect(mover.moving.value).not.toBeNull();
        mover.handle(new KeyboardEvent('keydown', { key: 'ArrowRight' }));
        await Promise.resolve(); await Promise.resolve(); await Promise.resolve();
        expect(move).toHaveBeenCalledTimes(1);
        mover.handle(new KeyboardEvent('keydown', { key: 'Escape' }));
        for (let i = 0; i < 6; i++) await Promise.resolve();
        expect(mover.moving.value).toBeNull();
        expect(move).toHaveBeenCalledTimes(2);
        expect(move.mock.calls[1]![1]).toEqual(from);
        expect(mover.cancel()).toBe(false);
    });
});

it('does not send an empty cancellation or replace another player’s move', async () => {
    const from = { surface: { slot: 'a', x_mm: 100, y_mm: 200, yaw_deg: 0, stacked_on: null } };
    let at = from;
    const move = vi.fn(async () => undefined);
    const mover = use_keyboard_move({ where: () => at, move, shift: move });
    mover.begin('tool');
    mover.cancel();
    await Promise.resolve();
    mover.begin('tool');
    at = { surface: { ...from.surface, x_mm: 300 } };
    mover.cancel();
    await Promise.resolve();
    expect(move).not.toHaveBeenCalled();
});
