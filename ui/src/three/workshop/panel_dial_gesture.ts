// Ours
import * as dial from '../../workshop/override_dial';

/** The shortest time between two readings asked for by a hand resting on a dial; a reading stays fresh for two seconds. */
const WARM_MS = 1000;

/** How long the dial's own read-back stays usable, ms. */
const SEEN_FRESH_MS = 2000;

/** What the gesture needs from its owner; the gesture itself never talks to a board or to Three.js. */
export interface DialHost {
    now: () => number;
    /** The fresh confirmed factor of the machine's board, or null when unknown or stale (the dial then cannot be grabbed). */
    fresh_percent: (item_id: string) => number | null;
    /** Asks for a fresh read so the next press can work. */
    request_read: (item_id: string) => void;
    /** Sends one feed write. The owner reports what it observes through `observe`. */
    commit: (item_id: string, percent: number, floor_sequence: number) => void;
    /** Redraws the dial of an item. */
    show: (item_id: string, view: { confirmed: number | null; requested: number | null; is_pending: boolean }) => void;
    /** Number next to the pointer while editing; null clears it. */
    label: (text: string | null, x: number, y: number) => void;
    announce: (text: string) => void;
    /** Capture the pointer for the gesture. */
    capture: (pointer_id: number) => void;
    release: (pointer_id: number) => void;
}

/** The pointer or key edits of every dial in the room, one state per machine so machines never share an edit. */
export class DialGesture {
    private readonly states = new Map<string, dial.DialState>();
    private active: { item_id: string; pointer_id: number } | null = null;
    private serial = 0;
    private warmed = new Map<string, number>();
    private seen_at = new Map<string, number>();
    private last_sequence = new Map<string, number>();

    private readonly listeners = new Set<(id: string) => void>();

    public constructor(private readonly host: DialHost) {}

    /** Keep keyboard readouts synchronized with asynchronous acknowledgements. */
    public listen(callback: (id: string) => void): () => void {
        this.listeners.add(callback);
        return () => this.listeners.delete(callback);
    }

    /** True while a pointer drag owns the dial. */
    public get is_busy(): boolean { return this.active !== null; }

    private state_of(item_id: string): dial.DialState {
        return this.states.get(item_id) ?? { kind: 'idle', confirmed: this.host.fresh_percent(item_id) };
    }

    private store(item_id: string, step: dial.DialStep): void {
        this.states.set(item_id, step.state);
        for (const effect of step.effects) {
            if (effect.type === 'send') this.host.commit(item_id, effect.percent, effect.floor_sequence);
            else if (effect.type === 'announce') this.host.announce(effect.text);
            else if (step.state.kind !== 'pending') this.host.request_read(item_id);
        }
        this.draw(item_id);
    }

    private draw(item_id: string): void {
        const state = this.state_of(item_id);
        const shown = dial.shown_percent(state);
        for (const notify of this.listeners) notify(item_id);
        this.host.show(item_id, {
            confirmed: state.confirmed,
            requested: state.kind === 'editing' || state.kind === 'pending' ? shown : null,
            is_pending: state.kind === 'pending',
        });
    }

    /** Makes sure the idle state mirrors the fresh board reading. */
    private sync_idle(item_id: string): void {
        const state = this.state_of(item_id);
        // The shared reading wins; a dial's own short read-back (a hand resting on it) counts only while it is fresh.
        if (state.kind === 'idle') this.states.set(item_id, { kind: 'idle', confirmed: this.host.fresh_percent(item_id) ?? (this.host.now() - (this.seen_at.get(item_id) ?? -Infinity) < SEEN_FRESH_MS ? state.confirmed : null) });
    }

    /** The dial's state, for tests. */
    public state(item_id: string): dial.DialState { return this.state_of(item_id); }

