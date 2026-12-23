/** One thing in the player's hand: it moves itself, shows where it will come to rest, and says what a release does. */
import * as THREE from 'three';

import type { Item, Location, ShopEntry, Workshop } from '@shared-types/generated';
import { WORKSHOP_TUNING } from '../../workshop/tuning';
import { ReceiverCache, land_in_drawer, guided_top, land_on_wall } from '../../workshop/landing';
import type { Landing, LandingWorld } from '../../workshop/landing';
import { formation_reason, follow_moves } from '../../workshop/group_move';
import type { PlacementProposal } from '../../workshop/group_move';
import { FineMotion } from '../../workshop/hand_intent';
import type { Guides } from '../../workshop/placement_guides';
import { is_above } from '../../workshop/pile';
import { bench_slot_of, DRAWER_LIP_M, drawer_left_x, item_centre, drawer_rows, wall_top_y } from './workshop_layout';
import type { BenchFrame } from './workshop_layout';
import { dispose_visual } from './item_visual';
import { build_shadow, dispose_shadow, tint_shadow } from './shadow';
import { hanger_for } from './hanger_visual';
import { PlacementMarks } from './placement_marks';
import { BedGrip } from './work_area';
import type { Offset } from './work_area';
import type { WorkBeds } from './work_beds';
import type { View } from './shadow';

const MM = 0.001;
const Y = new THREE.Vector3(0, 1, 0);
/** How far in front of the pegboard a hung thing floats while it is held. */
const WALL_LIFT_M = 0.03;

/** What a carry needs from the room. */
export interface CarryHost {
    canvas: HTMLCanvasElement;
    next_proposal: () => number;
    reduced_motion: () => boolean;
    drawer_ready: (slot: string, index: number) => boolean;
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
    | { kind: 'drop'; to: Location; proposal: PlacementProposal }
    | { kind: 'mount'; machine_id: string }
    | { kind: 'tray' }
    | { kind: 'bin' }
    | { kind: 'cancel'; reason: string | null };

interface Follower { id: string; group: THREE.Group; offset: THREE.Vector3; yaw: number }

type Area = 'wall' | 'drawer' | 'floor' | 'tray' | 'other';

export class Carry {
    public mount_id: string | null = null;
    private readonly marks = new Map<string, PlacementMarks>();
    private readonly group: THREE.Group;
    private readonly size: readonly [number, number, number];
    private readonly yaw_deg: number;
    private turn_deg = 0;
    private readonly grip = new BedGrip();
    private bed_key = '';
    private bed_guides: Guides = {};
    public bed_place: Offset | null = null;
    /** From the point grabbed to the thing's centre. */
    private readonly offset: THREE.Vector3;
    private readonly local: THREE.Vector3;
    private readonly precision = new FineMotion();
    private receiver = '';
    private guides: Guides = {};
    private fine = false;
    private bypass = false;
    private readonly source = new Map<string, string>();
    private destination: { id: string; location: string } | null = null;
    private readonly layout: string;
    private readonly table = new Map<string, string>();
    /** Height of the grabbed point above the thing's underside; the pointer drags that height. */
    private readonly grab_up: number;
    private readonly followers: Follower[] = [];
    private readonly shadows: Record<View, THREE.Mesh>;
    private readonly clip = [new THREE.Plane(), new THREE.Plane(), new THREE.Plane(), new THREE.Plane()];
    private shadow: THREE.Mesh | null = null;
    private landing: Landing | null = null;
    private proposal: PlacementProposal | null = null;
    /** Development replay reads the proposal without mutating the hand. */
    public sample() {
        const grip = this.local.clone().negate().applyAxisAngle(Y, this.group.rotation.y).add(this.group.position);
        return { bed: this.bed_place, machine: this.mount_id, proposal: this.proposal, grip: grip.toArray(), guides: this.guides, members: this.ids };
    }
    private roots = new Set<string>();
    private is_on_tray = false;
    private is_on_bin = false;

