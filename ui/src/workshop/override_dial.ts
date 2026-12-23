/** Smallest and largest percentage the feed dial writes: a deliberate subset of the firmware's 10…1000. */
export const FEED_DIAL_MIN = 10;
export const FEED_DIAL_MAX = 200;
/** The fixed reference tick. */
export const FEED_DIAL_REFERENCE = 100;
/** A pointer within this many points of the reference latches to it while dragging. */
export const LATCH_POINTS = 2;
/** A status within this many points of the request confirms it. */
export const CONFIRM_TOLERANCE = 0.5;
/** Milliseconds after the write before an unconfirmed change is announced. */
export const CONFIRM_DEADLINE_MS = 2000;
/** Quiet time that ends a wheel or keyboard burst and commits it. */
export const BURST_QUIET_MS = 180;
/** Pointer pixels per percentage point. */
export const PIXELS_PER_POINT = 3;
export const FINE_PIXELS_PER_POINT = 12;
/** Wheel and keyboard step sizes in points. */
export const WHEEL_POINTS = 5;
export const PAGE_POINTS = 5;

/** What the dial shows, as one discriminated state. */
export type DialState =
    | { kind: 'idle'; confirmed: number | null }
    | { kind: 'editing'; confirmed: number; proposed: number; serial: number; pointer: DragAnchor | null; last_input_ms: number }
    | { kind: 'pending'; confirmed: number; target: number; serial: number; sent_ms: number; floor_sequence: number }
    | { kind: 'unconfirmed'; confirmed: number | null; target: number; serial: number };

/** Where a drag started, rebased whenever the fine modifier toggles. */
export interface DragAnchor {
    pointer_id: number;
    start_value: number;
    start_y: number;
    is_fine: boolean;
}

/** One thing the dial asks its owner to do. The reducer never talks to the board itself. */
export type DialEffect =
    | { type: 'send'; percent: number; serial: number; floor_sequence: number }
    | { type: 'request_status' }
    | { type: 'announce'; text: string };

export interface DialStep {
    state: DialState;
    effects: DialEffect[];
}

/** Display text for a reported factor; outside the dial range it says so instead of clamping. */
export function dial_label(percent: number | null): string {
    if (percent === null) return 'Unavailable';
    if (percent > FEED_DIAL_MAX) return `${percent}% · above dial range`;
    if (percent < FEED_DIAL_MIN) return `${percent}% · below dial range`;
    return `${percent}%`;
}

/** True when the reported factor is inside what the dial can write. */
export function is_in_dial_range(percent: number): boolean {
    return percent >= FEED_DIAL_MIN && percent <= FEED_DIAL_MAX;
}

/** Clamps to the dial range and whole percent. */
export function clamp_percent(value: number): number {
    return Math.min(FEED_DIAL_MAX, Math.max(FEED_DIAL_MIN, Math.round(value)));
}

/** Pulls a value within the latch distance onto the reference. */
export function latch_to_reference(value: number): number {
    return Math.abs(value - FEED_DIAL_REFERENCE) <= LATCH_POINTS ? FEED_DIAL_REFERENCE : value;
}

/** Percent proposed by dragging from the anchor; upward (smaller y) raises it. */
export function drag_percent(anchor: DragAnchor, y: number): number {
    const per_point = anchor.is_fine ? FINE_PIXELS_PER_POINT : PIXELS_PER_POINT;
    return latch_to_reference(clamp_percent(anchor.start_value + (anchor.start_y - y) / per_point));
}

/** The factor the owner should display now. */
export function shown_percent(state: DialState): number | null {
    return state.kind === 'editing' ? state.proposed : state.kind === 'pending' ? state.target : state.confirmed;
}

/** Marks the confirmed factor, for example from a fresh status; ignored while an edit is in progress. */
export function observe_idle(state: DialState, percent: number | null): DialStep {
    if (state.kind === 'editing' || state.kind === 'pending') return { state, effects: [] };
    return { state: { kind: 'idle', confirmed: percent }, effects: [] };
}

