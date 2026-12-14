/** One thing in the player's hand: it moves itself, shows where it will come to rest, and says what a release does. */
import * as THREE from 'three';

import type { Item, Location, ShopEntry, Workshop } from '@shared-types/generated';
import { WORKSHOP_TUNING } from '../../workshop/tuning';
import { land_in_drawer, land_on_top, land_on_wall } from '../../workshop/landing';
import type { Landing, LandingWorld } from '../../workshop/landing';
import { is_above } from '../../workshop/pile';
import { bench_slot_of, DRAWER_LIP_M, drawer_left_x, item_centre, surface_position_mm, wall_top_y } from './workshop_layout';
import type { BenchFrame } from './workshop_layout';
import { dispose_visual } from './item_visual';
import { build_shadow, dispose_shadow, tint_shadow } from './shadow';
import { hanger_for } from './hanger_visual';
import type { WorkBeds } from './work_beds';
import type { View } from './shadow';

const MM = 0.001;
const Y = new THREE.Vector3(0, 1, 0);
/** How far in front of the pegboard a hung thing floats while it is held. */
const WALL_LIFT_M = 0.03;

/** What a carry needs from the room. */
export interface CarryHost {
    room: THREE.Group;
    meshes: Map<string, THREE.Group>;
    frames: () => readonly BenchFrame[];
    workshop: () => Workshop | undefined;
    entry_of: (catalogue_id: string) => ShopEntry | undefined;
    is_lid_open: (item_id: string) => boolean;
    is_grid_on: () => boolean;
    /** The machine whose close view is up, or null. */
    stage: () => string | null;
    /** The machine this thing would be fitted to with the pointer where it is, or null. */
    mount_under: (item_id: string, ray: THREE.Ray, is_wall_or_drawer: boolean, is_on_tray: boolean) => string | null;
    /** Puts blanks and clamps on a machine's bed. */
    beds: () => WorkBeds;
    /** The cables are redrawn between where their ends are now. */
    cables_moved: () => void;
    is_over_bin: (ray: THREE.Raycaster) => boolean;
}

export type Release =
    | { kind: 'drop'; to: Location }
    | { kind: 'mount'; machine_id: string }
    | { kind: 'tray' }
    | { kind: 'bin' }
    | { kind: 'cancel'; reason: string | null };

interface Follower { id: string; group: THREE.Group; offset: THREE.Vector3; yaw: number }

type Area = 'wall' | 'drawer' | 'floor' | 'tray' | 'other';

export class Carry {
    public mount_id: string | null = null;
    private readonly group: THREE.Group;
    private readonly size: readonly [number, number, number];
    private readonly yaw_deg: number;
    private turn_deg = 0;
    /** From the point grabbed to the thing's centre. */
    private readonly offset: THREE.Vector3;
    /** Height of the grabbed point above the thing's underside; the pointer drags that height. */
    private readonly grab_up: number;
    private readonly followers: Follower[] = [];
    private readonly shadows: Record<View, THREE.Mesh>;
    private shadow: THREE.Mesh | null = null;
    private landing: Landing | null = null;
    private is_on_tray = false;
    private is_on_bin = false;

    public constructor(private readonly host: CarryHost, public readonly item_id: string, group: THREE.Group, size_mm: readonly [number, number, number], press: THREE.Raycaster, selected: ReadonlySet<string>) {
        this.group = group;
        this.size = size_mm;
        this.yaw_deg = (-group.rotation.y * 180) / Math.PI;
        const h = size_mm[2] * MM;
        const hit = press.intersectObject(group, true).find(found => found.object instanceof THREE.Mesh)?.point ?? group.position;
        this.grab_up = Math.max(0, Math.min(h, hit.y - (group.position.y - h / 2)));
        this.offset = group.position.clone().sub(hit);
        this.shadows = { top: build_shadow(group, 'top'), front: build_shadow(group, 'front') };
        this.gather(selected);
    }

    /** Everything that travels with the thing: what lies on it, what is fitted to it, and the rest of a selection. */
    private gather(selected: ReadonlySet<string>): void {
        const items = this.host.workshop()?.items ?? {};
        const lead = selected.has(this.item_id) ? [...selected] : [this.item_id];
        for (const [id, group] of this.host.meshes) {
            if (id === this.item_id) continue;
            const location = items[id]?.location;
            const fitted_to = location !== undefined && typeof location !== 'string' && 'on_machine' in location ? location.on_machine.machine : null;
            const is_riding = fitted_to === this.item_id || lead.some(base => is_above(items, id, base));
            const is_beside = lead.includes(id) && location !== undefined && typeof location !== 'string' && 'surface' in location;
            if (!is_riding && !is_beside) continue;
            this.followers.push({ id, group, offset: group.position.clone().sub(this.group.position), yaw: group.rotation.y });
        }
    }

