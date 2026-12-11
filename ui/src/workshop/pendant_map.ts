import { ABORT, GO_XY_ZERO, HOLD, HOME, RESUME, UNLOCK } from './control_commands';
import type { MachineState } from './control_commands';

/** The buttons of the XHC LHB04B-4 style pendant, as listed by the device investigation (usb-mpg lhb04b report). */
export interface PendantButton {
    /** Stable id, also the key of an edited mapping. */
    id: string;
    /** Label on the key. */
    label: string;
    /** Label of the second function, reached with Fn held; null when the key has none. */
    fn_label: string | null;
    /** The command lines it sends by default, one per line; null when the behaviour is computed from the state. */
    command: string | null;
}

/** Default safe-Z lift (relative, 20 mm) and probe move; synthetic defaults, editable. */
export const SAFE_Z = 'G91\nG0 Z20\nG90';
export const PROBE_Z = 'G38.2 Z-30 F100';

export const PENDANT_BUTTONS: readonly PendantButton[] = [
    { id: 'reset', label: 'Reset', fn_label: null, command: null },
    { id: 'stop', label: 'Stop', fn_label: null, command: ABORT },
    { id: 'start_pause', label: 'Start/Pause', fn_label: null, command: null },
    { id: 'feed_up', label: 'Feed+', fn_label: 'Macro 1', command: null },
    { id: 'feed_down', label: 'Feed-', fn_label: 'Macro 2', command: null },
    { id: 'spindle_up', label: 'Spindle+', fn_label: 'Macro 3', command: null },
    { id: 'spindle_down', label: 'Spindle-', fn_label: 'Macro 4', command: null },
    { id: 'machine_home', label: 'M-Home', fn_label: 'Macro 5', command: HOME },
    { id: 'safe_z', label: 'Safe Z', fn_label: 'Macro 6', command: SAFE_Z },
    { id: 'work_home', label: 'W-Home', fn_label: 'Macro 7', command: GO_XY_ZERO },
    { id: 'spindle_toggle', label: 'S-ON/OFF', fn_label: 'Macro 8', command: null },
    { id: 'fn', label: 'Fn', fn_label: null, command: null },
    { id: 'probe_z', label: 'Probe-Z', fn_label: 'Macro 9', command: PROBE_Z },
    { id: 'continuous', label: 'Continuous', fn_label: 'Macro 10', command: null },
    { id: 'step', label: 'Step', fn_label: null, command: null },
];

/** The wheel mode: Step jogs the selector's distance per click, Continuous runs while the wheel turns. */
export type WheelMode = 'step' | 'continuous';

/** What the pendant keeps between key presses. */
export interface PendantContext {
    /** Feed override in percent (the display value). */
    feed: number;
    /** Spindle override in percent. */
    spindle: number;
    /** Whether the spindle was switched on by this pendant. */
    spindle_on: boolean;
    /** Whether the board runs in grbl mode ($X unlocks, ^Y is the jog stop). */
    state: MachineState | null;
    /** Whether a card file is selected for Start. */
    play_line: string | null;
}

/** Edited command text per button id (and `fn:<id>` for the second function); empty means the default. */
export type PendantMap = Record<string, string>;

/** What pressing a button does. */
export interface PressResult {
    /** Command lines to send, in order. */
    lines: string[];
    /** The new context. */
    context: PendantContext;
    /** The new wheel mode when the key changes it. */
    mode: WheelMode | null;
}

const STEP = 10;
const LIMITS = { low: 10, high: 1000 };
function clamp(value: number): number { return Math.max(LIMITS.low, Math.min(LIMITS.high, value)); }
function split(text: string): string[] { return text.split('\n').map(line => line.trim()).filter(line => line !== ''); }

/** Display fields of the pendant: three coordinates, feed, spindle and the mode word, as the real screen shows them. */
export interface PendantDisplay { x: string; y: string; z: string; feed: string; spindle: string; mode: string }