/** Starts an edit. Returns the same state when the dial cannot be edited (no confirmed factor, or out of range). */
export function press(state: DialState, input: { pointer_id: number; y: number; serial: number; now_ms: number }): DialStep {
    if (state.kind !== 'idle' || state.confirmed === null || !is_in_dial_range(state.confirmed)) return { state, effects: [] };
    const anchor: DragAnchor = { pointer_id: input.pointer_id, start_value: state.confirmed, start_y: input.y, is_fine: false };
    return { state: { kind: 'editing', confirmed: state.confirmed, proposed: state.confirmed, serial: input.serial, pointer: anchor, last_input_ms: input.now_ms }, effects: [] };
}

/** Pointer movement; rebases the anchor when the fine modifier changed. */
export function drag(state: DialState, input: { pointer_id: number; y: number; is_fine: boolean; now_ms: number }): DialStep {
    if (state.kind !== 'editing' || state.pointer === null || state.pointer.pointer_id !== input.pointer_id) return { state, effects: [] };
    const anchor = input.is_fine === state.pointer.is_fine ? state.pointer
        : { pointer_id: input.pointer_id, start_value: state.proposed, start_y: input.y, is_fine: input.is_fine };
    return { state: { ...state, pointer: anchor, proposed: drag_percent(anchor, input.y), last_input_ms: input.now_ms }, effects: [] };
}

/** Wheel or key step. Starts an edit when idle; the owner commits after BURST_QUIET_MS without input. */
export function step(state: DialState, input: { delta_points: number; serial: number; now_ms: number }): DialStep {
    const base = state.kind === 'idle' ? state.confirmed : state.kind === 'editing' ? state.proposed : null;
    if (base === null || (state.kind === 'idle' && !is_in_dial_range(base))) return { state, effects: [] };
    const confirmed = state.kind === 'editing' ? state.confirmed : base;
    const serial = state.kind === 'editing' ? state.serial : input.serial;
    return { state: { kind: 'editing', confirmed, proposed: clamp_percent(base + input.delta_points), serial, pointer: null, last_input_ms: input.now_ms }, effects: [] };
}

/** Home restores the reference; it only edits, it does not send. */
export function reset_to_reference(state: DialState, input: { serial: number; now_ms: number }): DialStep {
    if (state.kind !== 'idle' && state.kind !== 'editing') return { state, effects: [] };
    const confirmed = state.kind === 'editing' ? state.confirmed : state.confirmed;
    if (confirmed === null) return { state, effects: [] };
    return { state: { kind: 'editing', confirmed, proposed: FEED_DIAL_REFERENCE, serial: state.kind === 'editing' ? state.serial : input.serial, pointer: null, last_input_ms: input.now_ms }, effects: [] };
}

/** True when a wheel or key burst has been quiet long enough to commit. */
export function is_burst_done(state: DialState, now_ms: number): boolean {
    return state.kind === 'editing' && state.pointer === null && now_ms - state.last_input_ms >= BURST_QUIET_MS;
}

/** Commit on pointer up or Enter. Identical values send nothing. */
export function commit(state: DialState, input: { now_ms: number; last_sequence: number }): DialStep {
    if (state.kind !== 'editing') return { state, effects: [] };
    if (state.proposed === state.confirmed) return { state: { kind: 'idle', confirmed: state.confirmed }, effects: [] };
    return {
        state: { kind: 'pending', confirmed: state.confirmed, target: state.proposed, serial: state.serial, sent_ms: input.now_ms, floor_sequence: input.last_sequence },
        effects: [{ type: 'send', percent: state.proposed, serial: state.serial, floor_sequence: input.last_sequence }, { type: 'request_status' }],
    };
}

/** Escape, blur, lost capture, hidden tab, target switch or an external factor change during an edit. No write happens. */
export function cancel(state: DialState): DialStep {
    return state.kind === 'editing' ? { state: { kind: 'idle', confirmed: state.confirmed }, effects: [] } : { state, effects: [] };
}