    /** The ids of everything in the hand. */
    public get ids(): string[] { return [this.item_id, ...this.followers.map(follower => follower.id)]; }

    private get yaw(): number { return (((this.yaw_deg + this.turn_deg) % 360) + 360) % 360; }

    /** Turns the thing in the hand. */
    public turn(degrees: number): void { this.turn_deg += degrees; }

    private world(): LandingWorld {
        return { frames: this.host.frames(), items: this.host.workshop()?.items ?? {}, entry_of: this.host.entry_of, is_lid_open: this.host.is_lid_open };
    }

    /** What the pointer is looking at, leaving out what is in the hand. */
    private look(ray: THREE.Raycaster): { area: Area; point: THREE.Vector3 | null; drawer: number; slot: string | null } {
        const carried = new Set<THREE.Object3D>([this.group, ...this.followers.map(follower => follower.group)]);
        const items = this.host.workshop()?.items ?? {};
        for (const hit of ray.intersectObjects(this.host.room.children, true)) {
            if (hit.object instanceof THREE.Sprite) continue;
            let node: THREE.Object3D | null = hit.object;
            while (node !== null && node.parent !== this.host.room) node = node.parent;
            if (node === null || carried.has(node) || node.name === 'drop_shadow' || node.name.startsWith('cable:') || node.name === 'outline') continue;
            const name = hit.object.name;
            if (node.name.startsWith('item:')) {
                const location = items[node.name.slice('item:'.length)]?.location;
                if (location !== undefined && typeof location !== 'string' && 'wall' in location) return { area: 'wall', point: hit.point, drawer: 0, slot: location.wall.slot };
                if (location !== undefined && typeof location !== 'string' && 'drawer' in location) return { area: 'drawer', point: hit.point, drawer: location.drawer.drawer, slot: location.drawer.slot };
                return { area: 'other', point: hit.point, drawer: 0, slot: null };
            }
            const slot = bench_slot_of(hit.object);
            if (name.startsWith('drawer:')) return { area: 'drawer', point: hit.point, drawer: Number(name.slice('drawer:'.length)), slot };
            const area: Area = name === 'wall' || name === 'floor' || name === 'tray' ? name : 'other';
            return { area, point: hit.point, drawer: 0, slot };
        }
        const floor = ray.ray.intersectPlane(new THREE.Plane(Y, 0), new THREE.Vector3());
        return { area: floor === null ? 'other' : 'floor', point: floor, drawer: 0, slot: null };
    }

    /** The bench nearest along the row. */
    private bench_at(x: number): BenchFrame | undefined {
        const away = (frame: BenchFrame): number => Math.max(0, frame.left_x - x, x - frame.left_x - frame.width);
        return [...this.host.frames()].sort((a, b) => away(a) - away(b))[0];
    }

    /** Where on the horizontal plane at the grabbed height the thing's centre is now wanted. */
    private wanted(ray: THREE.Ray, near: BenchFrame): THREE.Vector3 | null {
        const at = (bench: number): THREE.Vector3 | null => ray.intersectPlane(new THREE.Plane(Y, -(bench + this.grab_up)), new THREE.Vector3());
        const first = at(near.height);
        if (first === null) return null;
        const bench = this.bench_at(first.x + this.offset.x);
        const point = (bench === undefined || bench.height === near.height ? first : at(bench.height) ?? first).clone();
        return point.add(new THREE.Vector3(this.offset.x, 0, this.offset.z));
    }

