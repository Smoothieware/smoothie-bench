// Ours
import type {
    CollisionEvidence, InspectionSection, PartTracePage, PartTraceRecord, SessionWarning, WarningJournal, WorkpieceSummary,
} from '@shared-types/generated';
import type { SbibGeometry } from '../format/sbib';
import type { SectionRequest } from '../services/WorkpieceService';
import type { ServiceResult } from '../services/result';

/**
 * Inspection state of one machine close-up (plan improve-6 section 1): the primary tool, the persistent overlays
 * and the temporary comparison, plus the request discipline. Requests carry a serial; only the newest answer
 * for the identity it was asked for is ever shown. Nothing here changes the simulation.
 */

export type SectionAxis = 'x' | 'y' | 'z';

/** Where the inspection reads from: the session and the stock as the room displays it. */
export interface InspectionTarget {
    session: string;
    piece: WorkpieceSummary;
    generation: number;
    paused?: boolean;
    time_us?: number;
}

/** What the scene draws; replaced, never mutated, whenever anything changes. */
export interface InspectionPresentation {
    section: { axis: SectionAxis; coordinate_mm: number; keep_positive: boolean } | null;
    /** The newest section answer for the current identity and plane, labelled with its own coordinate. */
    section_image: { section: InspectionSection; ids: Uint8Array; baseline_ids: Uint8Array | null } | null;
    comparing: boolean;
    baseline: SbibGeometry | null;
    baseline_problem: string | null;
    trace: boolean;
    trace_records: readonly PartTraceRecord[];
    trace_gap: string | null;
    speed_colour: boolean;
    totals: { elapsed_us: number; total_tip_mm: number } | null;
    /** Collision occurrences of this session, one per journal occurrence. */
    collisions: readonly CollisionMarker[];
    busy: boolean;
    problem: string | null;
}

/** The service calls the controller needs (the workpiece service implements them). */
export interface InspectionPort {
    listen?: (session: string, receive: (warning: SessionWarning) => void, recover: () => void) => () => void;
    section: (session: string, piece: string, request: SectionRequest, signal: AbortSignal) => Promise<ServiceResult<InspectionSection>>;
    baseline: (session: string, piece: string, epoch: number, signal: AbortSignal) => Promise<ServiceResult<SbibGeometry>>;
    trace: (session: string, piece: string, cursor: { after?: number; before?: number; limit?: number }, signal: AbortSignal) => Promise<ServiceResult<PartTracePage>>;
    decode: (section: InspectionSection) => Uint8Array | null;
    warnings: (session: string, generation: number, from_index: number, signal: AbortSignal) => Promise<ServiceResult<WarningJournal>>;
}

/** One collision occurrence as the room marks it. */
export interface CollisionMarker {
    warning_id: string;
    sim_time_us: number;
    message: string;
    tool_id: string | null;
    evidence: CollisionEvidence;
}

/** Timer seam so the queue is testable without real time. */
export interface Clock {
    set: (run: () => void, ms: number) => unknown;
    clear: (handle: unknown) => void;
}

const DEBOUNCE_MS = 100;
const TRACE_POLL_MS = 250;
/** A settled section answered busy is asked again after this, at most `BUSY_RETRIES` times in a row. */
const BUSY_RETRY_MS = 250;
const BUSY_RETRIES = 8;
/** A starting stock the simulator was too busy or slow to send is asked again while comparing. */
const BASELINE_RETRY_MS = 500;
const BASELINE_RETRIES = 6;
const TRANSIENT = new Set(['inspection_busy', 'simulator_stalled']);
/** Records kept in the browser: the simulator holds 65,536; two pages more than the visible range is enough. */
const TRACE_KEEP = 65_536;

const EMPTY: InspectionPresentation = {
    section: null, section_image: null, comparing: false, baseline: null, baseline_problem: null, trace: false,
    trace_records: [], trace_gap: null, speed_colour: false, totals: null, collisions: [], busy: false, problem: null,
};
const WARNING_POLL_MS = 1000;
const MAX_MARKERS = 16;

