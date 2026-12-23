// Ours
import type { RoomHit } from './room_pick';
import { ListenerSet } from './listener_set';
import { watch_long_press } from './long_press';

interface RoomInput {
    hand_key?: (event: KeyboardEvent) => boolean;
    settled?: () => void;
    pan: (dx: number, dy: number) => void;
    down: (event: PointerEvent) => void;
    move: (event: PointerEvent) => void;
    up: (event: PointerEvent) => void;
    hover: (event: PointerEvent) => void;
    wheel: (event: WheelEvent) => void;
    /** Puts the hand, camera drag and everything else this gesture started back. `event` is null for a requested cancellation. */
    cancel: (event: Event | null) => void;
    leave: () => void;
    context: (event: MouseEvent) => void;
    double: (event: MouseEvent) => void;
    /** Returns false when it did nothing, so the release still reaches `up` (a finger holding a screw in a parcel view). */
    long_press: (event: PointerEvent) => boolean | void;
}

/** The binding states of one gesture. */
export type PointerPhase = 'idle' | 'pressed' | 'dragging' | 'releasing';

/** What the page holds: the gesture state, a synchronous cancel and the one way to remove every listener. */
export interface RoomPointerBinding {
    readonly phase: PointerPhase;
    /** Counts the gestures started so far. */
    readonly serial: number;
    /** The button and pointer that own the gesture, or null. */
    readonly owner: { pointer_id: number; button: number } | null;
    /** Cancels the gesture in progress. True only when there was one. Repeating it is harmless. */
    cancel: () => boolean;
    /** Full cleanup for a lost window, a hidden tab, a removed target or a forced transition. Always runs. */
    release_all: () => void;
    dispose: () => void;
}

interface PointerOptions {
    /** The element on top at a screen point. The default asks the document. */
    receiver_at?: (x: number, y: number) => Element | null;
}

/** A mouse button's bit in `PointerEvent.buttons` (the bit order is not the button number). */
const BUTTON_BIT: Readonly<Record<number, number>> = { 0: 1, 1: 4, 2: 2 };
/** Movement from the press that turns a press into a drag, in CSS pixels (strictly more than). */
/** What a release must never land on to count as a drop in the room: controls, windows and other documents. A caption or hint drawn over the canvas does not block. */
const BLOCKING = 'button, a[href], input, select, textarea, iframe, aside, [role="dialog"], [role="menu"], [role="toolbar"]';

export const MOUSE_SLOP_PX = 5;
export const TOUCH_SLOP_PX = 9;