    /** Moves the thing to where the pointer puts it. */
    public move(ray: THREE.Raycaster): void {
        const seen = this.look(ray);
        const near = this.bench_at(seen.point?.x ?? this.group.position.x);
        if (near === undefined) return;
        const want = this.wanted(ray.ray, near);
        this.is_on_tray = seen.area === 'tray';
        this.mount_id = this.host.mount_under(this.item_id, ray.ray, seen.area === 'wall' || seen.area === 'drawer', this.is_on_tray);
        this.landing = null;
        this.is_on_bin = this.host.stage() === null && this.host.is_over_bin(ray);
        if (this.is_on_bin) {
            this.mount_id = null;
            this.hover(want ?? seen.point, near);
            this.show('top', null, 0, false);
        } else if (this.mount_id !== null) {
            this.face_bed(this.mount_id);
            const bed = this.host.beds().follow(this.mount_id, this.item_id, this.group, ray.ray);
            if (bed === null) this.hover(want ?? seen.point, near);
            this.show('top', bed, this.group.rotation.y, true);
        } else if (this.host.stage() !== null) {
            this.hover(seen.point ?? want, near);
            this.show('top', seen.point, this.group.rotation.y, this.is_on_tray);
        } else {
            this.land(ray.ray, seen, want, near);
        }
        this.lead_followers();
    }

    /** Over a bed a fitted thing keeps its angle and a new one lies square to the machine; the wheel turns either. */
    private face_bed(machine_id: string): void {
        const location = this.host.workshop()?.items[this.item_id]?.location;
        const is_fitted = typeof location === 'object' && 'on_machine' in location && location.on_machine.machine === machine_id;
        const square = this.host.meshes.get(machine_id)?.rotation.y ?? 0;
        this.group.rotation.y = is_fitted ? -(this.yaw * Math.PI) / 180 : square - (this.turn_deg * Math.PI) / 180;
    }

    /** In the hand above a point, with no place of its own there. */
    private hover(point: THREE.Vector3 | null, near: BenchFrame): void {
        if (point === null) return;
        this.group.position.set(point.x, Math.max(point.y, near.height) + (this.size[2] * MM) / 2 + WORKSHOP_TUNING.pick_lift_m, point.z);
        this.group.rotation.y = -(this.yaw * Math.PI) / 180;
    }

