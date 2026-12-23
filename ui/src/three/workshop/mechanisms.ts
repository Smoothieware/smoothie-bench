// External
import * as THREE from 'three';

// Ours
import type { Drive, Mechanism } from './models/kit';
import { bench_sound } from '../../sound';

/** Per-item working state of the moving parts of detailed models (keys, knobs, wheels, hinges, jaws). */
interface Follower { node: THREE.Object3D; drive: Drive; base: number }
interface Travel { from: number; to: number; began: number; duration: number }
interface Moving { node: THREE.Object3D; mech: Mechanism; base: number; value: number; target: number; rebound: boolean; followers: Follower[]; dir: number; travel?: Travel }

const AXES = { x: 0, y: 1, z: 2 } as const;

function read(node: THREE.Object3D, mech: Mechanism): number {
    const a = AXES[mech.axis];
    return mech.kind === 'press' || mech.kind === 'slide' ? node.position.getComponent(a) : [node.rotation.x, node.rotation.y, node.rotation.z][a]!;
}

function write(node: THREE.Object3D, mech: Mechanism, value: number): void {
    const a = AXES[mech.axis];
    if (mech.kind === 'press' || mech.kind === 'slide') node.position.setComponent(a, value);
    else if (mech.axis === 'x') node.rotation.x = value; else if (mech.axis === 'y') node.rotation.y = value; else node.rotation.z = value;
}

function drive_followers(part: Moving): void {
    for (const f of part.followers) {
        const v = Math.min(f.drive.max, Math.max(f.drive.min, part.value * f.drive.per_rad));
        f.node.position.setComponent(AXES[f.drive.axis], f.base + v);
        const indicate = f.node.userData['indicate'] as ((travel: number) => void) | undefined;
        indicate?.(v);
    }
}

/** Intersect the shaft ranges allowed by every follower, including left-hand threads. */
function bounded_turn(part: Moving, target: number): number {
    for (const { drive } of part.followers) {
        const a = drive.min / drive.per_rad;
        const b = drive.max / drive.per_rad;
        target = Math.max(Math.min(a, b), Math.min(Math.max(a, b), target));
    }
    return target;
}

/** The working part a click landed on, found by walking up from the mesh hit. */
export function working_part(hit: THREE.Object3D, root: THREE.Object3D): THREE.Object3D | null {
    let node: THREE.Object3D | null = hit;
    while (node !== null && node !== root) {
        if (node.userData['mech'] !== undefined) return node;
        node = node.parent;
    }
    return null;
}

/** Remembers each item's mechanism values across room rebuilds and eases the parts towards their targets. */
export class Mechanisms {
    /** item id -> node name -> remembered value. */
    private readonly saved = new Map<string, Map<string, number>>();
    private readonly live = new Map<string, Moving[]>();

    /** Puts a freshly built group's moving parts in their remembered (or initial) positions. */
    public pose(item_id: string, group: THREE.Object3D): void {
        const moving: Moving[] = [];
        const memory = this.saved.get(item_id);
        group.traverse(node => {
            const mech = node.userData['mech'] as Mechanism | undefined;
            if (mech === undefined) return;
            const base = read(node, mech);
            const initial = mech.kind === 'hinge' ? (mech.is_open === true ? mech.open_rad : mech.closed_rad) : mech.kind === 'slide' && mech.is_open === true ? mech.travel : 0;
            const value = memory?.get(node.name) ?? initial;
            const followers = (mech.kind === 'spin' ? mech.drives ?? [] : []).flatMap(drive => { const f = group.getObjectByName(drive.node); return f === undefined ? [] : [{ node: f, drive, base: f.position.getComponent(AXES[drive.axis]) }]; });
            moving.push({ node, mech, base, value, target: value, rebound: false, followers, dir: 1 });

        });
        // Capture every rest pose before moving anything. A driven slide shares
        // its shaft's state, even when the player grabs the slide directly.
        for (const part of moving) {
            write(part.node, part.mech, part.base + part.value);
        }
        for (const part of moving) drive_followers(part);
        if (moving.length > 0) this.live.set(item_id, moving); else this.live.delete(item_id);
    }

    /** Works the part under the ray, if any; true when a part was worked (the click is spent). */
    public click(item_id: string, group: THREE.Object3D | undefined, ray: THREE.Raycaster): boolean {
        const moving = this.live.get(item_id);
        if (group === undefined || moving === undefined) return false;
        const hit = ray.intersectObject(group, true).find(hit => hit.object instanceof THREE.Mesh);
        const node = hit === undefined ? null : working_part(hit.object, group);
        const part = node === null ? undefined : moving.find(m => m.node === node);
        if (part === undefined) return false;
        this.actuate(moving, part);
        return true;
    }

