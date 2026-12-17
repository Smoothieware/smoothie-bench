// External
import * as THREE from 'three';

// Ours
import type { UnboxPlan, UnboxStep } from '../../workshop/unbox_plan';
import { step_hint } from '../../workshop/unbox_plan';
import { CURSORS } from './cursors';
import { FLAPS, FLAP_OPEN_RAD, PALLET_H } from './parcel/carton';
import type { FlapName } from './parcel/carton';
import { HeldTool, HintArrow } from './parcel/held_tool';
import { TEAR_INSET, crate_screws, envelope_top } from './parcel/others';

/** The side flaps start swinging this long after the long ones, which they sat under. */
const SIDE_FLAP_DELAY_MS = 220;

/** Sounds the hands make on a parcel. */
export type PartSound = 'tape' | 'screw' | 'flap' | 'strap' | 'tear' | 'pop';

/** A slit along the seam: the part of the tape cut so far, as fractions of the seam's length. */
export interface Cut { lo: number; hi: number }

/** How far off the seam the blade may wander and still cut (metres), and the largest jump along it. */
const SEAM_TOLERANCE = 0.025;
const MAX_JUMP = 0.05;
const END_SNAP = 0.03;

/**
 * Grows a slit with the blade at `along` (fraction of the seam, 0..1) and `across` metres off it. The blade can go
 * in anywhere on the tape and cut either way, but it cannot jump: a point too far from the slit starts nothing.
 */
export function extend_cut(cut: Cut | null, along: number, across: number, length: number): Cut | null {
    if (Math.abs(across) > SEAM_TOLERANCE || along * length < -0.03 || (along - 1) * length > 0.03) return cut;
    const at = Math.min(1, Math.max(0, along));
    if (cut === null) return { lo: at, hi: at };
    const jump = MAX_JUMP / length;
    if (at < cut.lo - jump || at > cut.hi + jump) return cut;
    // The last few centimetres at each end count as cut: that bit of tape tears when the flap lifts.
    const lo = Math.min(cut.lo, at), hi = Math.max(cut.hi, at);
    return { lo: lo * length < END_SNAP ? 0 : lo, hi: (1 - hi) * length < END_SNAP ? 1 : hi };
}

export function is_cut_through(cut: Cut | null): boolean { return cut !== null && cut.lo <= 0 && cut.hi >= 1; }

interface Options {
    sound: (sound: PartSound) => void;
    is_reduced_motion: () => boolean;
}

const ease = (t: number): number => 1 - Math.pow(1 - Math.min(1, Math.max(0, t)), 3);

/**
 * Opening a parcel with the hands, on the parcel itself: the knife slits tape and cuts straps, flaps are lifted one
 * by one, screws are backed out with the screwdriver, a lid or sleeve is lifted off, a tear strip pulled, a cap
 * twisted off. State lives here and is applied to the parcel's meshes by name, so the room can be rebuilt at any
 * time. `ready` turns true once the parcel stands open and the player had a look inside.
 */
export class ParcelOpening {
    private readonly parts = new THREE.Group();
    private readonly tool = new HeldTool();
    private readonly arrow: HintArrow;
    private readonly slit: THREE.Mesh;
    private parcel: THREE.Object3D | null = null;
    private step_index = 0;
    private cut: Cut | null = null;
    private readonly straps_cut = new Map<number, number>();
    private readonly flaps = new Map<FlapName, number>();
    private lift_start: number | null = null;
    private tear = 0;
    private is_tearing = false;
    private cap = 0;
    private cap_grip: { side: number; x: number } | null = null;
    private cap_popped: number | null = null;
    private readonly screws: number[];
    private screw_at: number | null = null;
    private reveal_start: number | null = null;
    private is_pressed = false;
    private last_point: THREE.Vector3 | null = null;
    private last_sound = 0;
    /** The time of the last animation step: events are stamped with it, so all timing runs on one clock. */
    private last_ms = performance.now();
    private dirty = true;
    private is_over = false;
    public ready = false;

    public constructor(public readonly item_id: string, private readonly plan: UnboxPlan, private readonly size_m: readonly [number, number, number], private readonly options: Options) {
        const [w, d] = size_m;
        this.parts.name = 'opening';
        this.arrow = new HintArrow(Math.max(0.03, Math.min(0.08, Math.min(w, d) * 0.18)));
        this.slit = new THREE.Mesh(new THREE.BoxGeometry(1, 0.0006, 0.0016), new THREE.MeshBasicMaterial({ color: 0x1a120a }));
        this.slit.name = 'slit';
        this.slit.visible = false;
        this.parts.add(this.tool.group, this.arrow.group, this.slit);
        this.screws = plan.kind === 'crate' ? crate_screws(w, d).map(() => 0) : [];
        this.tool.use(this.tool_for(this.current));
        this.place_resting_tool();
    }