    private land(ray: THREE.Ray, seen: ReturnType<Carry['look']>, want: THREE.Vector3 | null, near: BenchFrame): void {
        const world = this.world();
        const bench = this.host.frames().find(frame => frame.slot_id === seen.slot) ?? near;
        const entry = this.host.entry_of(world.items[this.item_id]?.catalogue_id ?? '');
        if (seen.area === 'drawer' && seen.point !== null && entry?.allowed.drawer === true) {
            const slot = this.host.workshop()?.slots.find(candidate => candidate.slot_id === bench.slot_id);
            const spec = slot !== undefined && 'workbench' in slot.kind ? slot.kind.workbench.drawers[seen.drawer] : undefined;
            if (spec !== undefined) {
                const at = { x: (seen.point.x + this.offset.x - drawer_left_x(bench)) / MM, y: (seen.point.z - bench.depth / 2 - DRAWER_LIP_M) / MM };
                this.landing = land_in_drawer(world, this.item_id, bench.slot_id, seen.drawer, { x: spec.inner_x_mm, y: spec.inner_y_mm }, at, this.yaw);
            }
        } else if (seen.area === 'wall' && entry?.allowed.wall === true) {
            const on_wall = ray.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 0, 1), bench.depth / 2 - 0.01), new THREE.Vector3());
            if (on_wall !== null) {
                const [w, h] = [this.size[0] * MM, this.size[2] * MM];
                const cell = {
                    column: Math.round((on_wall.x + this.offset.x - w / 2 - bench.left_x) / WORKSHOP_TUNING.wall_pitch_m),
                    row: Math.round((wall_top_y(bench) - (on_wall.y + this.offset.y + h / 2)) / WORKSHOP_TUNING.wall_pitch_m),
                };
                this.landing = land_on_wall(world, this.item_id, bench.slot_id, cell, hanger_for(entry));
            }
        }
        const frame = want === null ? undefined : this.bench_at(want.x);
        if (this.landing === null && seen.area === 'floor' && seen.point !== null && (frame === undefined || want === null || Math.abs(want.z) > frame.depth / 2 + 0.1 || want.x < frame.left_x || want.x > frame.left_x + frame.width)) {
            this.landing = { to: { floor: { x_mm: Math.round((seen.point.x + this.offset.x) / MM) } }, is_ok: true, reason: null, base_mm: 0 };
        }
        if (this.landing === null && frame !== undefined && want !== null) {
            const at = surface_position_mm(frame, want.x, want.z);
            this.landing = land_on_top(world, this.item_id, frame.slot_id, { x: at.x_mm, y: at.y_mm }, this.yaw, this.host.is_grid_on());
        }
        this.pose(this.landing, want, near);
    }

    /** The thing and its shadow where `landing` says. */
    private pose(landing: Landing | null, want: THREE.Vector3 | null, near: BenchFrame): void {
        if (landing === null) { this.hover(want, near); this.show('top', null, 0, false); return; }
        const to = landing.to;
        const centre = item_centre(this.host.frames(), to, this.size);
        if (centre === null || typeof to === 'string') return;
        const half_h = (this.size[2] * MM) / 2;
        const up = landing.base_mm * MM;
        const lift = WORKSHOP_TUNING.pick_lift_m;
        const turn = 'surface' in to || 'drawer' in to ? -(this.yaw * Math.PI) / 180 : 0;
        this.group.rotation.y = turn;
        if ('wall' in to) {
            this.group.position.set(centre.x, centre.y, centre.z + WALL_LIFT_M);
            this.show('front', new THREE.Vector3(centre.x, centre.y, centre.z - (this.size[1] * MM) / 2 + 0.004), 0, landing.is_ok);
            return;
        }
        this.group.position.set(centre.x, centre.y + up + lift, centre.z);
        this.show('top', new THREE.Vector3(centre.x, centre.y + up - half_h, centre.z), turn, landing.is_ok);
    }

    private show(view: View, at: THREE.Vector3 | null, turn: number, is_ok: boolean): void {
        const shadow = at === null ? null : this.shadows[view];
        if (this.shadow !== shadow && this.shadow !== null) this.host.room.remove(this.shadow);
        this.shadow = shadow;
        if (shadow === null || at === null) return;
        shadow.position.copy(at);
        if (view === 'top') shadow.position.y += 0.002;
        shadow.rotation.y = view === 'top' ? turn : 0;
        tint_shadow(shadow, is_ok);
        this.host.room.add(shadow);
    }

    private lead_followers(): void {
        const turn = -(this.turn_deg * Math.PI) / 180;
        for (const follower of this.followers) {
            follower.group.position.copy(follower.offset).applyAxisAngle(Y, turn).add(this.group.position);
            follower.group.rotation.y = follower.yaw + turn;
        }
        this.host.cables_moved();
    }

    /** The way the thing now faces against the machine it is fitted to, in degrees. */
    public turn_against(host: THREE.Group | undefined): number {
        const angle = ((this.group.rotation.y - (host?.rotation.y ?? 0)) * 180) / Math.PI;
        return (Math.round((((angle % 360) + 360) % 360) * 10) / 10) % 360;
    }

    /** Leans the thing into the movement of the hand; level again with 0. */
    public tilt(angle: number): void { this.group.rotation.z = angle; }

    /** After the room was rebuilt under the hand, the same things stay in it. */
    public reattach(): void {
        for (const [id, group] of [[this.item_id, this.group] as const, ...this.followers.map(f => [f.id, f.group] as const)]) {
            const fresh = this.host.meshes.get(id);
            if (fresh !== undefined && fresh !== group) { this.host.room.remove(fresh); dispose_visual(fresh); }
            this.host.room.add(group);
            this.host.meshes.set(id, group);
        }
        if (this.shadow !== null) this.host.room.add(this.shadow);
    }

    /** The meshes that must outlive a rebuild of the room. */
    public holds(object: THREE.Object3D): boolean {
        return object === this.group || object === this.shadow || this.followers.some(follower => follower.group === object);
    }

    /** Lets go: the outline goes, and the answer says what happens to the thing. */
    public release(items: Record<string, Item | undefined>): Release {
        this.end();
        if (this.is_on_bin) return { kind: 'bin' };
        if (this.mount_id !== null) return { kind: 'mount', machine_id: this.mount_id };
        if (this.host.stage() !== null) {
            const location = items[this.item_id]?.location;
            const is_fitted = location !== undefined && typeof location !== 'string' && 'on_machine' in location;
            return this.is_on_tray && is_fitted ? { kind: 'tray' } : { kind: 'cancel', reason: null };
        }
        if (this.landing === null) return { kind: 'cancel', reason: null };
        return this.landing.is_ok ? { kind: 'drop', to: this.landing.to } : { kind: 'cancel', reason: this.landing.reason };
    }

    /** Takes the outline off the room. */
    public end(): void {
        if (this.shadow !== null) this.host.room.remove(this.shadow);
        this.shadow = null;
        for (const shadow of Object.values(this.shadows)) dispose_shadow(shadow);
    }
}