/** Emergency stop: invalidate the edit first; a pending command keeps its serial but can no longer clear anything. */
export function invalidate_for_stop(state: DialState): DialStep {
    if (state.kind === 'editing') return { state: { kind: 'idle', confirmed: state.confirmed }, effects: [] };
    return { state, effects: [] };
}

/** A status reading with its per-connection receipt number. Older receipts than the write's floor never confirm. */
export function observe_status(state: DialState, input: { percent: number | null; sequence: number; now_ms: number }): DialStep {
    if (state.kind === 'editing') {
        // A routine reply during an edit is compatible with the starting value; a different factor means someone else changed it.
        if (input.percent !== null && Math.abs(input.percent - state.confirmed) > CONFIRM_TOLERANCE) return cancel(state);
        return { state, effects: [] };
    }
    if (state.kind === 'pending') {
        if (input.percent === null || input.sequence <= state.floor_sequence) return { state, effects: [] };
        if (Math.abs(input.percent - state.target) <= CONFIRM_TOLERANCE) return { state: { kind: 'idle', confirmed: input.percent }, effects: [] };
        return { state, effects: [] };
    }
    if (state.kind === 'unconfirmed') {
        if (input.percent === null) return { state, effects: [] };
        return { state: { kind: 'idle', confirmed: input.percent }, effects: [] };
    }
    return { state: { kind: 'idle', confirmed: input.percent }, effects: [] };
}

/** Called on a timer; ends a pending write once, announcing uncertainty, and asks for a read-only resync. Never resends. */
export function tick(state: DialState, now_ms: number): DialStep {
    if (state.kind !== 'pending' || now_ms - state.sent_ms < CONFIRM_DEADLINE_MS) return { state, effects: [] };
    return {
        state: { kind: 'unconfirmed', confirmed: state.confirmed, target: state.target, serial: state.serial },
        effects: [{ type: 'announce', text: 'Feed change unconfirmed' }, { type: 'request_status' }],
    };
}

/** The write itself failed (transport error or refusal). */
export function send_failed(state: DialState, serial: number): DialStep {
    if (state.kind !== 'pending' || state.serial !== serial) return { state, effects: [] };
    return { state: { kind: 'idle', confirmed: state.confirmed }, effects: [{ type: 'announce', text: 'Feed change not sent' }] };
}

/** The command text for a percentage: exactly one `M220 S<integer>`, or null when the value cannot be written. */
export function feed_command(percent: number): string | null {
    return Number.isInteger(percent) && percent >= FEED_DIAL_MIN && percent <= FEED_DIAL_MAX ? `M220 S${percent}` : null;
}

/**
 * A spindle override adapter: only a profile implementing both reads and writes makes the spindle dial editable.
 * The generic board has none, so its dial is read-only.
 */
export interface SpindleOverrideAdapter {
    board_id: string;
    min_percent: number;
    max_percent: number;
    read_percent(): number | null;
    write_percent(percent: number): string;
}

/** Prepare an absolute change only for a matching profile with a readable independent override. */
export function spindle_change(adapter: SpindleOverrideAdapter | null, input: {
    board_id: string; percent: number; serial: number; now_ms: number; last_sequence: number;
}): { step: DialStep; command: string | null } | null {
    if (!adapter || adapter.board_id !== input.board_id || typeof adapter.read_percent !== 'function'
        || typeof adapter.write_percent !== 'function' || !Number.isInteger(adapter.min_percent)
        || !Number.isInteger(adapter.max_percent) || adapter.min_percent > adapter.max_percent || !Number.isFinite(input.percent)) return null;
    const confirmed = adapter.read_percent();
    if (confirmed === null || !Number.isFinite(confirmed)) return null;
    const proposed = Math.max(adapter.min_percent, Math.min(adapter.max_percent, Math.round(input.percent)));
    const step = commit({ kind: 'editing', confirmed, proposed, serial: input.serial, pointer: null, last_input_ms: input.now_ms }, input);
    return { step, command: step.state.kind === 'pending' ? adapter.write_percent(step.state.target) : null };
}