    public constructor(private readonly host: CarryHost, public readonly item_id: string, group: THREE.Group, size_mm: readonly [number, number, number], local: THREE.Vector3, selected: ReadonlySet<string>) {
        this.layout = this.layout_key();
        this.group = group;
        this.size = size_mm;
        this.yaw_deg = (-group.rotation.y * 180) / Math.PI;
        const h = size_mm[2] * MM;
        this.local = local.clone().multiply(group.scale).negate();
        this.grab_up = Math.max(0, h / 2 - this.local.y);
        this.offset = this.local.clone();
        this.shadows = { top: build_shadow(group, 'top'), front: build_shadow(group, 'front') };

        if (!this.host.stage()) this.gather(selected);
        const items = this.host.workshop()?.items ?? {};
        for (const id of this.ids) {
            const location = items[id]?.location;
            const size = this.host.entry_of(items[id]?.catalogue_id ?? '')?.size_mm;
            if (size) this.marks.set(id, new PlacementMarks(size[0] * MM, size[1] * MM));
            this.source.set(id, JSON.stringify(location));
            this.table.set(id, JSON.stringify(items[id]?.state.table_placement));
            if (location && typeof location !== 'string' && 'surface' in location && location.surface.stacked_on) {
                const base = location.surface.stacked_on;
                this.source.set(base, JSON.stringify(items[base]?.location));
            }
        }
    }