/** Collision occurrences of a journal page, by occurrence id: a repeated snapshot never makes a second marker. */
export function merge_collisions(kept: readonly CollisionMarker[], journal: Pick<WarningJournal, 'items'>): CollisionMarker[] {
    const known = new Set(kept.map(marker => marker.warning_id));
    const added: CollisionMarker[] = [];
    for (const item of journal.items) {
        const evidence = item.context.collision;
        if (!evidence || known.has(item.warning_id)) continue;
        known.add(item.warning_id);
        added.push({ warning_id: item.warning_id, sim_time_us: item.sim_time_us, message: item.message, tool_id: item.context.tool_id, evidence });
    }
    if (added.length === 0) return kept as CollisionMarker[];
    return [...kept, ...added].slice(-MAX_MARKERS);
}

/** Stable key of the stock as displayed: a different key means every cached answer is someone else's. */
export function identity_key(target: InspectionTarget): string {
    const { piece } = target;
    return JSON.stringify([target.session, target.generation, piece.id, piece.epoch, piece.origin_in_machine_mm]);
}

/** Largest absolute component of a part-frame normal picks the plane axis; ties go X, then Y, then Z. */
export function axis_of_normal(normal: readonly [number, number, number]): SectionAxis {
    const [x, y, z] = normal.map(Math.abs);
    if (x >= y && x >= z) return 'x';
    return y >= z ? 'y' : 'z';
}

/** Average speed of a record in mm/min, `null` when it took no simulated time (a discontinuity). */
export function record_speed_mm_min(record: PartTraceRecord): number | null {
    const elapsed = record.t1_us - record.t0_us;
    if (elapsed <= 0) return null;
    const [a, b] = [record.from_mm, record.to_mm];
    return 60_000_000 * Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]) / elapsed;
}

/** Merges a page into retained records by sequence: a repeated record never appears twice. */
export function merge_trace(kept: readonly PartTraceRecord[], page: readonly PartTraceRecord[]): PartTraceRecord[] {
    const by_sequence = new Map(kept.map(record => [record.sequence, record]));
    for (const record of page) by_sequence.set(record.sequence, record);
    const merged = [...by_sequence.values()].sort((a, b) => a.sequence - b.sequence);
    return merged.length > TRACE_KEEP ? merged.slice(merged.length - TRACE_KEEP) : merged;
}

/** Index pairs of records that must not be joined: a sequence jump or a nonzero move in zero time. */
export function trace_breaks(records: readonly PartTraceRecord[]): number[] {
    const breaks: number[] = [];
    for (let i = 1; i < records.length; i += 1) {
        const [a, b] = [records[i - 1], records[i]];
        if (b.sequence !== a.sequence + 1) breaks.push(i);
    }
    return breaks;
}

