/**
 * After a parcel is unpacked, the contents leave the open box and the empty box goes away:
 * - each thing waits, hidden in the open box, until its real look is built (a machine's model), then rises straight up until it is clear of the box, travels over high enough to miss it, and comes
 *   straight down where it now belongs (1.2 to 1.9 s);
 * - once every one is clear (never before: they would pass through it), the empty box folds flat (flaps close, the
 *   walls collapse sideways) and then floats up out of view.
 * Flights are kept per item id in world coordinates: the room is rebuilt several times while an unpack lands
 * (the machine's board and definition arrive), and each rebuild makes new meshes that must carry on mid-air.
 */
// External
import * as THREE from 'three';

// Ours
import type { Workshop } from '@shared-types/generated';
import { dispose_visual } from './item_visual';

export const FOLD_MS = 1300;
export const AWAY_MS = 700;
const STAGGER_MS = 150;
/** The longest a thing waits, hidden in the open box, for its real look before it flies anyway. */
const MODEL_WAIT_MS = 4000;
/** Height above the higher of the box top and the destination at which the contents travel over. */
const CRUISE_M = 0.12;
const FLAP_NAMES = ['flap:front', 'flap:back', 'flap:left', 'flap:right'];

const ease_in_out = (t: number): number => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);
const clamp01 = (t: number): number => Math.min(1, Math.max(0, t));

interface Options {
    scene: () => THREE.Scene;
    /** Height of an item in metres (its group is built around its centre). */
    height: (item_id: string) => number;
    is_held: (item_id: string) => boolean;
    /** Ends any arrival effect on a thing, leaving it exactly where the room put it. */
    settle: (group: THREE.Object3D) => void;
    is_reduced_motion: () => boolean;
    /** The camera is asked to frame the place where the biggest thing landed. */
    focus: (item_id: string) => void;
}

interface Flight { points: THREE.Vector3[]; lengths: number[]; clear: number; started: number; ms: number; done: boolean }

interface Box {
    item_id: string;
    group: THREE.Object3D;
    base: THREE.Matrix4;
    centre: THREE.Vector3;
    size: readonly [number, number, number];
    /** Ids drawn in the room before the unpack: anything new after it came out of this box. */
    known: Set<string>;
    is_unpacked: boolean;
    fold_start: number | null;
    flaps: Map<THREE.Object3D, THREE.Euler>;
}

/** A world point in the coordinates of a group's parent. */
function to_local(group: THREE.Object3D, world: THREE.Vector3): THREE.Vector3 {
    if (group.parent === null) return world.clone();
    group.parent.updateWorldMatrix(true, false);
    return group.parent.worldToLocal(world.clone());
}

export class UnboxExit {
    private box: Box | null = null;
    private readonly flights = new Map<string, Flight>();
    /** Things out of the box still waiting, hidden, for their real look (a machine shows a see-through size box until its model is built), with the clock time they started waiting. */
    private readonly waiting = new Map<string, number>();
    private launched = 0;
    /** Animation time: each frame adds at most 100 ms, so a stalled frame (shaders compiling after a rebuild) slows the animation instead of skipping it. */
    private clock = 0;
    private last_now: number | null = null;

    public constructor(private readonly options: Options) {}

    /** True while contents fly or the empty box folds or floats away. */
    public get is_busy(): boolean { return this.box !== null || this.flights.size > 0 || this.waiting.size > 0; }

    /** Takes the opened box out of the room, before the room is rebuilt without it; `size_mm` is its catalogue size. */
    public take(item_id: string, meshes: Map<string, THREE.Object3D>, size_mm: readonly number[] | undefined): void {
        this.finish(meshes);
        const group = meshes.get(item_id);
        if (group === undefined || size_mm === undefined || this.options.is_reduced_motion()) return;
        const known = new Set(meshes.keys());
        meshes.delete(item_id);
        this.options.scene().attach(group);
        const label = group.getObjectByName('label');
        if (label) label.visible = false;
        group.updateMatrix();
        const size = [size_mm[0]! / 1000, size_mm[1]! / 1000, size_mm[2]! / 1000] as const;
        this.box = { item_id, group, base: group.matrix.clone(), centre: group.position.clone(), size, known, is_unpacked: false, fold_start: null, flaps: new Map() };
    }