    /** A hand resting over a dial keeps a reading fresh (one request per second at most), so a press can grab at once. */
    public warm(item_id: string): void {
        const now = this.host.now();
        if (now - (this.warmed.get(item_id) ?? -Infinity) < WARM_MS || this.active !== null) return;
        this.warmed.set(item_id, now);
        this.host.request_read(item_id);
    }

    /** Pointer press on a dial. Returns false when the dial cannot be grabbed (no fresh reading, out of range, busy). */
    public press(item_id: string, event: { pointerId: number; clientY: number; clientX: number }): boolean {
        if (this.active !== null) return false;
        this.sync_idle(item_id);
        const step = dial.press(this.state_of(item_id), { pointer_id: event.pointerId, y: event.clientY, serial: ++this.serial, now_ms: this.host.now() });
        if (step.state.kind !== 'editing') { this.host.request_read(item_id); return false; }
        this.active = { item_id, pointer_id: event.pointerId };
        this.host.capture(event.pointerId);
        this.store(item_id, step);
        this.host.label(dial.dial_label(dial.shown_percent(step.state)), event.clientX, event.clientY);
        return true;
    }

    public move(event: { pointerId: number; clientY: number; clientX: number; shiftKey: boolean }): void {
        if (this.active === null || this.active.pointer_id !== event.pointerId) return;
        const { item_id } = this.active;
        const step = dial.drag(this.state_of(item_id), { pointer_id: event.pointerId, y: event.clientY, is_fine: event.shiftKey, now_ms: this.host.now() });
        this.store(item_id, step);
        this.host.label(dial.dial_label(dial.shown_percent(step.state)), event.clientX, event.clientY);
    }

    /** Pointer up commits. */
    public up(event: { pointerId: number }): void {
        if (this.active === null || this.active.pointer_id !== event.pointerId) return;
        const { item_id, pointer_id } = this.active;
        this.active = null;
        this.host.release(pointer_id);
        this.host.label(null, 0, 0);
        this.store(item_id, dial.commit(this.state_of(item_id), { now_ms: this.host.now(), last_sequence: this.last_sequence.get(item_id) ?? 0 }));
    }

    /** Escape, blur, lost capture, hidden tab, target switch or an external change: no write happens. */
    public cancel(): void {
        if (this.active !== null) this.host.release(this.active.pointer_id);
        this.active = null;
        this.host.label(null, 0, 0);
        for (const [item_id, state] of this.states) if (state.kind === 'editing') this.store(item_id, dial.cancel(state));
    }

    /** The emergency stop invalidates every edit first; an eventual pointer up then has no effect. */
    public invalidate_for_stop(item_id: string | null): void {
        for (const [id, state] of this.states) {
            if (item_id !== null && id !== item_id) continue;
            if (this.active?.item_id === id) { this.host.release(this.active.pointer_id); this.active = null; this.host.label(null, 0, 0); }
            if (state.kind === 'pending' || state.kind === 'unconfirmed') {
                this.states.set(id, { kind: 'idle', confirmed: null });
                this.seen_at.delete(id);
                this.draw(id);
            } else this.store(id, dial.invalidate_for_stop(state));
        }
    }

    /** Wheel over a dial. Returns true when the dial consumed it. Wheel and key bursts commit after 180 ms of quiet via `tick`. */
    public step(item_id: string, delta_points: number): boolean {
        this.sync_idle(item_id);
        const next = dial.step(this.state_of(item_id), { delta_points, serial: ++this.serial, now_ms: this.host.now() });
        if (next.state.kind !== 'editing') { this.host.request_read(item_id); return false; }
        this.store(item_id, next);
        return true;
    }

    /** Home restores 100 in the edit only; it is committed like any burst. */
    public reset(item_id: string): boolean {
        this.sync_idle(item_id);
        const next = dial.reset_to_reference(this.state_of(item_id), { serial: ++this.serial, now_ms: this.host.now() });
        if (next.state.kind !== 'editing') {
            if (next.state.kind === 'idle') {
                this.host.announce('Reading the feed. Press Home again when the value appears.');
                this.host.request_read(item_id);
            }
            return true;
        }
        this.store(item_id, next);
        return true;
    }

