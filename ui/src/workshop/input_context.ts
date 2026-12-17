// Ours
import type { RoomAction } from './keyboard';
import { room_action } from './keyboard';

/*
 * Who owns a key press. This module is pure: it sees plain literals only (no DOM nodes, refs or callbacks), so every
 * context a player can reach can be written down in a test. The page asks `resolve_key` once per physical key press,
 * stores the outcome, and only then runs the one effect it names. keyboard.ts keeps the key-to-action table.
 */

/** What kind of control a key press came from. */
export type ControlCategory = 'none' | 'text' | 'widget' | 'button' | 'link';

/** Every surface that can sit above the room and take the keys first. */
export type SurfaceId = 'menu' | 'trash' | 'inventory' | 'help' | 'settings' | 'plate';

/** What is being done with the hand or the keyboard right now. */
export type InputOwner = 'pointer' | 'keyboard_move' | 'dial' | null;

/** The view the camera is in. */
export type ViewKind = 'room' | 'machine' | 'parcel';

/** Facts the single Escape chain reads. */
export interface EscapeFacts {
    /** What is in progress: a pointer gesture, a keyboard move or a dial edit. */
    in_progress: InputOwner;
    /** Open surfaces, oldest first. The last one is the topmost. */
    surfaces: readonly SurfaceId[];
    is_pendant_open: boolean;
    /** The control screen dock beside the room is open. */
    is_dock_open: boolean;
    /** The id of the rail tool in hand, or null. */
    instrument: string | null;
    is_laptop_open: boolean;
    view: ViewKind;
    group_size: number;
    has_selection: boolean;
    /** A level above the current one exists, or a drawer is pulled out. */
    can_step_up: boolean;
}

/** An immutable snapshot of who may receive input. */
export interface InteractionContext extends EscapeFacts {
    /** One number per mounted scene. A request or release from an older scene is stale. */
    scene_serial: number;
    /** The semantic target last under the pointer, as a stable key. */
    last_target: string | null;
    /** The kind of control that has keyboard focus. */
    focus: ControlCategory;
    /** Grows with every gesture the room starts. */
    gesture: number;
}

/** The one thing an Escape press does. */
export type EscapeStep =
    | { kind: 'cancel_pointer' }
    | { kind: 'cancel_keyboard_move' }
    | { kind: 'cancel_dial' }
    | { kind: 'close_surface'; id: SurfaceId }
    | { kind: 'close_pendant' }
    | { kind: 'close_dock' }
    | { kind: 'put_down_tool' }
    | { kind: 'close_laptop' }
    | { kind: 'leave_view' }
    | { kind: 'clear_group' }
    | { kind: 'clear_selection' }
    | { kind: 'step_up' }
    | { kind: 'none' };

/** Picks exactly the first row of the Escape table that applies. */
export function resolve_escape(facts: EscapeFacts): EscapeStep {
    if (facts.in_progress === 'pointer') return { kind: 'cancel_pointer' };
    if (facts.in_progress === 'keyboard_move') return { kind: 'cancel_keyboard_move' };
    if (facts.in_progress === 'dial') return { kind: 'cancel_dial' };
    const top = facts.surfaces[facts.surfaces.length - 1];
    if (top !== undefined) return { kind: 'close_surface', id: top };
    if (facts.is_pendant_open) return { kind: 'close_pendant' };
    if (facts.is_dock_open) return { kind: 'close_dock' };
    if (facts.instrument !== null) return { kind: 'put_down_tool' };
    if (facts.is_laptop_open) return { kind: 'close_laptop' };
    if (facts.view !== 'room') return { kind: 'leave_view' };
    if (facts.group_size > 0) return { kind: 'clear_group' };
    if (facts.has_selection) return { kind: 'clear_selection' };
    if (facts.can_step_up) return { kind: 'step_up' };
    return { kind: 'none' };
}

