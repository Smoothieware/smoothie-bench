// External
import * as THREE from 'three';

// Ours
import type { UnboxPlan } from '../../workshop/unbox_plan';
import { dispose_visual } from './item_visual';

/** The blade has to start near the front end and cannot jump along the tape. */
export function cut_progress(done: number, along: number, across: number, width: number): number {
    if (Math.abs(across) > width * 0.25 || along > done + 0.3) return done;
    return Math.min(1, Math.max(done, along));
}

const cursor_of = (path: string, x: number, y: number): string =>
    `url("data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32' viewBox='0 0 24 24' fill='none' stroke='white' stroke-width='2' stroke-linecap='round'>${path}</svg>") ${x} ${y}, crosshair`;
const CUTTER = cursor_of("<circle cx='6' cy='7' r='3'/><circle cx='6' cy='17' r='3'/><path d='M8.6 8.6 21 18M8.6 15.4 21 6'/>", 26, 16);
const DRIVER = cursor_of("<path d='M3 3l7 7M9 11l2-2 9 9-2 2z'/>", 4, 4);

/**
 * The tape, screws, straps or cap on a parcel, worked with the pointer on the box itself. The meshes are children of
 * the parcel's group; `attach` puts them back after the room was rebuilt, keeping what is already done.
 */
export class ParcelOpening {
    private readonly parts = new THREE.Group();
    private done = 0;
    private readonly removed = new Set<number>();
    private is_cutting = false;

    public constructor(public readonly item_id: string, private readonly plan: UnboxPlan, private readonly size_m: readonly [number, number, number], private readonly on_part: (sound: 'tape' | 'screw') => void) {}

    /** The pointer's shape while over the room. */
    public get cursor(): string { return this.plan.kind === 'screws' || this.plan.kind === 'cap' ? DRIVER : CUTTER; }

    private get is_strip(): boolean { return this.plan.kind === 'tape' || this.plan.kind === 'tear'; }

    public attach(parcel: THREE.Object3D): void { this.rebuild(); parcel.add(this.parts); }

    private rebuild(): void {
        for (const child of [...this.parts.children]) { this.parts.remove(child); dispose_visual(child as THREE.Group); }
        const [w, d, h] = this.size_m;
        const mesh = (geometry: THREE.BufferGeometry, color: number, x: number, y: number, z: number): THREE.Mesh => {
            const made = new THREE.Mesh(geometry, new THREE.MeshBasicMaterial({ color }));
            made.position.set(x, y, z);
            this.parts.add(made);
            return made;
        };
        if (this.is_strip) {
            mesh(new THREE.BoxGeometry(w * 0.14, 0.003, d), 0xd9b36c, 0, h / 2 + 0.006, 0);
            if (this.done > 0) mesh(new THREE.BoxGeometry(w * 0.03, 0.004, d * this.done), 0x241a0e, 0, h / 2 + 0.008, (d * (1 - this.done)) / 2);
            // The hint: an arrow at the end of the cut, pointing the way to slide.
            const arrow = mesh(new THREE.ConeGeometry(Math.min(w, d) * 0.07, Math.min(w, d) * 0.18, 3), 0x3ddc97, 0, h / 2 + 0.03, d / 2 - d * this.done);
            arrow.rotation.x = -Math.PI / 2;
            return;
        }
        for (let index = 0; index < this.plan.count; index += 1) {
            if (this.removed.has(index)) continue;
            const size = Math.min(w, d) * 0.07;
            let part: THREE.Mesh;
            if (this.plan.kind === 'straps') part = mesh(new THREE.BoxGeometry(w * 1.02, 0.008, d * 0.08), 0x2f6fd0, 0, h / 2 + 0.008, (index === 0 ? 1 : -1) * d * 0.25);
            else if (this.plan.kind === 'cap') part = mesh(new THREE.CylinderGeometry(h * 0.55, h * 0.55, w * 0.06, 16).rotateZ(Math.PI / 2), 0xd0452f, w / 2, 0, 0);
            else part = mesh(new THREE.CylinderGeometry(size, size, 0.012, 6), 0xc9ced6, (index % 2 === 0 ? -1 : 1) * w * 0.38, h / 2 + 0.008, (index < 2 ? 1 : -1) * d * 0.38);
            part.name = `part:${index}`;
        }
    }

    private finished(): boolean { return this.is_strip ? this.done >= 0.95 : this.removed.size >= this.plan.count; }

    /** Pointer pressed; true when the parcel is now open. */
    public down(ray: THREE.Ray): boolean { this.is_cutting = true; if (this.is_strip) this.on_part('tape'); return this.move(ray); }

    /** Pointer moved with the tool; true when the parcel is now open. */
    public move(ray: THREE.Ray): boolean {
        const parcel = this.parts.parent;
        if (!this.is_cutting || parcel === null) return false;
        parcel.updateWorldMatrix(true, true);
        if (this.is_strip) this.cut(ray, parcel);
        else this.remove_hit(ray);
        return this.finished();
    }

    public up(): void { this.is_cutting = false; }

    private cut(ray: THREE.Ray, parcel: THREE.Object3D): void {
        const [w, d, h] = this.size_m;
        const top = parcel.localToWorld(new THREE.Vector3(0, h / 2, 0)).y;
        const point = ray.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 1, 0), -top), new THREE.Vector3());
        if (point === null) return;
        const local = parcel.worldToLocal(point);
        const next = cut_progress(this.done, (d / 2 - local.z) / d, local.x, w);
        if (next === this.done) return;
        this.done = next;
        this.rebuild();
    }

    private remove_hit(ray: THREE.Ray): void {
        const hit = new THREE.Raycaster(ray.origin, ray.direction).intersectObjects(this.parts.children, false)[0];
        if (hit === undefined || !hit.object.name.startsWith('part:')) return;
        this.removed.add(Number(hit.object.name.slice('part:'.length)));
        this.on_part('screw');
        this.rebuild();
    }
}
