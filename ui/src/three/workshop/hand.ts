/** The player's hand: a press becomes a click or a carry, and a carry ends in a drop or goes back. */
import * as THREE from 'three';

import { Carry } from './carry';
import type { CarryHost, Release } from './carry';
import { CURSORS } from './cursors';
import type { Glide } from './glide';
import type { WorkshopSceneEvents } from './scene_events';

const DRAG_THRESHOLD_PX = 5;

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
    /** The hand is empty again; the id of a thing that was let go of on purpose, else null. */
    put_down: (item_id: string | null) => void;
    bin_lid: () => void;
}

interface Press { item_id: string; mesh: string | null; x: number; y: number; ray: THREE.Raycaster }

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

    public get is_carrying(): boolean { return this.carry !== null; }

    public press(item_id: string, mesh: string | null, event: PointerEvent, ray: THREE.Raycaster): void {
        const copy = new THREE.Raycaster();
        copy.ray.copy(ray.ray);
        copy.camera = ray.camera;
        this.pressed = { item_id, mesh, x: event.clientX, y: event.clientY, ray: copy };
        this.last = event;
    }

    /** A press that became something else (a long press opens the menu). */
    public forget(): void { if (this.carry === null) this.pressed = null; }

    public move(event: PointerEvent): void {
        const pressed = this.pressed;
        if (pressed === null) return;
        this.last = event;
        if (this.carry === null) {
            if (Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y) < DRAG_THRESHOLD_PX) return;
            this.take(pressed);
        }
        this.carry?.tilt(Math.max(-0.25, Math.min(0.25, -event.movementX * 0.012)));
        const ray = this.drag(event);
        // Only the player's own movement changes the view: after it moved, a resting pointer must not move it again.
        if (ray !== null && this.host.stage() === null) this.host.dragged(event, ray);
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
        this.carry?.reattach();
        return this.carry !== null;
    }

    /** A running machine stays where it is. */
    private take(pressed: Press): void {
        if (this.carry !== null) return;
        const item = this.host.workshop()?.items[pressed.item_id];
        const group = this.host.meshes.get(pressed.item_id);
        const size = this.host.entry_of(item?.catalogue_id ?? '')?.size_mm;
        if (item === undefined || group === undefined || size === undefined) return;
        if (item.state.powered && (item.kind === 'computer' || (typeof item.kind !== 'string' && 'machine' in item.kind))) {
            this.pressed = null;
            this.host.events.on_item_blocked?.(pressed.item_id, `Switch ${item.name} off before moving it.`);
            return;
        }
        this.host.glide.stop(group);
        this.carry = new Carry(this.host, pressed.item_id, group, size, pressed.ray, this.host.group_ids());
        this.host.picked_up(group);
        this.host.canvas.style.cursor = CURSORS.grabbing;
        this.host.events.on_hint?.(null);
        this.host.events.on_item_pickup?.(pressed.item_id);
    }

    private drag(event: PointerEvent): THREE.Raycaster | null {
        const carry = this.carry;
        if (carry === null) return null;
        const ray = this.host.aim(event);
        carry.move(ray);
        this.host.set_mount(carry.mount_id);
        return ray;
    }

    /** The button came up: a thing that was only clicked is returned; a carried one is let go of here. */
    public up(event: PointerEvent): { item_id: string; mesh: string | null } | null {
        const pressed = this.pressed;
        if (pressed === null) return null;
        if (this.carry === null) {
            this.pressed = null;
            return pressed;
        }
        this.drag(event);
        const carry = this.carry;
        const ray = this.host.aim(event).ray;
        const outcome = carry.release(this.host.workshop()?.items ?? {});
        const place = outcome.kind !== 'mount' ? undefined
            : { ...(this.host.beds().place(outcome.machine_id, pressed.item_id, ray) ?? { x_mm: 0, y_mm: 0 }), turn_deg: carry.turn_against(this.host.meshes.get(outcome.machine_id)) };
        this.let_go(pressed.item_id);
        this.finish(pressed.item_id, outcome, place);
        return null;
    }

    private finish(item_id: string, outcome: Release, place: Place | undefined): void {
        const events = this.host.events;
        if (outcome.kind === 'mount' && place !== undefined) events.on_item_mount?.(item_id, outcome.machine_id, place);
        else if (outcome.kind === 'bin') { this.host.bin_lid(); events.on_bin_drop?.(item_id); }
        else if (outcome.kind === 'tray') events.on_tray_drop?.(item_id);
        else if (outcome.kind === 'drop') events.on_item_drop(item_id, outcome.to);
        else if (outcome.kind === 'cancel') {
            if (outcome.reason !== null) events.on_item_blocked?.(item_id, outcome.reason);
            events.on_cancel();
        }
    }

    private let_go(item_id: string | null): void {
        this.carry?.tilt(0);
        this.carry?.end();
        this.carry = null;
        this.pressed = null;
        this.host.set_mount(null);
        this.host.canvas.style.cursor = '';
        this.host.put_down(item_id);
    }

    /** Escape, a right button, a cancelled touch or a lost window puts the thing back where it was. */
    public abort(event?: Event): void {
        if (this.carry === null) { if (event !== undefined && event.type !== 'keydown') this.pressed = null; return; }
        if (event instanceof KeyboardEvent) {
            if (event.key !== 'Escape') return;
            event.preventDefault();
            event.stopPropagation();
        }
        this.let_go(null);
        this.host.events.on_cancel();
    }
}