/** A key press reduced to what the resolver may look at. */
export interface KeyFacts {
    key: string;
    ctrl: boolean;
    meta: boolean;
    alt: boolean;
    shift: boolean;
    is_repeat: boolean;
    is_composing: boolean;
    /** Another handler already used the event. */
    is_consumed: boolean;
}

/** The single effect a key press leads to. */
export type KeyEffect =
    | { kind: 'halt' }
    | { kind: 'keyboard_move_key' }
    | { kind: 'escape'; step: EscapeStep }
    /** The held tool, keyboard move or machine view may use the key first (`via_view`); otherwise the room action runs. */
    | { kind: 'room_key'; via_view: boolean; action: RoomAction | null };

/** Pass lets the browser or a child continue. Consume stops the key with no effect. Dispatch names the one owner action. */
export type KeyOutcome = { kind: 'pass' } | { kind: 'consume' } | { kind: 'dispatch'; effect: KeyEffect };

const PASS: KeyOutcome = { kind: 'pass' };
const CONSUME: KeyOutcome = { kind: 'consume' };

/** Actions that may repeat while the key is held. Everything else acts once per press. */
const REPEATABLE: ReadonlySet<RoomAction['kind']> = new Set(['next_item', 'previous_item', 'rotate']);

/** The room action that closes each surface again, so the same key toggles it. */
const CLOSING_ACTION: Readonly<Partial<Record<SurfaceId, RoomAction['kind']>>> = { help: 'help', settings: 'settings', inventory: 'inventory' };

/** Keys in a machine view that act once per press even while held. */
const VIEW_ONCE = new Set(['enter', 'x', 'u', 'home']);

/** Whether the key press is one a control of this kind keeps for itself. */
export function control_owns_key(category: ControlCategory, key: string): boolean {
    if (category === 'text' || category === 'widget') return true;
    return key === 'Enter' && (category === 'button' || category === 'link');
}

/** Decides which single owner receives a key press, before anything acts on it. */
export function resolve_key(key: KeyFacts, context: InteractionContext): KeyOutcome {
    if (key.is_consumed || key.is_composing || key.alt) return PASS;
    const action = room_action({ key: key.key, ctrlKey: key.ctrl, metaKey: key.meta, altKey: key.alt, shiftKey: key.shift });
    if (action?.kind === 'halt') {
        // Ctrl+X cuts text in an editor; everywhere else it halts the machines.
        if (context.focus === 'text') return PASS;
        return key.is_repeat ? CONSUME : { kind: 'dispatch', effect: { kind: 'halt' } };
    }
    if (key.key === 'Escape') {
        if (key.is_repeat) return CONSUME;
        const step = resolve_escape(context);
        return step.kind === 'none' ? PASS : { kind: 'dispatch', effect: { kind: 'escape', step } };
    }
    if (control_owns_key(context.focus, key.key)) return PASS;
    if (context.in_progress === 'keyboard_move') return { kind: 'dispatch', effect: { kind: 'keyboard_move_key' } };
    if (context.in_progress === 'dial') return PASS;
    if (context.surfaces.length > 0) return surface_filtered(action, key, context);
    if (context.is_laptop_open || context.is_pendant_open) return PASS;
    const via_view = context.view !== 'room';
    if (via_view && key.is_repeat && VIEW_ONCE.has(key.key.toLowerCase())) return CONSUME;
    if (context.view === 'parcel') return { kind: 'dispatch', effect: { kind: 'room_key', via_view: true, action: null } };
    if (action === null) return via_view ? { kind: 'dispatch', effect: { kind: 'room_key', via_view, action } } : PASS;
    if (key.is_repeat && !REPEATABLE.has(action.kind) && !via_view) return CONSUME;
    return { kind: 'dispatch', effect: { kind: 'room_key', via_view, action } };
}