/** One pointer owns a room gesture. Other fingers and releases over the laptop cannot finish it. */
export function listen_in_room(canvas: HTMLCanvasElement, input: RoomInput, options: PointerOptions = {}): RoomPointerBinding {
    const listeners = new ListenerSet();
    const receiver_at = options.receiver_at ?? ((x: number, y: number) => document.elementFromPoint(x, y));
    let owner: { pointer_id: number; button: number; start_x: number; start_y: number; is_touch: boolean } | null = null;
    let phase: PointerPhase = 'idle';
    let pan: PointerEvent | null = null;
    /** A long press that fired owns the rest of its gesture: the release is not also a click. */
    let is_long_press = false;
    let serial = 0;

    /** Forgets the gesture before anything is released, so a re-entrant event sees an idle binding. */
    function reset(): void {
        owner = null; pan = null; phase = 'idle'; is_long_press = false;
    }
    /** Whether this pointer still owns the gesture (a function, so a handler that ended it is seen). */
    function owns(pointer_id: number): boolean { return owner !== null && owner.pointer_id === pointer_id; }
    function release_capture(pointer_id: number): void {
        try { if (canvas.hasPointerCapture?.(pointer_id)) canvas.releasePointerCapture(pointer_id); } catch { /* the pointer is already gone */ }
    }
    function cancel_with(event: Event | null): boolean {
        const held = owner;
        const was = held !== null;
        reset();
        if (held !== null) release_capture(held.pointer_id);
        if (was) input.cancel(event);
        return was;
    }
    const down = (event: PointerEvent): void => {
        if (owner !== null) return;
        if (event.button === 1) {
            event.preventDefault();
            owner = { pointer_id: event.pointerId, button: 1, start_x: event.clientX, start_y: event.clientY, is_touch: event.pointerType === 'touch' };
            pan = event;
            phase = 'pressed';
            serial++;
            input.leave();
            try { canvas.setPointerCapture?.(event.pointerId); } catch { /* not capturable */ }
            return;
        }
        if (event.button !== 0) { input.down(event); return; }
        owner = { pointer_id: event.pointerId, button: 0, start_x: event.clientX, start_y: event.clientY, is_touch: event.pointerType === 'touch' };
        phase = 'pressed';
        serial++;
        input.down(event);
        // Capture only once the press is known to be ours (the handler may have ended it).
        if (owns(event.pointerId)) {
            try { canvas.setPointerCapture?.(event.pointerId); } catch { /* not capturable */ }
        }
    };
    const move = (event: PointerEvent): void => {
        const held = owner;
        if (held === null || event.pointerId !== held.pointer_id) return;
        // A mouse whose original button is up and which never reported a release has lost it.
        if (event.pointerType === 'mouse' && (event.buttons & (BUTTON_BIT[held.button] ?? 0)) === 0) { cancel_with(event); return; }
        const slop = held.is_touch ? TOUCH_SLOP_PX : MOUSE_SLOP_PX;
        if (phase === 'pressed' && Math.hypot(event.clientX - held.start_x, event.clientY - held.start_y) > slop) phase = 'dragging';
        if (pan) {
            input.pan(event.clientX - pan.clientX, event.clientY - pan.clientY);
            pan = event;
            return;
        }
        input.move(event);
    };
    const up = (event: PointerEvent): void => {
        const held = owner;
        if (held === null || event.pointerId !== held.pointer_id || event.button !== held.button) return;
        const consumed = is_long_press;
        const was_pan = pan !== null;
        const target = receiver_at(event.clientX, event.clientY);
        const is_over_room = target === canvas || (target !== null && !target.closest(BLOCKING) && target.closest('[data-testid="workshop-page"]') !== null);
        reset();
        phase = 'releasing';
        release_capture(held.pointer_id);
        try {
            if (was_pan || consumed) return;
            // A release over a dock, an iframe, an overlay or outside the window never commits.
            if (!is_over_room) { input.cancel(event); return; }
            input.up(event);
        } finally {
            phase = 'idle';
            input.settled?.();
        }
    };
    const cancel_event = (event: Event): void => {
        if ('pointerId' in event && owner !== null && event.pointerId !== owner.pointer_id) return;
        cancel_with(event);
    };
    const lost_capture = (event: Event): void => {
        const held = owner;
        if (held === null || !('pointerId' in event) || event.pointerId !== held.pointer_id) return;
        if (phase === 'releasing') return;
        cancel_with(event);
    };
    const release_everything = (event: Event | null): void => {
        const held = owner;
        reset();
        if (held !== null) release_capture(held.pointer_id);
        input.cancel(event);
    };
    canvas.style.touchAction = 'none';
    const key = (event: KeyboardEvent): void => {
        if (event.target instanceof Element && event.target.closest('input,textarea,select,[contenteditable]')) return;
        if (!owner && (event.type !== 'keydown' || event.target instanceof Element && event.target.closest(BLOCKING))) return;
        const undo = event.type === 'keydown' && (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z';
        if (undo ? !!owner && cancel_with(null) : input.hand_key?.(event)) {
            event.preventDefault();
            event.stopImmediatePropagation();
        }
    };
    listeners.add(window, 'keydown', key as EventListener, { capture: true });
    listeners.add(window, 'keyup', key as EventListener, { capture: true });
    listeners.add(canvas, 'pointerdown', down as EventListener);
    listeners.add(window, 'wheel', input.wheel as EventListener, { passive: false });
    listeners.add(window, 'pointermove', move as EventListener);
    listeners.add(window, 'pointerup', up as EventListener);
    listeners.add(canvas, 'pointermove', ((event: PointerEvent) => {
        if (owner === null) input.hover(event);
    }) as EventListener);
    listeners.add(canvas, 'contextmenu', ((event: MouseEvent) => {
        // A second button during a gesture, or the menu a long press just opened, is not a new gesture.
        if (owner !== null) { event.preventDefault(); return; }
        input.context(event);
    }) as EventListener);
    listeners.add(canvas, 'dblclick', input.double as EventListener);
    listeners.add(canvas, 'pointerleave', (() => { if (owner === null) input.leave(); }) as EventListener);
    listeners.add(canvas, 'lostpointercapture', lost_capture);
    listeners.add(window, 'pointercancel', cancel_event);
    listeners.add(window, 'blur', () => release_everything(null));
    listeners.add(window, 'pagehide', () => release_everything(null));
    listeners.add(document, 'visibilitychange', () => { if (document.hidden) release_everything(null); });
    const stop = watch_long_press(canvas, event => {
        const held = owner;
        if (phase !== 'pressed' || held === null || event.pointerId !== held.pointer_id || is_long_press) return;
        is_long_press = input.long_press(event) !== false;
    });
    return {
        get phase(): PointerPhase { return phase; },
        get serial(): number { return serial; },
        get owner(): { pointer_id: number; button: number } | null { return owner === null ? null : { pointer_id: owner.pointer_id, button: owner.button }; },
        cancel: () => cancel_with(null),
        release_all: () => release_everything(null),
        dispose: () => { stop(); cancel_with(null); listeners.clear(); },
    };
}

/** A press on a room object or in machine view becomes a camera drag only after deliberate movement. */
export class MachineGesture {
    private pressed: RoomHit | null = null;
    private x = 0;
    private y = 0;
    private down: PointerEvent | null = null;
    private dragged = false;

    /** Keep the original screen coordinates for a click. */
    public begin(event: PointerEvent, hit: RoomHit | null): void {
        this.pressed = hit;
        this.x = event.clientX;
        this.y = event.clientY;
        this.down = event;
        this.dragged = false;
    }

    /** Return true while this gesture owns the hand, including the click threshold. */
    public move(event: PointerEvent, orbit: (x: number, y: number) => void): boolean {
        if (!this.down) return false;
        const dx = event.clientX - this.x, dy = event.clientY - this.y;
        if (!this.dragged && Math.hypot(dx, dy) < 5) return true;
        this.dragged = true;
        this.x = event.clientX;
        this.y = event.clientY;
        orbit(dx, dy);
        return true;
    }

    /** Release without firing control buttons after an orbit. */
    public finish(event: PointerEvent, click: (pressed: RoomHit | null) => void): boolean {
        const down = this.down;
        if (!down) return false;
        const pressed = this.pressed;
        this.cancel();
        if (!this.dragged && Math.hypot(event.clientX - down.clientX, event.clientY - down.clientY) < 5) click(pressed);
        return true;
    }

    /** Changing views or losing the pointer cancels the gesture. */
    public cancel(): void { this.down = null; this.pressed = null; }
}