    /** The room drew the parcel again, still sealed, while the unpack lands: hide it so it never shows closed. */
    public hide_sealed(meshes: ReadonlyMap<string, THREE.Object3D>): void {
        const sealed = this.box === null ? undefined : meshes.get(this.box.item_id);
        if (sealed) sealed.visible = false;
    }

    /** The bench refused the unpack: the open box goes, the sealed one shows again. */
    public refused(meshes: ReadonlyMap<string, THREE.Object3D>, item_id: string): void {
        const sealed = meshes.get(item_id);
        if (sealed) sealed.visible = true;
        if (this.box?.item_id === item_id) this.drop_box();
    }

    /** After each rebuild: once the parcel is gone from the workshop, everything new came out of it and flies out. */
    public after_sync(workshop: Workshop, meshes: ReadonlyMap<string, THREE.Object3D>): void {
        const box = this.box;
        if (box === null) return;
        if (!box.is_unpacked && workshop.items[box.item_id] === undefined) {
            box.is_unpacked = true;
            const fresh = [...meshes.keys()].filter(id => !box.known.has(id)).sort((a, b) => this.options.height(b) - this.options.height(a));
            for (const id of fresh) this.waiting.set(id, this.clock);
            if (fresh[0] !== undefined) this.options.focus(fresh[0]);
        }
        if (box.fold_start === null) this.hide_sealed(meshes);
        this.release(meshes);
    }

    /** Sends out each waiting thing whose real look is there (or that waited long enough); the others stay hidden in the box. */
    private release(meshes: ReadonlyMap<string, THREE.Object3D>): void {
        for (const [id, since] of this.waiting) {
            const group = meshes.get(id);
            const is_late = this.clock - since > MODEL_WAIT_MS;
            if (group === undefined) { if (is_late) this.waiting.delete(id); continue; }
            if (group.getObjectByName('visual:machine') !== undefined && !is_late) { group.visible = false; continue; }
            group.visible = true;
            this.waiting.delete(id);
            this.launch(id, group, this.launched);
            this.launched += 1;
        }
    }

    /** Plans a thing's path from the box floor to its place: up until clear, over, and down. */
    private launch(id: string, group: THREE.Object3D, index: number): void {
        const box = this.box!;
        const [, , h] = box.size;
        const half = this.options.height(id) / 2;
        this.options.settle(group); // or the drop-in's raised start would be taken for its place
        group.updateWorldMatrix(true, false);
        const rest = group.getWorldPosition(new THREE.Vector3());
        const start = new THREE.Vector3(box.centre.x, box.centre.y - h / 2 + 0.01 + half, box.centre.z);
        const clear = new THREE.Vector3(start.x, Math.max(start.y, box.centre.y + h / 2 + half + 0.02), start.z);
        const cruise = Math.max(clear.y, rest.y) + CRUISE_M;
        const above = new THREE.Vector3(rest.x, rest.y + Math.min(0.08, cruise - rest.y), rest.z);
        const points = [start];
        const curve = new THREE.CubicBezierCurve3(clear, new THREE.Vector3(clear.x, cruise, clear.z), new THREE.Vector3(above.x, cruise, above.z), above);
        points.push(...curve.getPoints(24), rest);
        const lengths = [0];
        for (let i = 1; i < points.length; i += 1) lengths.push(lengths[i - 1]! + points[i]!.distanceTo(points[i - 1]!));
        const total = Math.max(1e-6, lengths[lengths.length - 1]!);
        const ms = Math.min(1900, Math.max(1200, 900 + total * 500));
        this.flights.set(id, { points, lengths: lengths.map(l => l / total), clear: start.distanceTo(clear) / total, started: this.clock + index * STAGGER_MS, ms, done: false });
    }

    private at(flight: Flight, s: number): THREE.Vector3 {
        const { points, lengths } = flight;
        let i = 1;
        while (i < lengths.length - 1 && lengths[i]! < s) i += 1;
        const span = Math.max(1e-6, lengths[i]! - lengths[i - 1]!);
        return points[i - 1]!.clone().lerp(points[i]!, clamp01((s - lengths[i - 1]!) / span));
    }