/** Under an open surface only the key that closes it again reaches the room. */
function surface_filtered(action: RoomAction | null, key: KeyFacts, context: InteractionContext): KeyOutcome {
    const top = context.surfaces[context.surfaces.length - 1];
    if (top === undefined || action === null || CLOSING_ACTION[top] !== action.kind) return PASS;
    return key.is_repeat ? CONSUME : { kind: 'dispatch', effect: { kind: 'room_key', via_view: false, action } };
}

/** The category of the innermost control on an event path (an icon inside a button is the button). */
export function classify_path(path: readonly EventTarget[]): ControlCategory {
    for (const node of path) {
        if (typeof Element === 'undefined' || !(node instanceof Element)) continue;
        const category = classify_element(node);
        if (category !== 'none') return category;
    }
    return 'none';
}

const TEXT_INPUT_TYPES = new Set(['text', 'search', 'email', 'number', 'password', 'url', 'tel', 'date', 'datetime-local', 'month', 'time', 'week', '']);
const TEXT_ROLES = new Set(['textbox', 'searchbox', 'spinbutton']);
const WIDGET_ROLES = new Set(['slider', 'listbox', 'combobox', 'menu', 'menubar', 'tablist', 'tree', 'grid', 'radiogroup', 'scrollbar', 'tab']);
const BUTTON_ROLES = new Set(['button', 'menuitem', 'option', 'switch', 'checkbox', 'radio', 'menuitemcheckbox', 'menuitemradio']);

/** The category of one element on its own. */
function classify_element(element: Element): ControlCategory {
    const tag = element.tagName.toLowerCase();
    const role = element.getAttribute('role');
    const editable = element.getAttribute('contenteditable');
    if (editable !== null && editable !== 'false') return 'text';
    if (role !== null && TEXT_ROLES.has(role)) return 'text';
    if (tag === 'textarea') return 'text';
    if (tag === 'input') {
        const type = (element.getAttribute('type') ?? 'text').toLowerCase();
        if (TEXT_INPUT_TYPES.has(type)) return 'text';
        return type === 'range' ? 'widget' : 'button';
    }
    if (tag === 'select' || (role !== null && WIDGET_ROLES.has(role))) return 'widget';
    if (tag === 'button' || tag === 'summary' || (role !== null && BUTTON_ROLES.has(role))) return 'button';
    if ((tag === 'a' && element.hasAttribute('href')) || role === 'link') return 'link';
    return 'none';
}

/** Surfaces in the order they were opened, with the control that had focus when each opened. */
export class SurfaceStack {
    private readonly open_order: SurfaceId[] = [];
    private readonly openers = new Map<SurfaceId, Element | null>();
    private serial = 0;
    private readonly serials = new Map<SurfaceId, number>();

    /** Brings the stack in line with which surfaces are open now. New ones go on top; closed ones leave. */
    public sync(open: Readonly<Record<SurfaceId, boolean>>, opener: Element | null = null): void {
        for (const id of [...this.open_order]) {
            if (open[id]) continue;
            this.open_order.splice(this.open_order.indexOf(id), 1);
        }
        for (const id of Object.keys(open) as SurfaceId[]) {
            if (!open[id] || this.open_order.includes(id)) continue;
            this.open_order.push(id);
            this.openers.set(id, opener);
            this.serials.set(id, ++this.serial);
        }
    }

    /** The open surfaces, oldest first. */
    public get list(): readonly SurfaceId[] { return [...this.open_order]; }

    /** The surface that gets the keys first. */
    public get top(): SurfaceId | null { return this.open_order[this.open_order.length - 1] ?? null; }

    /** The opening number of a surface; a later opening has a higher one. */
    public serial_of(id: SurfaceId): number { return this.serials.get(id) ?? 0; }

    /** The control to give focus back to when this surface closes; null when it is gone or hidden. */
    public opener_of(id: SurfaceId): Element | null {
        const opener = this.openers.get(id) ?? null;
        if (opener === null || !opener.isConnected) return null;
        if (opener instanceof HTMLElement && (opener.hidden || (opener as HTMLButtonElement).disabled === true)) return null;
        return opener;
    }
}
