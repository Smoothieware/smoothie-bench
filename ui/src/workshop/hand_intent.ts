/** A pointer owns the press until cancellation or release. A submitted move owns no pointer. */
export type HandIntent =
    | { kind: 'idle' }
    | { kind: 'pressed' | 'carrying'; pointer: number; x: number; y: number; threshold: number }
    | { kind: 'pending'; proposal: number };

/** Ignore jitter and foreign pointers, including a release with no intervening move. */
export function travel(state: HandIntent, event: Pick<PointerEvent, 'pointerId' | 'clientX' | 'clientY'>): HandIntent {
    if (state.kind !== 'pressed' || event.pointerId !== state.pointer) return state;
    if (Math.hypot(event.clientX - state.x, event.clientY - state.y) <= state.threshold) return state;
    return { ...state, kind: 'carrying' };
}

/** A continuous wheel stream is local to one hand gesture. */
export class TurnWheel {
    private remainder = 0;
    private fine = false;

    /** Return degrees, discarding excess whole notches on a large fling. */
    public degrees(event: Pick<WheelEvent, 'deltaMode' | 'deltaX' | 'deltaY' | 'shiftKey'>): number {
        const delta = event.deltaY || event.deltaX;
        if (event.shiftKey !== this.fine || delta * this.remainder < 0) this.remainder = 0;
        this.fine = event.shiftKey;
        this.remainder += event.deltaMode === 0 ? delta : Math.sign(delta) * Math.max(1, Math.abs(delta) / 3) * 40;
        const steps = Math.trunc(this.remainder / 40);
        this.remainder %= 40;
        return steps === 0 ? 0 : Math.max(-4, Math.min(4, steps)) * (this.fine ? 1 : 15);
    }
}

export interface Point { x: number; y: number }

/** Accumulate pointer displacement before subtracting the rotated grip. */
export class FineMotion {
    private last?: Point;
    private at?: Point;
    private key = '';

    /** Rebase at receiver changes. Changing speed never changes the current position. */
    public update(input: Point & { key: string; fine: boolean }): Point {
        const speed = input.fine ? 0.1 : 1;
        if (!this.at || !this.last || this.key !== input.key) this.at = { x: input.x, y: input.y };
        else this.at = { x: this.at.x + speed * (input.x - this.last.x), y: this.at.y + speed * (input.y - this.last.y) };
        this.last = input;
        this.key = input.key;
        return this.at;
    }
}
