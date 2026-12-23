/** The player's hand: a press becomes a click or a carry, and a carry ends in a drop or goes back. */
import * as THREE from 'three';

import { Carry } from './carry';
import { slot_under } from './rack_slots';
import type { CarryHost, Release } from './carry';
import { CURSORS } from './cursors';
import type { Glide } from './glide';
import type { WorkshopSceneEvents } from './scene_events';

import { is_above } from '../../workshop/pile';
import { travel, TurnWheel } from '../../workshop/hand_intent';
import type { HandIntent } from '../../workshop/hand_intent';
import { MOUSE_SLOP_PX, TOUCH_SLOP_PX } from './room_pointer';

export interface HandHost extends CarryHost {
    canvas: HTMLCanvasElement;
    events: WorkshopSceneEvents;
    glide: Glide;
    group_ids: () => ReadonlySet<string>;
    /** The ray under a pointer. */
    aim: (event: PointerEvent) => THREE.Raycaster;
    picked_up: (group: THREE.Group) => void;
    set_mount: (machine_id: string | null) => void;
    dragged: (event: PointerEvent, ray: THREE.Raycaster) => void;
    /** The hand is empty again. */
    put_down: () => void;
    bin_lid: () => void;
}

interface Press { control: boolean; revision: number; item_id: string; mesh: string | null; state: HandIntent; wheel: TurnWheel; lead: string; local: THREE.Vector3; source: string; selected: Set<string> }

type Place = Parameters<NonNullable<WorkshopSceneEvents['on_item_mount']>>[2];

export class Hand {
    private pressed: Press | null = null;
    private carry: Carry | null = null;
    private last: PointerEvent | null = null;

    public constructor(private readonly host: HandHost) {}

    /** Whether something is pressed or carried. */
    public get is_busy(): boolean { return this.pressed !== null; }

    /** Whether a thing is off its place, in the hand (its marks would be stale). */
    public carries(item_id: string): boolean { return this.carry?.ids.includes(item_id) === true; }

    public sample() { return this.carry?.sample() ?? null; }
    public get lifting(): boolean { return this.carry?.lifting ?? false; }
    public get stale(): boolean { return this.carry?.unchanged() === false; }
    public get is_carrying(): boolean { return this.carry !== null; }

    public press(item_id: string, mesh: string | null, event: PointerEvent, ray: THREE.Raycaster, control = false): void {
        const selected = new Set(this.host.group_ids());
        const items = this.host.workshop()?.items ?? {};
        const bases = selected.has(item_id) ? [...selected].filter(id => is_above(items, item_id, id)) : [];
        const lead = bases.find(id => !bases.some(base => is_above(items, id, base))) ?? item_id;
        const group = this.host.meshes.get(lead);
        const touched = this.host.meshes.get(item_id);
        if (!group || !touched) return;
        const hit = ray.intersectObject(touched, true).find(found => found.object instanceof THREE.Mesh)?.point ?? touched.position;
        const local = group.worldToLocal(hit.clone());
        this.pressed = { control, revision: this.host.workshop()?.revision ?? 0, item_id, mesh, state: {
            kind: 'pressed', pointer: event.pointerId, x: event.clientX, y: event.clientY,
            threshold: event.pointerType === 'touch' ? TOUCH_SLOP_PX : MOUSE_SLOP_PX,
        }, wheel: new TurnWheel(), lead, local, selected,
        source: JSON.stringify(items[lead]?.location) };
        this.last = event;
    }

    /** A press that became something else (a long press opens the menu). */
    public forget(): void { if (this.carry === null) this.pressed = null; }

    public move(event: PointerEvent): void {
        const pressed = this.pressed;
        if (pressed === null) return;
        this.last = event;
        if (this.carry === null) {
            pressed.state = travel(pressed.state, event);
            if (pressed.state.kind !== 'carrying') return;
            this.take(pressed);
        }
        this.carry?.tilt(Math.max(-0.25, Math.min(0.25, -event.movementX * 0.012)));
        const ray = this.drag(event);
        // Only the player's own movement changes the view: after it moved, a resting pointer must not move it again.
        if (ray !== null && this.host.stage() === null) this.host.dragged(event, ray);
    }

