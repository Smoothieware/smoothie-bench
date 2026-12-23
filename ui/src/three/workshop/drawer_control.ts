// External
import * as THREE from 'three';

// Ours
import { bench_sound } from '../../sound';
import { slide_drawer_box } from './bench_cabinet';
import { DrawerSlides } from './drawer_slide';
import { bench_slot_of } from './workshop_layout';
import type { BenchFrame } from './workshop_layout';
import type { Item } from '@shared-types/generated';

/** What the drawer control needs from the scene that owns it. */
export interface DrawerHost {
    room: THREE.Group;
    is_reduced_motion: () => boolean;
    frames: () => readonly BenchFrame[];
    /** Rebuilds the room from the last server state (items leave or come back with a drawer). */
    resync: () => void;
    /** The page hears of a drawer that moved (`drawer` is the one now wanted out, -1 for none). */
    on_change: (slot_id: string, drawer: number) => void;
    /** A drawer of this bench moved while its drawer view is on screen: frame the tray again. */
    reaim: (slot_id: string) => void;
    wake: () => void;
}

/** The drawers of every bench in the room: opening, closing and sliding them, and pulling out the one a selected item arrives in. */
export class DrawerControl {
    private readonly slides = new DrawerSlides();
    /** The selected item and where it was when its drawer was last pulled out for it. */
    private revealed = '';
    private readonly contacts = new Map<string, number>();

    constructor(private readonly host: DrawerHost) {}

    /** The drawer wanted out on a bench, -1 when all are shut. */
    public wanted(slot_id: string): number { return this.slides.wanted(slot_id); }
    public pose(slot_id: string): ReturnType<DrawerSlides['pose']> { return this.slides.pose(slot_id); }
    /** Whether what lies in a drawer is drawn: only while the drawer is fully out. */
    public shows_items(slot_id: string, drawer: number): boolean { return this.slides.shows_items(slot_id, drawer); }

    /** Restore already validated drawers silently before building their contents. */
    public restore(pairs: readonly (readonly [string, number])[]): void {
        for (const [slot, drawer] of pairs) this.slides.open(slot, drawer, true);
        if (pairs.length > 0) this.host.resync();
    }

    /** Pulls one drawer of a bench out and pushes the others in. */
    public open(slot_id: string, drawer: number): void {
        const is_instant = this.host.is_reduced_motion();
        if (this.slides.open(slot_id, drawer, is_instant)) {
            this.mark_contact(slot_id, is_instant);
            this.changed(slot_id);
        }
    }

    /** Pushes the drawer of a bench in. */
    public close(slot_id: string): void {
        const is_instant = this.host.is_reduced_motion();
        if (this.slides.close(slot_id, is_instant)) {
            this.mark_contact(slot_id, is_instant);
            this.changed(slot_id);
        }
    }

    /** Moves the drawer boxes each frame; a drawer that arrives shows or hides what lies in it. Returns whether any is moving. */
    public step(): boolean {
        const now = performance.now();
        const { is_moving, settled } = this.slides.step(now, this.host.is_reduced_motion());
        for (const slot of settled) {
            const deadline = this.contacts.get(slot) ?? -Infinity;
            this.contacts.delete(slot);
            if (deadline > now && this.host.frames().some(frame => frame.slot_id === slot) && !globalThis.document?.hidden) bench_sound.play('drawer_open');
        }
        for (const [slot, deadline] of this.contacts) {
            if (deadline <= now) this.contacts.delete(slot);
        }
        if (is_moving || settled.length > 0) {
            for (const [slot_id, pose] of this.slides.active()) {
                const box = this.host.room.getObjectByName(`bench:${slot_id}`)?.getObjectByName(`drawerbox:${pose.drawer}`);
                const frame = this.host.frames().find(candidate => candidate.slot_id === slot_id);
                if (box !== undefined && frame !== undefined) slide_drawer_box(box, frame, pose.drawer, pose.extent);
            }
        }
        if (settled.length > 0) this.host.resync();
        return is_moving;
    }

    /** The player selected an item (or none): a drawer that holds it is pulled out. */
    public select(item: Item | undefined): void {
        this.revealed = item_key(item);
        if (item !== undefined && typeof item.location !== 'string' && 'drawer' in item.location) this.open(item.location.drawer.slot, item.location.drawer.drawer);
    }

    /** After a server update: pulls out the drawer of the selected item when it has just arrived in it (the player may shut it again). */
    public reveal(item: Item | undefined): void {
        const key = item_key(item);
        if (key === this.revealed) return;
        this.revealed = key;
        const location = item?.location;
        if (location === undefined || typeof location === 'string' || !('drawer' in location)) return;
        if (this.slides.open(location.drawer.slot, location.drawer.drawer, this.host.is_reduced_motion())) {
            this.host.on_change(location.drawer.slot, location.drawer.drawer);
            this.host.reaim(location.drawer.slot);
        }
    }

    /** Count only player-operated stops. Restored drawers enter with an empty contact queue. */
    private mark_contact(slot: string, is_instant: boolean): void {
        if (globalThis.document?.hidden) return;
        if (!is_instant) this.contacts.set(slot, performance.now() + 700);
        else {
            this.contacts.delete(slot);
            bench_sound.play('drawer_open');
        }
    }

    /** A drawer was asked to move: its contents leave or come back, the page hears of it and a drawer view is framed anew. */
    private changed(slot_id: string): void {
        this.host.resync();
        this.host.on_change(slot_id, this.wanted(slot_id));
        this.host.reaim(slot_id);
        this.host.wake();
    }
}

function item_key(item: Item | undefined): string { return `${item?.item_id ?? ''}:${JSON.stringify(item?.location)}`; }

/** The first bench part the ray meets that can be clicked or dropped on: the top, the pegboard or a drawer (a cabinet panel does not hide the parts behind it). */
export function first_bench_part(ray: THREE.Raycaster, room: THREE.Group, include_frame = false): THREE.Intersection | undefined {
    // Hover needs only furniture. Avoid a second raycast through all machine geometry.
    const roots = include_frame ? room.children.filter(child => child.name.startsWith('bench:')) : room.children;
    return ray.intersectObjects(roots, true).find(hit => (include_frame && hit.object.name === 'stand-frame') || ['top', 'wall'].includes(hit.object.name) || hit.object.name.startsWith('drawer:'));
}

/** What a click or drag on a bench part means: which bench, which focus level it leads to, and (on a drawer) which drawer and whether it is the sliding front. */
export interface BenchPartClick { slot_id: string; level: 'surface' | 'wall' | 'drawers'; drawer: number | null; is_front: boolean }

/** Reads a bench part the ray met (see `first_bench_part`). */
export function bench_part_click(part: THREE.Intersection): BenchPartClick {
    const name = part.object.name;
    const drawer = name.startsWith('drawer:') ? Number(name.slice('drawer:'.length)) : null;
    return { slot_id: bench_slot_of(part.object) ?? '', level: drawer !== null ? 'drawers' : name === 'wall' ? 'wall' : 'surface', drawer, is_front: part.object.userData.is_front === true };
}
