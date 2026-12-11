/** Decides which animation frames are worth drawing: all of them for a moment after anything happens, otherwise only a few
 * a second, which still picks up a late texture or any change no event announced. */
export const AWAKE_MS = 600;
export const IDLE_FRAME_MS = 250;

export class RenderGate {
    private awake_until = 0;
    private last_drawn = Number.NEGATIVE_INFINITY;
    private readonly events = ['pointermove', 'pointerdown', 'pointerup', 'wheel', 'keydown', 'resize'] as const;

    public constructor(private readonly target: EventTarget, private readonly clock: () => number = () => performance.now()) {
        for (const name of this.events) target.addEventListener(name, this.wake, { capture: true, passive: true });
        this.wake();
    }

    public readonly wake = (): void => { this.awake_until = this.clock() + AWAKE_MS; };

    public should_draw(is_moving: boolean): boolean {
        const now = this.clock();
        if (is_moving) this.wake();
        if (now >= this.awake_until && now - this.last_drawn < IDLE_FRAME_MS) return false;
        this.last_drawn = now;
        return true;
    }

    public dispose(): void {
        for (const name of this.events) this.target.removeEventListener(name, this.wake, { capture: true });
    }
}