    /** Consume fractional wheel events too, so no camera zoom leaks through. */
    public wheel(event: WheelEvent): boolean {
        if (!this.pressed) return false;
        const degrees = this.pressed.wheel.degrees(event);
        if (degrees) this.turn(degrees);
        return true;
    }

    /** Re-evaluate the last ray when a modifier changes without pointer movement. */
    public key(event: KeyboardEvent): boolean {
        if (!this.carry || !this.last) return false;
        if (event.key === 'Shift' || event.key === 'Alt') {
            this.last = new PointerEvent('pointermove', { clientX: this.last.clientX, clientY: this.last.clientY,
                pointerId: this.last.pointerId, shiftKey: event.shiftKey, altKey: event.altKey });
            this.refresh();
            return false;
        }
        return event.type === 'keydown' && !event.ctrlKey && !event.metaKey && event.key.toLowerCase() === 'r' && this.turn(event.shiftKey ? -15 : 15);
    }

    /** The wheel turns what is in the hand; false when the hand is empty. */
    public turn(degrees: number): boolean {
        if (this.pressed === null) return false;
        this.take(this.pressed);
        this.carry?.turn(degrees);
        this.refresh();
        return true;
    }

    /** What is under a resting pointer changed (the camera moved, the wheel turned). */
    public refresh(): void { if (this.carry !== null && this.last !== null) this.drag(this.last); }

    public holds(object: THREE.Object3D): boolean { return this.carry?.holds(object) === true; }

    /** Puts the carried things back in a rebuilt room; false when nothing is carried. */
    public reattach(): boolean {
        if (this.carry && !this.carry.unchanged()) {
            this.let_go();
            return false;
        }
        this.carry?.reattach();
        return this.carry !== null;
    }

    /** A running machine stays where it is. */
    private take(pressed: Press): void {
        if (this.carry !== null) return;
        if (pressed.control) { this.pressed = null; return; }
        if (this.host.events.is_pending?.(pressed.lead) || this.host.workshop()?.revision !== pressed.revision) {
            this.host.events.on_item_blocked?.(pressed.lead, 'Placement changed. Pick it up again.');
            this.pressed = null;
            return;
        }
        const item = this.host.workshop()?.items[pressed.lead];
        const group = this.host.meshes.get(pressed.lead);
        const size = item?.size_mm ?? this.host.entry_of(item?.catalogue_id ?? '')?.size_mm;
        if (!item || !group || !size || JSON.stringify(item.location) !== pressed.source) {
            this.pressed = null;
            return;
        }
        if (item.state.powered && (item.kind === 'computer' || (typeof item.kind !== 'string' && 'machine' in item.kind))) {
            this.pressed = null;
            this.host.events.on_item_blocked?.(pressed.lead, `Switch ${item.name} off before moving it.`);
            return;
        }
        this.host.glide.stop(group);
        this.carry = new Carry(this.host, pressed.lead, group, size, pressed.local, pressed.selected);
        this.host.picked_up(group);
        this.host.canvas.style.cursor = CURSORS.grabbing;
        this.host.events.on_hint?.(null);
        this.host.events.on_item_pickup?.(pressed.lead);
    }