    /** The step the hands are on, or 'reveal' once open. */
    public get current(): UnboxStep | 'reveal' { return this.plan.steps[this.step_index] ?? 'reveal'; }

    /** Words for what to do next. */
    public get hint(): string { return step_hint(this.current); }

    /** The pointer's look: hidden while a 3D tool is over the parcel, a hand for lifting and pulling. */
    public get cursor(): string {
        if (!this.is_over) return CURSORS.point;
        if (this.tool_for(this.current) !== 'none') return 'none';
        return this.is_pressed ? CURSORS.grabbing : CURSORS.grab;
    }

    private tool_for(step: UnboxStep | 'reveal'): 'knife' | 'driver' | 'none' {
        return step === 'seam' || step === 'straps' ? 'knife' : step === 'screws' ? 'driver' : 'none';
    }

    private get top(): number { return this.size_m[2] / 2 + (this.plan.kind === 'pallet' ? 0.003 : 0); }

    public attach(parcel: THREE.Object3D): void {
        this.parcel = parcel;
        parcel.add(this.parts);
        this.dirty = true;
        this.apply(this.last_ms);
    }

    /** Where the pointer's ray meets the parcel's top (or the tube's axis plane), in parcel coordinates. */
    private point_on(ray: THREE.Ray, y: number): THREE.Vector3 | null {
        const parcel = this.parcel;
        if (parcel === null) return null;
        parcel.updateWorldMatrix(true, false);
        const inverse = parcel.matrixWorld.clone().invert();
        const local = ray.clone().applyMatrix4(inverse);
        return local.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 1, 0), -y), new THREE.Vector3());
    }

    private inside(point: THREE.Vector3 | null, margin: number): point is THREE.Vector3 {
        const [w, d] = this.size_m;
        return point !== null && Math.abs(point.x) <= w / 2 + margin && Math.abs(point.z) <= d / 2 + margin;
    }

    /** The parcel's own meshes under the ray, nearest first (not the tools, arrow or name tag). */
    private hits(ray: THREE.Ray): THREE.Intersection[] {
        if (this.parcel === null) return [];
        this.parcel.updateMatrixWorld(true);
        // Meshes only: the room hangs a name-tag sprite on the item, and a sprite cannot be hit without a camera.
        const meshes: THREE.Object3D[] = [];
        this.parcel.traverse(node => { if (node instanceof THREE.Mesh && this.is_touchable(node)) meshes.push(node); });
        return new THREE.Raycaster(ray.origin, ray.direction).intersectObjects(meshes, false);
    }

    /** Shown parts of the parcel itself: not the tools or arrow, and not a cut strap hidden away. */
    private is_touchable(object: THREE.Object3D): boolean {
        for (let node: THREE.Object3D | null = object; node !== null; node = node.parent) if (node === this.parts || !node.visible) return false;
        return true;
    }

    /** Pointer moved with no button: the tool follows it. */
    public hover(ray: THREE.Ray): void { this.track(ray); }

    /** Pointer pressed. True when the parcel is open (kept for the old call sites; `ready` is the signal). */
    public down(ray: THREE.Ray): boolean {
        this.is_pressed = true;
        this.last_ms = Math.max(this.last_ms, performance.now()); // the hold starts now, not at the last drawn frame
        this.tool.is_pressed = this.tool_for(this.current) === 'knife';
        this.last_point = null;
        const step = this.current;
        if (step === 'flaps') this.open_flap(ray);
        else if (step === 'lift') { if (this.hits(ray).length > 0 && this.lift_start === null) { this.lift_start = this.last_ms; this.options.sound('flap'); this.advance(); } }
        else if (step === 'tear') this.grab_tear(ray);
        else if (step === 'cap') this.grab_cap(ray);
        this.track(ray);
        return this.ready;
    }

    /** Pointer moved with the button held. */
    public move(ray: THREE.Ray): boolean { this.track(ray); return this.ready; }

    public up(): void {
        this.is_pressed = false;
        this.tool.is_pressed = false;
        this.tool.turning = 0;
        this.is_tearing = false;
        this.cap_grip = null;
        this.screw_at = null;
        this.last_point = null;
        this.dirty = true;
    }

    private track(ray: THREE.Ray): void {
        const step = this.current;
        this.dirty = true;
        if (step === 'cap') { this.is_over = this.hits(ray).length > 0 || this.cap_grip !== null; this.pull_cap(ray); return; }
        const point = this.point_on(ray, this.top);
        this.is_over = this.inside(point, 0.04) || this.is_tearing;
        if (this.tool_for(step) === 'none') { if (step === 'tear') this.pull_tear(point); return; }
        if (!this.inside(point, 0.03)) {
            // Off the box the blade is not drawn, but a stroke coming in from past the edge still cuts from the very end.
            this.tool.aim(null);
            const near = this.point_on(ray, this.top);
            if (this.inside(near, 0.3) && this.is_pressed && step === 'seam') this.slice_seam(near);
            this.last_point = this.inside(near, 0.3) ? near.clone() : null;
            return;
        }
        this.tool.aim(point);
        if (!this.is_pressed) return;
        if (step === 'seam') this.slice_seam(point);
        else if (step === 'straps') this.cut_straps(point);
        else if (step === 'screws') this.aim_screw(point);
        this.last_point = point.clone();
    }

    private slice_seam(point: THREE.Vector3): void {
        const [w] = this.size_m;
        const before = this.cut;
        // A quick stroke moves far between two pointer samples: cut along the whole segment, a centimetre at a time.
        const from = this.last_point ?? point;
        const steps = Math.max(1, Math.ceil(from.distanceTo(point) / 0.01));
        for (let index = 1; index <= steps; index += 1) {
            const at = from.clone().lerp(point, index / steps);
            this.cut = extend_cut(this.cut, (at.x + w / 2) / w, at.z, w);
        }
        this.tool.is_pressed = Math.abs(point.z) < SEAM_TOLERANCE;
        if (this.cut === before || this.cut === null) return;
        const now = this.last_ms;
        if (now - this.last_sound > 110) { this.options.sound('tape'); this.last_sound = now; }
        if (is_cut_through(this.cut)) this.advance();
    }

    private strap_x(index: number): number { return (index === 0 ? -1 : 1) * this.size_m[0] * 0.3; }

    private cut_straps(point: THREE.Vector3): void {
        const [, d] = this.size_m;
        if (Math.abs(point.z) > d / 2 + 0.01) return;
        for (const index of [0, 1]) {
            if (this.straps_cut.has(index)) continue;
            const x = this.strap_x(index);
            const crossed = this.last_point !== null && (this.last_point.x - x) * (point.x - x) <= 0;
            if (Math.abs(point.x - x) > 0.012 && !crossed) continue;
            this.straps_cut.set(index, this.last_ms);
            this.options.sound('strap');
        }
        if (this.straps_cut.size >= 2) this.advance();
    }

    private aim_screw(point: THREE.Vector3): void {
        const spots = crate_screws(this.size_m[0], this.size_m[1]);
        let best: number | null = null, distance = 0.025;
        spots.forEach(([x, z], index) => {
            const away = Math.hypot(point.x - x, point.z - z);
            if (this.screws[index]! < 1 && away < distance) { best = index; distance = away; }
        });
        this.screw_at = best;
        if (best !== null) { const [x, z] = spots[best]!; this.tool.aim(new THREE.Vector3(x, this.top + 0.0045 + this.screws[best]! * 0.03, z)); }
    }

    /** With the tape slit, one lift opens the top: the long flaps swing out and the side flaps follow on their own. */
    private open_flap(ray: THREE.Ray): void {
        const touched = this.hits(ray).some(hit => hit.object.parent?.name.startsWith('strap:') !== true && hit.object.parent?.name !== 'fill');
        if (!touched || this.flaps.size > 0) return;
        for (const flap of FLAPS) this.flaps.set(flap, this.last_ms + (flap === 'flap:left' || flap === 'flap:right' ? SIDE_FLAP_DELAY_MS : 0));
        this.options.sound('flap');
        this.advance();
    }

    private flap_of(object: THREE.Object3D): FlapName | null {
        for (let node: THREE.Object3D | null = object; node !== null; node = node.parent) if ((FLAPS as readonly string[]).includes(node.name)) return node.name as FlapName;
        return null;
    }

    private grab_tear(ray: THREE.Ray): void {
        const [w, d] = this.size_m;
        const point = this.point_on(ray, this.size_m[2] * 0.2);
        const hit = this.hits(ray)[0];
        const on_strip = hit !== undefined && (hit.object.name === 'tear_tab' || hit.object.name === 'tear_strip');
        const end = d / 2 - this.tear * d;
        if (on_strip || (point !== null && Math.abs(point.x - (w / 2 - TEAR_INSET)) < 0.04 && Math.abs(point.z - end) < 0.06)) {
            this.is_tearing = true;
            this.options.sound('tear');
        }
    }

    private pull_tear(point: THREE.Vector3 | null): void {
        if (!this.is_tearing || point === null) return;
        const [, d] = this.size_m;
        const along = (d / 2 - point.z) / d;
        if (along < this.tear || along > this.tear + 0.35) return;
        const before = this.tear;
        this.tear = Math.min(1, along > 0.97 ? 1 : along);
        const now = this.last_ms;
        if (this.tear - before > 0.01 && now - this.last_sound > 140) { this.options.sound('tear'); this.last_sound = now; }
        if (this.tear >= 1) { this.is_tearing = false; this.advance(); }
    }

    /** A hand on the cap, or on the tube just next to it (seen at a slant the short cap is easy to miss), grips that cap. */
    private grab_cap(ray: THREE.Ray): void {
        const hit = this.hits(ray)[0];
        const point = this.point_on(ray, 0);
        if (hit === undefined || point === null || this.parcel === null) return;
        const x = this.parcel.worldToLocal(hit.point.clone()).x;
        if (Math.abs(x) < this.size_m[0] / 2 - 0.08) return;
        this.cap_grip = { side: x > 0 ? 1 : -1, x: point.x };
    }

    private pull_cap(ray: THREE.Ray): void {
        const grip = this.cap_grip;
        if (grip === null || !this.is_pressed || this.cap_popped !== null) return;
        const point = this.point_on(ray, 0);
        if (point === null) return;
        this.cap = Math.max(this.cap, Math.min(1, (grip.side * (point.x - grip.x)) / 0.05));
        if (this.cap >= 1) { this.cap_popped = this.last_ms; this.options.sound('pop'); this.advance(); }
    }

    private advance(): void {
        this.step_index += 1;
        this.tool.use(this.tool_for(this.current));
        this.tool.turning = 0;
        this.place_resting_tool();
        if (this.current === 'reveal') this.reveal_start = this.last_ms;
        this.dirty = true;
    }

    /** The knife or screwdriver is put down on the bench beside the parcel once its work is done. */
    private place_resting_tool(): void {
        const [w, d, h] = this.size_m;
        const kind = this.tool_for(this.current);
        if (kind !== 'none') return;
        const used = this.plan.steps.some(step => this.tool_for(step) === 'knife') ? 'knife' : this.plan.steps.includes('screws') ? 'driver' : 'none';
        if (used === 'none' || this.step_index === 0) return;
        this.tool.use(used);
        this.tool.put_down(new THREE.Vector3(w / 2 + 0.07, -h / 2 + (used === 'knife' ? 0.0095 : 0.014), d * 0.25), 0.4);
    }

    /** Animates the parcel toward its state; true while anything moves. */
    public step(now = performance.now()): boolean {
        const dt = Math.min(250, now - this.last_ms); // slow frames still turn a screw in real time; a long idle gap does not
        this.last_ms = now;
        let moving = this.dirty;
        this.dirty = false;
        if (this.current === 'screws' && this.is_pressed && this.screw_at !== null) {
            const index = this.screw_at;
            this.screws[index] = Math.min(1, this.screws[index]! + dt / 650);
            this.tool.turning = -0.5;
            if (this.screws[index]! >= 1) {
                this.options.sound('screw');
                this.screw_at = null;
                this.tool.turning = 0;
                if (this.screws.every(done => done >= 1)) this.advance();
            }
            moving = true;
        } else this.tool.turning = 0;
        moving = this.apply(now) || moving;
        moving = this.tool.step(this.options.is_reduced_motion()) || moving;
        this.show_hint();
        moving = this.arrow.step(now, this.options.is_reduced_motion()) || moving;
        // A moment to look inside (the last flap swings for 0.52 s, then about a second open), then the room unpacks it.
        if (this.reveal_start !== null && !this.ready) {
            const wait = this.options.is_reduced_motion() ? 0 : 1600;
            if (now - this.reveal_start >= wait) this.ready = true;
            else moving = true;
        }
        return moving;
    }

    /** Progress of an animation started at `start` lasting `ms`, 1 at once with reduced motion. */
    private progress(start: number | undefined | null, ms: number, now: number): number {
        if (start === undefined || start === null) return 0;
        return this.options.is_reduced_motion() ? 1 : Math.min(1, Math.max(0, (now - start) / ms));
    }

    /** Puts every mesh where the state says; true while something is still moving. */
    private apply(now: number): boolean {
        const parcel = this.parcel;
        if (parcel === null) return false;
        const [w, d, h] = this.size_m;
        let moving = false;
        const find = (name: string): THREE.Object3D | undefined => parcel.getObjectByName(name);
        // The slit along the seam.
        const cut = this.cut;
        const flaps_moving = FLAPS.some(flap => this.flaps.has(flap));
        this.slit.visible = cut !== null && cut.hi > cut.lo && !flaps_moving;
        if (cut !== null) {
            this.slit.scale.x = Math.max(0.0001, (cut.hi - cut.lo) * w);
            this.slit.position.set(-w / 2 + ((cut.lo + cut.hi) / 2) * w, this.top + 0.0009, 0);
        }
        // Straps: the band springs off where it was cut, the loose ends fall away from the box.
        for (const [index, start] of this.straps_cut) {
            const t = this.progress(start, 500, now);
            if (t < 1) moving = true;
            const strap = find(`strap:${index}`);
            if (strap === undefined) continue;
            for (const part of ['top', 'seal']) { const node = find(`strap:${index}:${part}`); if (node) node.visible = false; }
            for (const [side, sign] of [['front', 1], ['back', -1]] as const) {
                const end = find(`strap:${index}:${side}`);
                if (end) end.rotation.x = sign * ease(t) * 1.52; // the loose end falls flat on the bench
            }
            for (const guard of strap.children) if (guard.name === `strap:${index}:guard`) { guard.position.y = -ease(t) * 0.02; guard.visible = t < 1; }
        }
        // Flaps: the long ones first (they are on top), the side ones a moment later; each swings out past upright.
        for (const name of FLAPS) {
            const start = this.flaps.get(name);
            const t = ease(this.progress(start, 520, now));
            if (start !== undefined && t < 1) moving = true;
            const pivot = find(name);
            if (pivot === undefined) continue;
            const angle = t * FLAP_OPEN_RAD;
            if (name === 'flap:front') pivot.rotation.x = angle;
            else if (name === 'flap:back') pivot.rotation.x = -angle;
            else if (name === 'flap:right') pivot.rotation.z = -angle;
            else pivot.rotation.z = angle;
        }
        // Tape tabs down the ends are slit once the seam is.
        if (is_cut_through(cut)) for (const side of ['left', 'right']) { const tab = find(`tape:tab:${side}`); if (tab) tab.scale.x = flaps_moving ? 0.5 : 0.96; }
        // A lid or a sleeve lifted off.
        const lift = ease(this.progress(this.lift_start, 900, now));
        if (this.lift_start !== null && lift < 1) moving = true;
        const lid = find(this.plan.kind === 'pallet' ? 'carton' : 'lid');
        if (lid !== undefined && this.lift_start !== null) {
            // Lifted clear, carried back and set down on the bench behind the parcel.
            const arc = Math.sin(Math.PI * lift);
            if (this.plan.kind === 'pallet') lid.position.set(0, -PALLET_H * lift + arc * (h * 0.2 + 0.15), -lift * (d + 0.15));
            else { lid.position.set(0, h / 2 - 0.006 - lift * (h - 0.012) + arc * 0.3, -lift * (d + 0.06)); lid.rotation.x = -arc * 0.3; }
        }
        // Screws come up turning.
        crate_screws(w, d).forEach((_, index) => {
            const screw = find(`screw:${index}`);
            const done = this.screws[index] ?? 0;
            if (screw === undefined) return;
            screw.position.y = 0.006 + done * 0.03;
            screw.rotation.y = -done * Math.PI * 10;
            screw.visible = done < 1;
        });
        // The tear strip comes away from its tab end.
        const strip = find('tear_strip');
        if (strip instanceof THREE.Mesh) {
            // What is left of the strip runs from the back edge to the torn end, still lying on the padded top.
            const position = strip.geometry.getAttribute('position') as THREE.BufferAttribute;
            const original = (strip.userData.original ??= Float32Array.from(position.array as Float32Array)) as Float32Array;
            const x = w / 2 - TEAR_INSET;
            for (let index = 0; index < position.count; index += 1) {
                const z0 = original[index * 3 + 2]!, y0 = original[index * 3 + 1]!;
                const z = -d / 2 + (z0 + d / 2) * Math.max(0.002, 1 - this.tear);
                position.setY(index, y0 - envelope_top(x, z0, w, d, h) + envelope_top(x, z, w, d, h));
                position.setZ(index, z);
            }
            position.needsUpdate = true;
            strip.visible = this.tear < 1;
            const tab = find('tear_tab');
            const z = d / 2 - this.tear * d;
            if (tab) tab.visible = this.tear < 1;
            if (tab) tab.position.set(w / 2 - TEAR_INSET, envelope_top(w / 2 - TEAR_INSET, z, w, d, h) + 0.004 + (this.tear > 0 ? 0.012 : 0), z + 0.012);
        }
        // The tube's cap: twisted and drawn out, then off.
        const side = this.cap_grip?.side ?? 1;
        const cap = find(side > 0 ? 'cap:right' : 'cap:left');
        if (cap !== undefined && (this.cap > 0 || this.cap_popped !== null)) {
            const popped = ease(this.progress(this.cap_popped, 450, now));
            if (this.cap_popped !== null && popped < 1) moving = true;
            // Off, it tips over and lies open end down on the bench beside the tube.
            cap.position.x = side * (w / 2 - 0.03 + this.cap * 0.03 + popped * 0.08);
            cap.position.y = -popped * (h / 2 - 0.005);
            cap.rotation.set(this.cap * 1.6, 0, side * popped * Math.PI / 2, 'ZYX');
        }
        return moving;
    }

    /** The green arrow at the next place to put the hand, hidden while the hand is busy. */
    private show_hint(): void {
        const [w, d, h] = this.size_m;
        const top = this.top;
        let at: THREE.Vector3 | null = null;
        let from = new THREE.Vector3(0, 1, 0);
        const step = this.current;
        if (this.is_pressed || this.ready) { this.arrow.show(null); return; }
        if (step === 'seam') {
            // At the end of the slit, pointing the way still to cut; before the first cut, at the right-hand end.
            const cut = this.cut;
            const forward = cut !== null && cut.hi < 1 ? 1 : -1;
            const x = cut === null ? w / 2 - 0.03 : forward > 0 ? -w / 2 + cut.hi * w : -w / 2 + cut.lo * w;
            at = new THREE.Vector3(x + forward * 0.03, top + 0.015, 0);
            from = new THREE.Vector3(-forward, 0.5, 0).normalize();
        } else if (step === 'straps') {
            const next = [0, 1].find(index => !this.straps_cut.has(index));
            if (next !== undefined) at = new THREE.Vector3(this.strap_x(next), top + 0.03, d * 0.15);
        } else if (step === 'flaps') {
            // Outer flaps first (the inner ones are under them), each at the edge you would get your fingers under.
            const next = FLAPS.find(flap => !this.flaps.has(flap));
            const spots: Record<FlapName, THREE.Vector3> = { 'flap:front': new THREE.Vector3(0, top + 0.03, d * 0.08), 'flap:back': new THREE.Vector3(0, top + 0.03, -d * 0.08), 'flap:left': new THREE.Vector3(-w * 0.25, top - 0.01, 0), 'flap:right': new THREE.Vector3(w * 0.25, top - 0.01, 0) };
            at = next === undefined ? null : spots[next].clone();
        } else if (step === 'lift') at = new THREE.Vector3(0, top + 0.05, 0);
        else if (step === 'tear') at = new THREE.Vector3(w / 2 - TEAR_INSET, envelope_top(w / 2 - TEAR_INSET, d / 2 - this.tear * d, w, d, h) + 0.03, d / 2 - this.tear * d + 0.02);
        else if (step === 'cap') { at = new THREE.Vector3(w / 2 + 0.03, 0, 0); from = new THREE.Vector3(-1, 0, 0); }
        else if (step === 'screws') {
            const spots = crate_screws(w, d);
            const next = this.screws.findIndex(done => done < 1);
            if (next >= 0) at = new THREE.Vector3(spots[next]![0], top + 0.035, spots[next]![1]);
        }
        this.arrow.show(at, from);
    }

    /** Frees what this made (the parcel's own meshes belong to the room). */
    public dispose(): void {
        this.parts.removeFromParent();
        this.arrow.dispose();
        this.slit.geometry.dispose();
        (this.slit.material as THREE.Material).dispose();
    }
}