    /** One frame, run after the room's own glide so the flight wins; `other` is passed through for the caller. */
    public step(now: number, meshes: ReadonlyMap<string, THREE.Object3D>, other = false): boolean {
        if (this.last_now !== null) this.clock += Math.min(100, Math.max(0, now - this.last_now));
        this.last_now = now;
        if (!this.is_busy) return other;
        this.release(meshes);
        let all_clear = this.waiting.size === 0;
        for (const [id, flight] of this.flights) {
            const group = meshes.get(id);
            if (this.options.is_held(id)) { this.flights.delete(id); continue; }
            const s = ease_in_out(clamp01((this.clock - flight.started) / flight.ms));
            if (s < flight.clear) all_clear = false;
            if (group !== undefined) group.position.copy(to_local(group, this.at(flight, s)));
            if (s >= 1) this.flights.delete(id);
        }
        const box = this.box;
        if (box !== null && box.is_unpacked) {
            if (box.fold_start === null && all_clear) this.begin_fold(box, this.clock);
            if (box.fold_start !== null && this.fold(box, this.clock - box.fold_start)) this.drop_box();
        }
        return true;
    }

    private begin_fold(box: Box, now: number): void {
        box.fold_start = now;
        const fill = box.group.getObjectByName('fill');
        if (fill) fill.visible = false; // the packing went out with the contents
        for (const name of FLAP_NAMES) { const flap = box.group.getObjectByName(name); if (flap) box.flaps.set(flap, flap.rotation.clone()); }
        box.group.matrixAutoUpdate = false;
    }

    /** Poses the empty box `elapsed` ms into its fold and flight away; true once it is out of view. */
    private fold(box: Box, elapsed: number): boolean {
        const [, , h] = box.size;
        // Flaps close back over the opening first.
        const close = ease_in_out(clamp01(elapsed / (FOLD_MS * 0.35)));
        for (const [flap, from] of box.flaps) flap.rotation.set(from.x * (1 - close), from.y, from.z * (1 - close));
        // Then the walls collapse sideways, like a carton pushed flat: the top slides over as the height goes.
        const angle = ease_in_out(clamp01((elapsed - FOLD_MS * 0.3) / (FOLD_MS * 0.7))) * 1.48;
        const shear = new THREE.Matrix4().set(1, Math.sin(angle), 0, 0, 0, Math.cos(angle), 0, 0, 0, 0, 1, 0, 0, 0, 0, 1);
        const pose = box.base.clone()
            .multiply(new THREE.Matrix4().makeTranslation(0, -h / 2, 0))
            .multiply(shear)
            .multiply(new THREE.Matrix4().makeTranslation(0, h / 2, 0));
        // Folded, it floats up and back out of the picture.
        const away = clamp01((elapsed - FOLD_MS) / AWAY_MS);
        const lift = away * away;
        const world = new THREE.Matrix4().makeTranslation(0, lift * 1.4, -lift * 0.6).multiply(new THREE.Matrix4().makeTranslation(box.centre.x, box.centre.y, box.centre.z))
            .multiply(new THREE.Matrix4().makeRotationX(-lift * 0.6)).multiply(new THREE.Matrix4().makeScale(1 - lift * 0.5, 1 - lift * 0.5, 1 - lift * 0.5))
            .multiply(new THREE.Matrix4().makeTranslation(-box.centre.x, -box.centre.y, -box.centre.z));
        box.group.matrix.copy(world.multiply(pose));
        box.group.matrixWorldNeedsUpdate = true;
        return elapsed >= FOLD_MS + AWAY_MS;
    }

    private drop_box(): void {
        if (this.box === null) return;
        this.box.group.removeFromParent();
        dispose_visual(this.box.group);
        this.box = null;
    }

    /** Ends everything at once (a second parcel opened, the room closed): things land where they belong, the box goes. */
    public finish(meshes?: ReadonlyMap<string, THREE.Object3D>): void {
        for (const [id, flight] of this.flights) { const group = meshes?.get(id); if (group) group.position.copy(to_local(group, flight.points[flight.points.length - 1]!)); }
        for (const id of this.waiting.keys()) { const group = meshes?.get(id); if (group) group.visible = true; }
        this.flights.clear();
        this.waiting.clear();
        this.drop_box();
    }
}