    private drag(event: PointerEvent): THREE.Raycaster | null {
        const carry = this.carry;
        if (carry === null) return null;
        const ray = this.host.aim(event);
        carry.move(ray, event.shiftKey, event.altKey);
        const result = carry.release(this.host.workshop()?.items ?? {});
        this.host.canvas.style.cursor = result.kind === 'cancel' ? CURSORS.blocked : CURSORS.grabbing;
        const place = carry.bed_place;
        if (place && carry.mount_id) {
            const rect = this.host.canvas.getBoundingClientRect();
            const angle = carry.turn_against(this.host.meshes.get(carry.mount_id));
            const mode = event.shiftKey ? 'Fine ×0.1' : 'Shift for fine';
            this.host.events.on_hint?.({
                text: `X ${place.x_mm.toFixed(1)}  Y ${place.y_mm.toFixed(1)} mm · ${angle}° · ${mode}`,
                x: event.clientX - rect.left, y: event.clientY - rect.top,
            });
        } else {
            const text = carry.hint();
            const rect = this.host.canvas.getBoundingClientRect();
            this.host.events.on_hint?.(text ? { text, refusal: result.kind === 'cancel' ? text : null, x: event.clientX - rect.left, y: event.clientY - rect.top } : null);
        }
        this.host.set_mount(carry.mount_id);
        return ray;
    }

    /** The button came up: a thing that was only clicked is returned; a carried one is let go of here. */
    public up(event: PointerEvent): { item_id: string; mesh: string | null } | null {
        const pressed = this.pressed;
        if (pressed === null) return null;
        if (this.carry === null) {
            this.pressed = null;
            return travel(pressed.state, event).kind === 'pressed' ? pressed : null;
        }
        const carry = this.carry;
        const items = this.host.workshop()?.items ?? {};
        const stationary = this.last?.clientX === event.clientX && this.last.clientY === event.clientY;
        const preview = (): string => JSON.stringify([carry.release(items), carry.bed_place], (key, value: unknown) => key === 'serial' ? undefined : value);
        const before = preview();
        this.drag(event);
        const outcome: Release = !carry.unchanged() || (stationary && before !== preview())
            ? { kind: 'cancel', reason: 'Placement changed' } : carry.release(items);
        const machine = outcome.kind !== 'mount' ? undefined : this.host.meshes.get(outcome.machine_id);
        const slot = machine === undefined || items[carry.item_id]?.kind !== 'tool' ? null : slot_under(machine, this.host.aim(event).ray);
        const place = outcome.kind !== 'mount' ? undefined
            : { ...(carry.bed_place ?? { x_mm: 0, y_mm: 0 }), turn_deg: carry.turn_against(machine), ...(slot === null ? {} : { slot }) };
        this.let_go();
        this.finish(pressed.lead, outcome, place);
        return null;
    }

    private finish(item_id: string, outcome: Release, place: Place | undefined): void {
        const events = this.host.events;
        if (outcome.kind === 'mount' && place !== undefined) events.on_item_mount?.(item_id, outcome.machine_id, place);
        else if (outcome.kind === 'bin') { this.host.bin_lid(); events.on_bin_drop?.(item_id); }
        else if (outcome.kind === 'tray') events.on_tray_drop?.(item_id);
        else if (outcome.kind === 'drop') events.on_item_drop(item_id, JSON.parse(JSON.stringify(outcome.proposal)));
        else if (outcome.kind === 'cancel') {
            if (outcome.reason !== null) events.on_item_blocked?.(item_id, outcome.reason);
            events.on_cancel();
        }
    }

    private let_go(): void {
        this.host.events.on_hint?.(null);
        this.carry?.tilt(0);
        this.carry?.end();
        this.carry = null;
        this.pressed = null;
        this.host.set_mount(null);
        this.host.canvas.style.cursor = '';
        this.host.put_down();
    }

    /** The caller is already rebuilding the room. Do not trigger another sync through on_cancel. */
    public release_for_view_change(): void {
        if (this.carry) this.let_go();
        this.pressed = null;
        this.last = null;
    }

    /** Escape, a right button, a cancelled touch or a lost window puts the thing back where it was. */
    public abort(event?: Event): void {
        if (this.carry === null) { if (!(event instanceof KeyboardEvent)) this.pressed = null; return; }
        if (event instanceof KeyboardEvent) {
            if (event.key !== 'Escape') return;
            event.preventDefault();
            event.stopPropagation();
        }
        this.let_go();
        this.host.events.on_cancel();
    }
}