    /** Everything that travels with the thing: what lies on it, what is fitted to it, and the rest of a selection. */
    private gather(selected: ReadonlySet<string>): void {
        const items = this.host.workshop()?.items ?? {};
        const start = items[this.item_id]?.location;
        const lead = selected.has(this.item_id) && start && typeof start !== 'string' && 'surface' in start
            ? [...selected].filter(id => {
                const loc = items[id]?.location;
                return loc && typeof loc !== 'string' && 'surface' in loc && loc.surface.slot === start.surface.slot;
            }) : [this.item_id];
        this.roots = new Set(lead.filter(id => !lead.some(base => is_above(items, id, base))));
        for (const [id, group] of this.host.meshes) {
            if (id === this.item_id) continue;
            const location = items[id]?.location;
            const fitted_to = location !== undefined && typeof location !== 'string' && 'on_machine' in location ? location.on_machine.machine : null;
            const is_riding = (fitted_to !== null && lead.includes(fitted_to)) || lead.some(base => is_above(items, id, base));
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

    /** Moving a bench changes the projection even if every item still has its original coordinates. */
    private layout_key(): string {
        return JSON.stringify(this.host.workshop()?.slots.map(slot => [slot.slot_id, slot.kind]));
    }

    /** Ignore unrelated state updates but never put a stale pose over a new location. */
    public unchanged(): boolean {
        const items = this.host.workshop()?.items ?? {};
        if (this.layout_key() !== this.layout) return false;
        if (this.destination && JSON.stringify(items[this.destination.id]?.location) !== this.destination.location) return false;
        const to = this.landing?.to;
        if (this.landing?.is_ok && to && typeof to !== 'string' && 'drawer' in to &&
            !this.host.drawer_ready(to.drawer.slot, to.drawer.drawer)) return false;
        for (const [id, pose] of this.table) {
            const location = items[id]?.location;
            if (JSON.stringify(items[id]?.state.table_placement) !== pose) return false;
            if (!this.host.stage() && location && typeof location !== 'string' && 'drawer' in location
                && !this.host.drawer_ready(location.drawer.slot, location.drawer.drawer)) return false;
        }
        return [...this.source].every(([id, fingerprint]) => JSON.stringify(items[id]?.location) === fingerprint);
    }

    /** Preview and release share the same refusal and position. */
    public hint(): string | null {
        const result = this.release(this.host.workshop()?.items ?? {});
        if (result.kind === 'cancel') return result.reason ?? 'Move onto a surface';
        if (result.kind !== 'drop' || typeof result.to === 'string') return null;
        const to = result.to;
        const at = 'surface' in to ? to.surface : 'drawer' in to ? to.drawer : null;
        if (!at) return 'wall' in to ? 'Pegboard' : 'Floor';
        const label = 'drawer' in to ? 'Drawer ' + (to.drawer.drawer + 1) : 'Bench';
        const coords = this.fine ? ' · ' + at.x_mm.toFixed(1) + ', ' + at.y_mm.toFixed(1) + ' mm' : '';
        return label + ' · ' + Math.round(this.yaw * 10) / 10 + '°' + coords;
    }

    private cache = new ReceiverCache();
    private cache_revision = -1;

    private world(): LandingWorld {
        const revision = this.host.workshop()?.revision ?? 0;
        if (revision !== this.cache_revision) {
            this.cache = new ReceiverCache();
            this.cache_revision = revision;
        }
        return { cache: this.cache, moving: new Set(this.ids), frames: this.host.frames(), items: this.host.workshop()?.items ?? {}, entry_of: this.host.entry_of, is_lid_open: this.host.is_lid_open };
    }

    /** What the pointer is looking at, leaving out what is in the hand. */
    private look(ray: THREE.Raycaster): { area: Area; point: THREE.Vector3 | null; drawer: number; slot: string | null } {
        const carried = new Set<THREE.Object3D>([this.group, ...this.followers.map(follower => follower.group)]);
        const items = this.host.workshop()?.items ?? {};
        const stage = this.host.stage();
        for (const hit of ray.intersectObjects(this.host.room.children, true)) {
            if (hit.object instanceof THREE.Sprite) continue;
            let node: THREE.Object3D | null = hit.object;
            while (node !== null && node.parent !== this.host.room) node = node.parent;
            if (node === null || carried.has(node) || node.name === 'drop_shadow' || node.name.startsWith('cable:') || node.name === 'outline') continue;
            const name = hit.object.name;
            if (node.name.startsWith('item:')) {
                const id = node.name.slice('item:'.length);
                const location = items[id]?.location;
                if (stage) {
                    if (node.userData.tray_for === stage) return { area: 'tray', point: hit.point, drawer: 0, slot: null };
                    if (id !== stage && (!location || typeof location === 'string' || !('on_machine' in location) || location.on_machine.machine !== stage)) continue;
                }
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
    public move(ray: THREE.Raycaster, fine = false, bypass = false): void {
        this.progress = this.host.reduced_motion() ? 1 : Math.min(1, (performance.now() - this.lifted_at) / 90);
        this.fine = fine;
        this.bypass = bypass;
        this.offset.copy(this.local).applyAxisAngle(Y, -this.yaw * Math.PI / 180);
        this.host.room.updateWorldMatrix(true, true);
        this.bed_place = null;
        this.landing = null;
        this.proposal = null;
        this.mount_id = null;
        this.is_on_bin = false;
        this.is_on_tray = false;
        const seen = this.look(ray);
        const near = this.bench_at(seen.point?.x ?? this.group.position.x);
        if (near === undefined) return;
        const want = this.wanted(ray.ray, near);
        const receiver = JSON.stringify([seen.area === 'drawer' || seen.area === 'wall' ? seen.area : 'top', seen.slot ?? near.slot_id, seen.drawer]);
        if (receiver !== this.receiver) this.guides = {};
        this.receiver = receiver;
        this.is_on_tray = seen.area === 'tray';
        this.mount_id = this.host.mount_under(this.item_id, ray.ray, seen.area === 'wall' || seen.area === 'drawer', this.is_on_tray);
        if (!this.mount_id && this.bed_key) {
            this.bed_key = '';
            this.guides = {};
            this.grip.reset();
        }
        this.is_on_bin = this.host.stage() === null && this.host.is_over_bin(ray);
        if (this.is_on_bin) {
            this.mount_id = null;
            this.hover(want ?? seen.point, near);
            this.show('top', null, 0, false);
        } else if (this.mount_id !== null) {
            const bed_key = 'bed:' + this.mount_id;
            if (this.bed_key !== bed_key) this.bed_guides = {};
            this.bed_key = bed_key;
            this.face_bed(this.mount_id);
            const bed = this.host.beds().follow_pointer({
                machine_id: this.mount_id, item_id: this.item_id, group: this.group, ray: ray.ray, grip: this.grip, fine,
                local: this.local, height: this.grab_up, lift: this.lift, camera: ray.camera, canvas: this.host.canvas,
                previous: this.bed_guides, bypass: this.bypass || this.host.is_grid_on(),
            });
            this.bed_place = bed?.place ?? null;
            this.bed_guides = bed?.guides ?? {};
            this.guides = this.bed_guides;
            if (bed === null) this.hover(want ?? seen.point, near);
            this.show('top', bed?.at ?? null, this.group.rotation.y, true);
        } else if (this.host.stage() !== null) {
            this.hover(seen.point ?? want, near);
            this.show('top', seen.point, this.group.rotation.y, this.is_on_tray);
        } else {
            this.land(ray.ray, seen, want, near, ray.camera);
        }
        const to = this.landing_target();
        const target = this.mount_id ?? this.host.stage() ?? (to && typeof to !== 'string' && 'surface' in to ? to.surface.stacked_on : null);
        this.destination = target ? { id: target, location: JSON.stringify(this.host.workshop()?.items[target]?.location) } : null;
        this.lead_followers();
        const valid = this.release(this.host.workshop()?.items ?? {}).kind !== 'cancel';
        for (const [id, mark] of this.marks) {
            const group = this.host.meshes.get(id);
            if (!group || this.shadow !== this.shadows.top || !this.roots.has(id) && this.roots.size > 0) {
                mark.mesh.removeFromParent();
                continue;
            }
            const at = group.position.clone();
            at.y = this.shadow.position.y - 0.002;
            mark.show(at, group.rotation.y, valid, id === this.item_id ? this.guides : {});
            if (!mark.mesh.parent) this.host.room.add(mark.mesh);
        }
    }

    /** The receiver selected during the latest projection, including its supporting item. */
    private landing_target(): Location | undefined { return this.landing?.to; }

    /** Over a bed a fitted thing keeps its angle and a new one lies square to the machine; the wheel turns either. */
    private face_bed(machine_id: string): void {
        const location = this.host.workshop()?.items[this.item_id]?.location;
        const is_fitted = typeof location === 'object' && 'on_machine' in location && location.on_machine.machine === machine_id;
        const square = this.host.meshes.get(machine_id)?.rotation.y ?? 0;
        this.group.rotation.y = is_fitted ? -(this.yaw * Math.PI) / 180 : square - (this.turn_deg * Math.PI) / 180;
    }

    private readonly lifted_at = performance.now();
    private progress = 0;
    /** Keep refreshing until a frame has actually drawn the full lift. */
    public get lifting(): boolean { return this.progress < 1; }
    private get lift(): number {
        return WORKSHOP_TUNING.pick_lift_m * (1 - (1 - this.progress) ** 3);
    }

    /** In the hand above a point, with no place of its own there. */
    private hover(point: THREE.Vector3 | null, near: BenchFrame): void {
        if (point === null) return;
        this.group.position.set(point.x, Math.max(point.y, near.height) + (this.size[2] * MM) / 2 + this.lift, point.z);
        this.group.rotation.y = -(this.yaw * Math.PI) / 180;
    }

    private land(ray: THREE.Ray, seen: ReturnType<Carry['look']>, want: THREE.Vector3 | null, near: BenchFrame, camera: THREE.Camera): void {
        const world = this.world();
        const bench = this.host.frames().find(frame => frame.slot_id === seen.slot) ?? near;
        const entry = this.host.entry_of(world.items[this.item_id]?.catalogue_id ?? '');
        const project = (point: THREE.Vector3): void => {
            const start = point.clone().project(camera);
            const pixels = (end: THREE.Vector3): number => {
                const delta = end.project(camera).sub(start);
                return Math.hypot(delta.x * this.host.canvas.clientWidth, delta.y * this.host.canvas.clientHeight) / 2;
            };
            world.scale = { x: pixels(point.clone().add(new THREE.Vector3(MM, 0, 0))), y: pixels(point.clone().add(new THREE.Vector3(0, 0, -MM))) };
        };
        if (seen.area === 'drawer' && seen.point !== null) {
            const slot = this.host.workshop()?.slots.find(candidate => candidate.slot_id === bench.slot_id);
            const spec = slot !== undefined && 'workbench' in slot.kind ? slot.kind.workbench.drawers[seen.drawer] : undefined;
            if (spec !== undefined) {
                const row = drawer_rows(bench)[seen.drawer];
                const height = (row?.bottom ?? 0) + 0.01 + this.grab_up;
                const point = ray.intersectPlane(new THREE.Plane(Y, -height), new THREE.Vector3()) ?? seen.point;
                project(point);
                world.mass_limit_g = spec.mass_limit_g;
                const grip = this.precision.update({ key: this.receiver, fine: this.fine, x: point.x, y: point.z });
                const at = { x: (grip.x + this.offset.x - drawer_left_x(bench)) / MM, y: (grip.y + this.offset.z - bench.depth / 2 - DRAWER_LIP_M) / MM };
                this.landing = land_in_drawer(world, this.item_id, bench.slot_id, seen.drawer, { x: spec.inner_x_mm, y: spec.inner_y_mm }, at, this.yaw);
                if (!this.host.drawer_ready(bench.slot_id, seen.drawer) || !this.landing) {
                    const reason = entry?.allowed.drawer ? 'Open the drawer' : 'This cannot go in a drawer';
                    this.landing = { to: { drawer: { slot: bench.slot_id, drawer: seen.drawer, x_mm: at.x, y_mm: at.y, yaw_deg: this.yaw } }, is_ok: false, reason, base_mm: 0 };
                }
            }
        } else if (seen.area === 'wall' && entry?.allowed.wall === true) {
            const on_wall = ray.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 0, 1), bench.depth / 2 - 0.01), new THREE.Vector3());
            if (on_wall !== null) {
                const [w, h] = [this.size[0] * MM, this.size[2] * MM];
                const grip = this.precision.update({ key: this.receiver, fine: this.fine, x: on_wall.x, y: on_wall.y });
                const cell = {
                    column: Math.round((grip.x + this.local.x - w / 2 - bench.left_x) / WORKSHOP_TUNING.wall_pitch_m),
                    row: Math.round((wall_top_y(bench) - (grip.y + this.offset.y + h / 2)) / WORKSHOP_TUNING.wall_pitch_m),
                };
                const source = world.items[this.item_id]?.location;
                const hanger = source && typeof source !== 'string' && 'wall' in source ? source.wall.hanger : hanger_for(entry);
                this.landing = land_on_wall(world, this.item_id, bench.slot_id, cell, hanger);
            }
        }
        const frame = want === null ? undefined : this.bench_at(want.x);
        if (this.landing === null && seen.area === 'floor' && seen.point !== null && (frame === undefined || want === null || Math.abs(want.z) > frame.depth / 2 + 0.1 || want.x < frame.left_x || want.x > frame.left_x + frame.width)) {
            this.landing = { to: { floor: { x_mm: Math.round((seen.point.x + this.offset.x) / MM) } }, is_ok: true, reason: null, base_mm: 0 };
        }
        if (this.landing === null && seen.area !== 'wall' && seen.area !== 'drawer' && seen.point !== null && frame !== undefined && want !== null) {
            project(want);
            const grip = this.precision.update({ key: 'top:' + frame.slot_id, fine: this.fine, x: want.x - this.offset.x, y: want.z - this.offset.z });
            const at = { x: (grip.x + this.offset.x - frame.left_x) / MM, y: (frame.depth / 2 - grip.y - this.offset.z) / MM };
            const result = guided_top({ world, id: this.item_id, slot: frame.slot_id, want: at, yaw: this.yaw,
                grid: this.host.is_grid_on(), bypass: this.bypass, previous: this.guides });
            this.guides = result.guides;
            this.landing = result.landing;
        }
        const from = world.items[this.item_id]?.location;
        if (this.landing && from) {
            const to = this.landing.to;
            const roots: PlacementProposal['roots'] = [[this.item_id, from, to]];
            for (const move of follow_moves(world.items, this.item_id, to, this.roots)) {
                if (!('move_item' in move)) continue;
                const id = move.move_item.item_id;
                const original = world.items[id]?.location;
                if (original) roots.push([id, original, move.move_item.to]);
            }
            const reason = this.landing.reason ?? (roots.length < this.roots.size
                ? 'Move the group onto one bench' : formation_reason(world, roots));
            if (reason) this.landing = { ...this.landing, is_ok: false, reason };
            this.proposal = { serial: this.host.next_proposal(), revision: this.host.workshop()?.revision ?? 0,
                receiver: this.receiver, sources: [...this.source], roots, reason, base_mm: this.landing.base_mm,
                descendants: this.ids.filter(id => !this.roots.has(id)), latches: Object.values(this.guides).map(g => g.id) };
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
        const lift = this.lift;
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
        if (view === 'front') tint_shadow(shadow, is_ok);
        else {
            const material = shadow.material as THREE.MeshBasicMaterial;
            const height = this.group.position.y - this.size[2] * MM / 2 - at.y;
            material.opacity = 0.28 - 0.2 * THREE.MathUtils.clamp(height / 0.1, 0, 1);
            material.clippingPlanes = this.receiver_clip(at);
        }
        this.host.room.add(shadow);
    }

    /** Clip the dark silhouette to the current receiver, independently of the placement outline. */
    private receiver_clip(at: THREE.Vector3): THREE.Plane[] | null {
        const to = this.landing?.to;
        const bed = this.mount_id ? this.host.beds().bed_quad(this.mount_id) : null;
        if (bed) return this.clip_rectangle(bed.x, bed.z, bed.half_x_m, bed.half_z_m, bed.turn);
        if (!to || typeof to === 'string' || 'floor' in to) return null;
        const frame = this.bench_at(at.x);
        if (!frame) return null;
        if ('drawer' in to) {
            const size = frame.drawer_inner_mm[to.drawer.drawer];
            if (!size) return null;
            const half_x = size.x * MM / 2;
            const half_z = size.y * MM / 2;
            return this.clip_rectangle(drawer_left_x(frame) + half_x, frame.depth / 2 + DRAWER_LIP_M + half_z, half_x, half_z, 0);
        }
        return this.clip_rectangle(frame.left_x + frame.width / 2, 0, frame.width / 2, frame.depth / 2, 0);
    }

    /** Planes point into the visible rectangle. */
    private clip_rectangle(x: number, z: number, half_x: number, half_z: number, turn: number): THREE.Plane[] {
        const c = Math.cos(turn), s = Math.sin(turn);
        for (const [index, [dx, dz, reach]] of [[c, -s, half_x], [-c, s, half_x], [s, c, half_z], [-s, -c, half_z]].entries()) {
            this.clip[index]!.setComponents(dx!, 0, dz!, reach! - dx! * x - dz! * z);
        }
        return this.clip;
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
    public tilt(angle: number): void { this.group.rotation.z = this.host.reduced_motion() ? 0 : angle; }

    /** After the room was rebuilt under the hand, the same things stay in it. */
    public reattach(): void {
        this.cache = new ReceiverCache();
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
        return [...this.marks.values()].some(mark => mark.mesh === object) || object === this.group || object === this.shadow || this.followers.some(follower => follower.group === object);
    }

    /** Lets go: the outline goes, and the answer says what happens to the thing. */
    public release(items: Record<string, Item | undefined>): Release {
        if (this.roots.size > 1 && !this.proposal) return { kind: 'cancel', reason: 'Move the group onto one bench' };
        if (this.is_on_bin) return { kind: 'bin' };
        const item = items[this.item_id];
        const kind = item?.kind;
        // The tool height sensor stands on the bed too: without a spot it would silently land in the middle.
        const is_setter = this.host.entry_of(item?.catalogue_id ?? '')?.tags.includes('tool_setter') === true;
        if (this.mount_id && !this.bed_place && (kind === 'stock' || kind === 'workholding' || is_setter))
            return { kind: 'cancel', reason: 'Outside the machine bed' };
        if (this.mount_id !== null) return { kind: 'mount', machine_id: this.mount_id };
        if (this.host.stage() !== null) {
            const location = items[this.item_id]?.location;
            const is_fitted = location !== undefined && typeof location !== 'string' && 'on_machine' in location;
            return this.is_on_tray && is_fitted ? { kind: 'tray' } : { kind: 'cancel', reason: null };
        }
        if (this.landing === null) return { kind: 'cancel', reason: null };
        return this.landing.is_ok && this.proposal ? { kind: 'drop', to: this.landing.to, proposal: this.proposal } : { kind: 'cancel', reason: this.landing.reason };
    }

    /** Takes the outline off the room. */
    public end(): void {
        if (this.shadow !== null) this.host.room.remove(this.shadow);
        this.shadow = null;
        for (const mark of this.marks.values()) mark.dispose();
        this.marks.clear();
        for (const shadow of Object.values(this.shadows)) dispose_shadow(shadow);
    }
}