    /** The owner saw a status: the confirmation path. `sequence` increases within one connection. */
    public observe(item_id: string, percent: number | null, sequence: number): void {
        if (sequence <= (this.last_sequence.get(item_id) ?? -1)) return;
        const state = this.state_of(item_id);
        if (state.kind === 'pending') {
            const expired = dial.tick(state, this.host.now());
            if (expired.state !== state) { this.store(item_id, expired); return; }
        }
        if (percent !== null) this.seen_at.set(item_id, this.host.now());
        this.last_sequence.set(item_id, Math.max(sequence, this.last_sequence.get(item_id) ?? 0));
        this.store(item_id, dial.observe_status(this.state_of(item_id), { percent, sequence, now_ms: this.host.now() }));
        if (this.state_of(item_id).kind === 'idle') this.states.set(item_id, { kind: 'idle', confirmed: percent ?? this.host.fresh_percent(item_id) });
        this.draw(item_id);
    }

    /** The shared reading changed: an idle dial follows it. Edits and pending writes are left alone. */
    public observe_reading(item_id: string): void {
        const state = this.state_of(item_id);
        if (state.kind === 'editing') {
            const percent = this.host.fresh_percent(item_id);
            if (percent === null || Math.abs(percent - state.confirmed) <= dial.CONFIRM_TOLERANCE) return;
            this.cancel();
        } else if (state.kind !== 'idle' && state.kind !== 'unconfirmed') return;
        this.states.set(item_id, { kind: 'idle', confirmed: this.host.fresh_percent(item_id) });
        this.draw(item_id);
    }

    /** Do not count the socket handshake against the observation deadline. */
    public opening(id: string): void {
        const state = this.states.get(id);
        if (state?.kind === 'pending') state.sent_ms = Infinity;
    }

    /** Start the confirmation deadline only after the actual send. */
    public sent(id: string): void {
        const state = this.states.get(id);
        if (state?.kind === 'pending') state.sent_ms = this.host.now();
    }

    /** Commit a keyboard burst immediately. */
    public enter(id: string): void {
        this.store(id, dial.commit(this.state_of(id), { now_ms: this.host.now(), last_sequence: this.last_sequence.get(id) ?? 0 }));
    }

    /** The write failed outright. */
    public failed(item_id: string): void {
        const state = this.state_of(item_id);
        if (state.kind === 'pending') this.store(item_id, dial.send_failed(state, state.serial));
    }

    /** Run on a timer: commits finished bursts and ends overdue writes. */
    public tick(): void {
        const now_ms = this.host.now();
        for (const [item_id, state] of this.states) {
            if (this.active?.item_id === item_id) continue;
            if (state.kind === 'idle' && state.confirmed !== null && this.host.fresh_percent(item_id) === null
                && now_ms - (this.seen_at.get(item_id) ?? -Infinity) >= SEEN_FRESH_MS) {
                this.states.set(item_id, { kind: 'idle', confirmed: null });
                this.draw(item_id);
                continue;
            }
            const step = dial.is_burst_done(state, now_ms) ? dial.commit(state, { now_ms, last_sequence: this.last_sequence.get(item_id) ?? 0 }) : dial.tick(state, now_ms);
            // This runs every animation frame: an unchanged dial is not redrawn, or the renderer never gets to rest.
            if (step.state === state && step.effects.length === 0) continue;
            this.store(item_id, step);
        }
    }

    /** Forget one machine, for example when it is removed or its board changes. */
    public forget(item_id: string): void {
        if (this.active?.item_id === item_id) this.cancel();
        this.states.delete(item_id);
        this.draw(item_id);
        this.last_sequence.delete(item_id); this.warmed.delete(item_id); this.seen_at.delete(item_id);
    }
}
