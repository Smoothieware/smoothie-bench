/** Decides which animation frames are worth drawing: all of them for a moment after anything happens, otherwise only a few
 * a second, which still picks up a late texture or any change no event announced. */
export const AWAKE_MS = 600;
export const IDLE_FRAME_MS = 250;
/** A fan turning alone is drawn this often (20 a second): smooth enough to look alive, a third of the cost of 60. */
export const SPIN_FRAME_MS = 50;

/** Counters for development: how many frames were drawn and how many were skipped, and why. Injected so production carries no global. */
export interface GateCounters {
    drawn: number;
    skipped_idle: number;
    skipped_hidden: number;
}

export class RenderGate {
    /** The last visual revision seen; anything that changes what is drawn (a snapshot, a layout, a model change) bumps it. */
    private revision = 0;
    public readonly counters: GateCounters = { drawn: 0, skipped_idle: 0, skipped_hidden: 0 };
    private readonly sink: ((counters: Readonly<GateCounters>) => void) | null;

    private awake_until = 0;
    private last_drawn = Number.NEGATIVE_INFINITY;
    private readonly events = ['pointermove', 'pointerdown', 'pointerup', 'wheel', 'keydown', 'resize'] as const;

    public constructor(private readonly target: EventTarget, private readonly clock: () => number = () => performance.now(), sink: ((counters: Readonly<GateCounters>) => void) | null = null, private readonly is_hidden: () => boolean = () => typeof document !== 'undefined' && document.hidden) {
        this.sink = sink;
        for (const name of this.events) target.addEventListener(name, this.wake, { capture: true, passive: true });
        this.wake();
    }

    public readonly wake = (): void => { this.awake_until = this.clock() + AWAKE_MS; };
    /** Asks for exactly one more frame (a texture or a light changed, nothing moves): cheaper than waking for AWAKE_MS. */
    public readonly request_frame = (): void => { this.is_frame_requested = true; };
    private is_frame_requested = false;

    /** Tells the gate what is on screen now. A new revision wakes it; an unchanged one costs nothing. */
    public set_revision(revision: number): void {
        if (revision === this.revision) return;
        this.revision = revision;
        this.wake();
    }

    /** Draws or skips one animation frame, counting both. A hidden tab never draws. */
    public should_draw(is_moving: boolean, is_only_spinning = false): boolean {
        const draw = this.decide(is_moving, is_only_spinning);
        if (draw) this.counters.drawn++;
        this.sink?.(this.counters);
        return draw;
    }

    private decide(is_moving: boolean, is_only_spinning: boolean): boolean {
        if (this.is_hidden()) { this.counters.skipped_hidden++; return false; }
        const now = this.clock();
        if (this.is_frame_requested) { this.is_frame_requested = false; this.last_drawn = now; return true; }
        if (is_only_spinning) {
            if (now < this.awake_until) { this.last_drawn = now; return true; }
            if (now - this.last_drawn < SPIN_FRAME_MS) { this.counters.skipped_idle++; return false; }
            this.last_drawn = now;
            return true;
        }
        if (is_moving) this.wake();
        if (now >= this.awake_until && now - this.last_drawn < IDLE_FRAME_MS) { this.counters.skipped_idle++; return false; }
        this.last_drawn = now;
        return true;
    }

    public dispose(): void {
        for (const name of this.events) this.target.removeEventListener(name, this.wake, { capture: true });
    }
}
