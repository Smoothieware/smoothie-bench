// External
import * as THREE from 'three';

// Ours
import type { Drive, Mechanism } from './models/kit';

/** Per-item working state of the moving parts of detailed models (keys, knobs, wheels, hinges, jaws). */
interface Follower { node: THREE.Object3D; drive: Drive; base: number }
interface Moving { node: THREE.Object3D; mech: Mechanism; base: number; value: number; target: number; rebound: boolean; followers: Follower[]; dir: number }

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
    }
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
            drive_followers(moving[moving.length - 1]!);
            write(node, mech, base + value);
        });
        if (moving.length > 0) this.live.set(item_id, moving); else this.live.delete(item_id);
    }

    /** Works the part under the ray, if any; true when a part was worked (the click is spent). */
    public click(item_id: string, group: THREE.Object3D | undefined, ray: THREE.Raycaster): boolean {
        const moving = this.live.get(item_id);
        if (group === undefined || moving === undefined) return false;
        const hit = ray.intersectObject(group, true)[0];
        const node = hit === undefined ? null : working_part(hit.object, group);
        const part = node === null ? undefined : moving.find(m => m.node === node);
        if (part === undefined) return false;
        this.actuate(item_id, part);
        return true;
    }

    /** Turns a spinning part by `clicks` detents (a mouse wheel or a drag), for handwheels and dials. */
    public turn(item_id: string, node_name: string, clicks: number): boolean {
        const part = this.live.get(item_id)?.find(m => m.node.name === node_name);
        if (part === undefined || part.mech.kind !== 'spin') return false;
        part.target += clicks * (part.mech.per_click_rad ?? Math.PI / 12);
        return true;
    }

    private actuate(item_id: string, part: Moving): void {
        const { mech } = part;
        if (mech.kind === 'press') { part.target = -mech.depth; part.rebound = true; }
        else if (mech.kind === 'spin') {
            const step = (mech.per_click_rad ?? Math.PI / 12) * 5;
            const at_end = part.followers.some(f => { const v = part.target * f.drive.per_rad; return (part.dir > 0 && v >= f.drive.max) || (part.dir < 0 && v <= f.drive.min); });
            if (at_end) part.dir = -part.dir;
            part.target += step * part.dir;
        }
        else if (mech.kind === 'detent') part.target += mech.step_rad * (Math.round((part.target - 0) / mech.step_rad) >= mech.steps ? -mech.steps : 1);
        else if (mech.kind === 'hinge') part.target = Math.abs(part.target - mech.open_rad) < Math.abs(part.target - mech.closed_rad) ? mech.closed_rad : mech.open_rad;
        else if (mech.kind === 'slide') part.target = Math.abs(part.target) > Math.abs(mech.travel) / 2 ? 0 : mech.travel;
        void item_id;
    }

    /** One frame of easing; true while anything still moves. */
    public step(meshes: ReadonlyMap<string, THREE.Object3D>, is_instant: boolean): boolean {
        let is_moving = false;
        for (const [item_id, parts] of this.live) {
            if (!meshes.has(item_id)) continue;
            for (const part of parts) {
                const left = part.target - part.value;
                if (Math.abs(left) > 1e-5) {
                    part.value = is_instant || Math.abs(left) < 1e-4 ? part.target : part.value + left * (part.mech.kind === 'press' ? 0.5 : 0.25);
                    write(part.node, part.mech, part.base + part.value);
                    drive_followers(part);
                    is_moving = true;
                } else if (part.rebound) { part.target = 0; part.rebound = false; is_moving = true; }
                let memory = this.saved.get(item_id);
                if (memory === undefined) this.saved.set(item_id, (memory = new Map()));
                if (part.mech.kind !== 'press') memory.set(part.node.name, part.value);
            }
        }
        return is_moving;
    }
}