/** Creates the controller; `publish` receives every new presentation. */
export function create_part_inspection(port: InspectionPort, publish: (state: InspectionPresentation) => void, clock: Clock = {
    set: (run, ms) => setTimeout(run, ms), clear: handle => clearTimeout(handle as ReturnType<typeof setTimeout>),
}) {
    let state: InspectionPresentation = EMPTY;
    let target: InspectionTarget | null = null;
    let key = '';
    let serial = 0;
    let running: AbortController | null = null;
    let replacement: { quality: SectionRequest['quality'] } | null = null;
    let debounce: unknown = null;
    let busy_retries = 0;
    let baseline_retries = 0;
    let baseline_timer: unknown = null;
    let baseline_request: AbortController | null = null;
    let trace_request: AbortController | null = null;
    let trace_timer: unknown = null;
    let trace_epoch: number | null = null;
    let trace_next: number | undefined;
    let trace_oldest = 0;
    let trace_wants_older = false;
    let trace_caught_up = false;
    let journal_timer: unknown = null;
    let journal_request: AbortController | null = null;
    let journal_cursor = 0;
    let stop_listening: (() => void) | undefined;
    let missed = false;
    const dismissed = new Set<string>();

    function receive(items: SessionWarning[]): void {
        const collisions = merge_collisions(state.collisions, { items: items.filter(item => !dismissed.has(item.warning_id)) });
        if (collisions !== state.collisions) set({ collisions });
    }
    let journal_scope = '';

    function set(patch: Partial<InspectionPresentation>): void {
        state = { ...state, ...patch };
        publish(state);
    }

    /** One running request and at most one replacement: the newest intent always wins. */
    function ask_section(quality: SectionRequest['quality']): void {
        if (!target || !state.section) return;
        if (running) { replacement = { quality: replacement?.quality === 'settled' ? 'settled' : quality }; return; }
        const asked = { serial: ++serial, key, plane: state.section };
        const { session, piece } = target;
        const request = new AbortController();
        running = request;
        set({ busy: true });
        const base: SectionRequest = { axis: asked.plane.axis, coordinate_mm: asked.plane.coordinate_mm, source: 'current', quality, epoch: piece.epoch };
        const comparing = state.comparing;
        void port.section(session, piece.id, base, request.signal).then(async current => {
            const baseline = current.is_ok && comparing && !request.signal.aborted && asked.serial === serial
                ? await port.section(session, piece.id, { ...base, source: 'baseline' }, request.signal)
                : null;
            if (asked.serial !== serial || asked.key !== key) return;
            if (state.section?.axis !== asked.plane.axis || state.section.coordinate_mm !== asked.plane.coordinate_mm) return;
            if (!current.is_ok) {
                // Stale, busy or failed: drop this answer only, keep the last labelled image.
                const busy = current.error.code === 'inspection_busy';
                set({ problem: busy ? 'Inspection busy: showing the last result' : current.error.message });
                // A busy settled answer is asked again so the plane does not stay on "reading" after release.
                if (busy && quality === 'settled' && busy_retries < BUSY_RETRIES && debounce === null) {
                    busy_retries += 1;
                    debounce = clock.set(() => { debounce = null; if (!replacement) ask_section('settled'); }, BUSY_RETRY_MS);
                }
                return;
            }
            const result = current.value;
            if (result.generation !== target?.generation || result.piece_id !== piece.id || result.epoch !== piece.epoch
                || result.axis !== base.axis || result.source !== 'current' || result.quality !== quality) return;
            const ids = port.decode(result);
            const starting = baseline?.is_ok ? baseline.value : null;
            const baseline_ids = starting && starting.generation === result.generation && starting.piece_id === result.piece_id
                && starting.epoch === result.epoch && starting.axis === result.axis && starting.source === 'baseline'
                && starting.quality === result.quality && starting.reset_op === result.reset_op
                && starting.coordinate_mm === result.coordinate_mm && starting.spacing_mm === result.spacing_mm
                && starting.width === result.width && starting.height === result.height ? port.decode(starting) : null;
            if (!ids) { set({ problem: 'The section did not decode' }); return; }
            busy_retries = 0;
            set({ section_image: { section: current.value, ids, baseline_ids }, problem: null });
        }).finally(() => {
            if (running !== request) return;
            running = null;
            const next = replacement;
            replacement = null;
            if (next) ask_section(next.quality);
            else if (!running) set({ busy: false });
        });
    }

    function poll_trace(): void {
        trace_timer = null;
        if (!target || !state.trace || trace_request) return;
        const { session, piece } = target;
        const request = new AbortController();
        trace_request = request;
        const asked = key;
        const time_us = target.time_us;
        const first = state.trace_records[0]?.sequence;
        const before = trace_wants_older && first !== undefined && first > trace_oldest ? first : undefined;
        trace_wants_older = false;
        const cursor = before === undefined ? { after: trace_next ? trace_next - 1 : undefined, limit: 4096 } : { before, limit: 4096 };
        void port.trace(session, piece.id, cursor, request.signal).then(result => {
            if (trace_request !== request || asked !== key || !state.trace || !result.is_ok) return;
            const page = result.value;
            if (page.generation !== target?.generation) return;
            const fresh = trace_epoch !== page.trace_epoch;
            const previous_epoch = trace_epoch;
            trace_epoch = page.trace_epoch;
            trace_oldest = page.oldest_sequence;
            // The server reports the live end even when this page stops earlier.
            const last = page.records.at(-1);
            if (fresh && previous_epoch !== null) trace_next = undefined;
            else if (before === undefined) trace_next = last ? last.sequence + 1 : page.next_sequence;
            trace_caught_up = trace_next === page.next_sequence && target?.time_us === time_us;
            const kept = fresh ? [] : state.trace_records;
            const records = page.records.length ? merge_trace(kept, page.records) : kept;
            const gap = page.partial_reason === 'restored' ? 'Earlier motion was not saved with this recording'
                : page.gap || page.partial_reason === 'expired' ? 'Earlier motion expired' : null;
            set({ trace_records: records, trace_gap: gap, totals: { elapsed_us: page.elapsed_us, total_tip_mm: page.total_tip_mm } });
        }).finally(() => {
            if (trace_request !== request) return;
            trace_request = null;
            if (state.trace && trace_timer === null && (trace_wants_older || !target?.paused || !trace_caught_up)) {
                trace_timer = clock.set(poll_trace, trace_wants_older ? 0 : TRACE_POLL_MS);
            }
        });
    }

    function poll_journal(): void {
        journal_timer = null;
        if (!target || journal_request) return;
        const { session, generation } = target;
        const request = new AbortController();
        journal_request = request;
        const asked = key;
        missed = false;
        let caught_up = false;
        void port.warnings(session, generation, journal_cursor, request.signal).then(result => {
            if (journal_request !== request || asked !== key || !result.is_ok) return;
            journal_cursor = result.value.next_index;
            receive(result.value.items);
            caught_up = result.value.next_index >= result.value.end_index;
            if (result.value.next_index < result.value.end_index) { journal_request = null; poll_journal(); }
        }).finally(() => {
            if (journal_request === request) journal_request = null;
            if ((!stop_listening || missed || !caught_up) && target && asked === key && journal_timer === null && journal_request === null) journal_timer = clock.set(poll_journal, WARNING_POLL_MS);
        });
    }

    function load_baseline(): void {
        if (!target || state.baseline || baseline_request) return;
        const { session, piece } = target;
        const request = new AbortController();
        baseline_request = request;
        const asked = key;
        void port.baseline(session, piece.id, piece.epoch, request.signal).then(result => {
            if (baseline_request !== request || asked !== key) return;
            if (result.is_ok) { baseline_retries = 0; set({ baseline: result.value, baseline_problem: null }); return; }
            set({
                baseline_problem: result.error.code === 'inspection_baseline_unavailable'
                    ? 'Starting stock unavailable for this recording' : result.error.message,
            });
            if (TRANSIENT.has(result.error.code) && state.comparing && baseline_retries < BASELINE_RETRIES && baseline_timer === null) {
                baseline_retries += 1;
                baseline_timer = clock.set(() => { baseline_timer = null; if (state.comparing) load_baseline(); }, BASELINE_RETRY_MS);
            }
        }).finally(() => { if (baseline_request === request) baseline_request = null; });
    }

    function abort_all(): void {
        running?.abort(); running = null; replacement = null;
        baseline_request?.abort(); baseline_request = null;
        if (baseline_timer !== null) clock.clear(baseline_timer);
        baseline_timer = null; baseline_retries = 0;
        trace_request?.abort(); trace_request = null;
        trace_wants_older = false;
        trace_caught_up = false;
        stop_listening?.(); stop_listening = undefined;
        journal_request?.abort(); journal_request = null;
        if (debounce !== null) clock.clear(debounce);
        if (trace_timer !== null) clock.clear(trace_timer);
        if (journal_timer !== null) clock.clear(journal_timer);
        debounce = trace_timer = journal_timer = null;
    }

    return {
        get state(): InspectionPresentation { return state; },

        /** A new stock, epoch, origin or simulator generation drops every answer that belongs to the old one. */
        target(next: InspectionTarget | null): void {
            const next_key = next ? identity_key(next) : '';
            const resumed_or_moved = next?.paused !== target?.paused || next?.time_us !== target?.time_us;
            target = next;
            if (next_key === key) {
                if (resumed_or_moved && state.trace && !trace_request && trace_timer === null) poll_trace();
                return;
            }
            key = next_key;
            serial += 1;
            abort_all();
            trace_epoch = null;
            trace_next = undefined;
            trace_oldest = 0;
            // A new stock in the same simulator keeps the cursor: earlier collisions belong to the old stock.
            const scope = next ? `${next.session}/${next.generation}` : '';
            if (scope !== journal_scope) { journal_scope = scope; journal_cursor = 0; dismissed.clear(); }
            set({ ...EMPTY, section: state.section, trace: state.trace, speed_colour: state.speed_colour });
            if (!next) return;
            if (state.section) ask_section('settled');
            if (state.trace) poll_trace();
            // The socket delivers live warnings. Use retained history for initial coverage,
            // reconnects and gaps instead of queuing a simulator query once a second.
            stop_listening = port.listen?.(next.session, warning => receive([warning]), () => {
                if (journal_request) missed = true;
                else if (journal_timer === null) poll_journal();
            });
            poll_journal();
        },

        /** Place or move the plane. Dragging asks for previews at most every 100 ms; release asks for settled. */
        place(axis: SectionAxis, coordinate_mm: number, keep_positive: boolean, phase: 'drag' | 'release'): void {
            const plane = { axis, coordinate_mm, keep_positive };
            const fresh = state.section === null;
            const changed = state.section?.axis !== axis || state.section.coordinate_mm !== coordinate_mm;
            set(changed ? { section: plane, section_image: null } : { section: plane });
            if (fresh && phase === 'drag') ask_section('preview');
            else if (phase === 'release') {
                if (debounce !== null) clock.clear(debounce);
                debounce = null;
                busy_retries = 0;
                ask_section('settled');
            } else if (changed && debounce === null) {
                debounce = clock.set(() => { debounce = null; ask_section('preview'); }, DEBOUNCE_MS);
            }
        },

        /** Flip which side is cut away; the image stays valid. */
        flip(): void { if (state.section) set({ section: { ...state.section, keep_positive: !state.section.keep_positive } }); },

        /** Put the gauge away. */
        clear_section(): void {
            serial += 1;
            running?.abort(); running = null; replacement = null;
            if (debounce !== null) clock.clear(debounce);
            debounce = null;
            set({ section: null, section_image: null, busy: false });
        },

        /** Hold to see the starting stock; release restores the live part at once. */
        compare(on: boolean): void {
            if (state.comparing === on) return;
            set({ comparing: on });
            if (on) { baseline_retries = 0; load_baseline(); }
            else {
                baseline_request?.abort();
                baseline_request = null;
                if (baseline_timer !== null) clock.clear(baseline_timer);
                baseline_timer = null;
            }
            if (state.section) ask_section('settled');
        },

        /** The trace overlay polls at 4 Hz only while shown. */
        show_trace(on: boolean): void {
            set({ trace: on });
            if (!on) { trace_request?.abort(); trace_request = null; trace_wants_older = false; if (trace_timer !== null) clock.clear(trace_timer); trace_timer = null; return; }
            poll_trace();
        },

        /** Expand the visible range by one retained page, without moving the live cursor. */
        earlier_trace(): boolean {
            const first = state.trace_records[0]?.sequence;
            if (!state.trace || first === undefined || first <= trace_oldest || state.trace_records.length >= TRACE_KEEP) return false;
            trace_wants_older = true;
            if (trace_timer !== null) clock.clear(trace_timer);
            trace_timer = null;
            poll_trace();
            return true;
        },

        /** Dismiss a drawing without clearing the simulator's warning occurrence. */
        dismiss_collision(warning_id: string): void {
            dismissed.add(warning_id);
            set({ collisions: state.collisions.filter(marker => marker.warning_id !== warning_id) });
        },

        speed_colour(on: boolean): void { set({ speed_colour: on }); },

        /** Live cutting changed the stock: refresh a shown section at most twice a second. */
        stock_changed(): void {
            if (!state.section || debounce !== null) return;
            debounce = clock.set(() => { debounce = null; ask_section('settled'); }, 500);
        },

        dispose(): void { abort_all(); target = null; key = ''; state = EMPTY; },
    };
}

export type PartInspection = ReturnType<typeof create_part_inspection>;