    /** Turns a spinning part by `clicks` detents (a mouse wheel or a drag), for handwheels and dials. */
    public turn(item_id: string, node_name: string, clicks: number): boolean {
        const part = this.live.get(item_id)?.find(m => m.node.name === node_name);
        if (part === undefined || part.mech.kind !== 'spin') return false;
        part.target = bounded_turn(part, part.target + clicks * (part.mech.per_click_rad ?? Math.PI / 12));
        return true;
    }

    /** Operate a named control without requiring a pointer. */
    public activate(item_id: string, name: string, reverse = false): boolean {
        const moving = this.live.get(item_id);
        const part = moving?.find(candidate => candidate.node.name === name);
        if (!moving || !part) return false;
        this.actuate(moving, part, reverse);
        return true;
    }

    /** Apply a single gesture to the mechanism that owns the movement. */
    private actuate(moving: Moving[], part: Moving, reverse = false): void {
        const { mech } = part;
        if (mech.kind === 'press') {
            if (!part.rebound) bench_sound.play('key_contact');
            part.target = -mech.depth;
            part.rebound = true;
            if (mech.toggle_slide) {
                const latch = moving.find(other => other.node.name === mech.toggle_slide);
                if (latch?.mech.kind === 'slide') this.actuate(moving,latch);
            }
        }
        else if (mech.kind === 'spin') {
            const step = (mech.per_click_rad ?? Math.PI / 12) * 5;
            if (reverse) {
                part.target = bounded_turn(part, part.target - step * part.dir);
                return;
            }
            const next = bounded_turn(part, part.target + step * part.dir);
            if (next === part.target) part.dir *= -1;
            part.target = bounded_turn(part, part.target + step * part.dir);
        }
        else if (mech.kind === 'detent') {
            const count = mech.steps + 1;
            const index = Math.round(part.target / mech.step_rad);
            part.target = ((index + (reverse ? count - 1 : 1)) % count) * mech.step_rad;
        }
        else if (mech.kind === 'hinge') {
            // A pair of crossed levers shares one opening, with opposite signed angles.
            const opening = mech.release_only || Math.abs(part.target - mech.closed_rad) < Math.abs(part.target - mech.open_rad);
            for (const other of moving) {
                const hinge = other.mech;
                if (hinge.kind !== 'hinge') continue;
                if (other !== part && (!mech.linkage || hinge.linkage !== mech.linkage)) continue;
                other.target = opening ? hinge.open_rad : hinge.closed_rad;
            }
        }
        else if (mech.kind === 'slide') {
            for (const shaft of moving) {
                const link = shaft.followers.find(f => f.node === part.node && f.drive.axis === mech.axis);
                if (!link) continue;
                const end = mech.travel / link.drive.per_rad;
                shaft.target = bounded_turn(shaft, Math.abs(shaft.target) > Math.abs(end) / 2 ? 0 : end);
                return;
            }
            part.target = Math.abs(part.target) > Math.abs(mech.travel) / 2 ? 0 : mech.travel;
        }
    }

    /** One frame of easing; true while anything still moves. */
    public step(meshes: ReadonlyMap<string, THREE.Object3D>, is_instant: boolean): boolean {
        let is_moving = false;
        const now = performance.now();
        for (const [item_id, parts] of this.live) {
            if (!meshes.has(item_id)) {
                this.live.delete(item_id);
                continue;
            }
            for (const part of parts) {
                const left = part.target - part.value;
                if (left !== 0) {
                    if (part.mech.kind === 'hinge' || part.mech.kind === 'slide') {
                        this.travel(part, now, is_instant);
                    } else {
                        part.value = is_instant || Math.abs(left) < 1e-4 ? part.target : part.value + left * (part.mech.kind === 'press' ? 0.5 : 0.25);
                    }
                    write(part.node, part.mech, part.base + part.value);
                    drive_followers(part);
                    is_moving = true;
                } else if (part.rebound) { part.target = 0; part.rebound = false; is_moving = true; }
                if (left === 0 || part.mech.kind === 'press') continue;
                let memory = this.saved.get(item_id);
                if (memory === undefined) this.saved.set(item_id, (memory = new Map()));
                memory.set(part.node.name, part.target);
            }
        }
        return is_moving;
    }

    private travel(part: Moving, now: number, instant: boolean): void {
        const { mech, target } = part;
        if (mech.kind !== 'hinge' && mech.kind !== 'slide') return;
        if (part.travel?.to !== target) {
            const range = mech.kind === 'hinge' ? mech.open_rad - mech.closed_rad : mech.travel;
            const duration = (mech.kind === 'hinge' ? 320 : 220) * Math.abs((target - part.value) / (range || 1));
            part.travel = { from: part.value, to: target, began: now, duration };
        }
        const { from, began, duration } = part.travel;
        const t = instant || duration === 0 ? 1 : Math.min(1, (now - began) / duration);
        part.value = t === 1 ? target : from + (target - from) * (t * t * (3 - 2 * t));
        if (t !== 1) return;
        delete part.travel;
        if (mech.kind === 'hinge' && target === mech.closed_rad && !document.hidden) bench_sound.play('door_latch');
    }
}