export function display_of(position: readonly number[] | null, context: PendantContext, mode: WheelMode): PendantDisplay {
    const fixed = (value: number | undefined): string => (value === undefined ? '--' : value.toFixed(3));
    return { x: fixed(position?.[0]), y: fixed(position?.[1]), z: fixed(position?.[2]), feed: String(context.feed), spindle: String(context.spindle), mode: mode === 'step' ? 'STEP' : 'CONT' };
}

/** The commands for pressing `button` (with Fn held or not) using the edited `map`; pure, so every key is testable. */
export function press(button_id: string, fn_held: boolean, context: PendantContext, map: PendantMap): PressResult {
    const button = PENDANT_BUTTONS.find(b => b.id === button_id);
    const same = { lines: [] as string[], context, mode: null as WheelMode | null };
    if (button === undefined || button.id === 'fn') return same;
    const edited = map[fn_held && button.fn_label !== null ? `fn:${button.id}` : button.id];
    if (edited !== undefined && edited.trim() !== '') return { ...same, lines: split(edited) };
    if (fn_held && button.fn_label !== null) return same; // an unset macro does nothing
    switch (button.id) {
        case 'reset': return { ...same, lines: [context.state === 'alarm' ? UNLOCK : ABORT] };
        case 'start_pause':
            if (context.state === 'run') return { ...same, lines: [HOLD] };
            if (context.state === 'hold') return { ...same, lines: [RESUME] };
            return { ...same, lines: context.play_line === null ? [] : [context.play_line] };
        case 'feed_up': case 'feed_down': {
            const feed = clamp(context.feed + (button.id === 'feed_up' ? STEP : -STEP));
            return { ...same, lines: [`M220 S${feed}`], context: { ...context, feed } };
        }
        case 'spindle_up': case 'spindle_down': {
            const spindle = clamp(context.spindle + (button.id === 'spindle_up' ? STEP : -STEP));
            return { ...same, lines: [`M221 S${spindle}`], context: { ...context, spindle } };
        }
        case 'spindle_toggle': return { ...same, lines: [context.spindle_on ? 'M5' : 'M3 S10000'], context: { ...context, spindle_on: !context.spindle_on } };
        case 'continuous': return { ...same, mode: 'continuous' };
        case 'step': return { ...same, mode: 'step' };
        default: return { ...same, lines: split(button.command ?? '') };
    }
}

/** Merges wheel clicks that arrive faster than a jog can run: at most `limit` jogs wait, further clicks add to the last. */
export class TickMerger {
    private pending: number[] = [];
    constructor(private readonly limit = 2) {}
    /** Adds a click; returns false when it was merged into a waiting jog. */
    add(direction: number): boolean {
        const last = this.pending[this.pending.length - 1];
        if (this.pending.length >= this.limit && last !== undefined) { this.pending[this.pending.length - 1] = last + direction; return false; }
        this.pending.push(direction);
        return true;
    }
    /** The next merged jog (signed click count), or null. */
    take(): number | null { return this.pending.shift() ?? null; }
    get size(): number { return this.pending.length; }
}

const STORAGE_PREFIX = 'smoothie-bench.workshop.pendant-map.';
/** The edited mapping of one machine; empty until the user edits it. */
export function load_map(storage: Pick<Storage, 'getItem'>, machine_id: string): PendantMap {
    try {
        const stored: unknown = JSON.parse(storage.getItem(STORAGE_PREFIX + machine_id) ?? 'null');
        if (typeof stored !== 'object' || stored === null || Array.isArray(stored)) return {};
        return Object.fromEntries(Object.entries(stored).filter((e): e is [string, string] => typeof e[1] === 'string'));
    } catch { return {}; }
}
export function save_map(storage: Pick<Storage, 'setItem'>, machine_id: string, map: PendantMap): void {
    storage.setItem(STORAGE_PREFIX + machine_id, JSON.stringify(map));
}
