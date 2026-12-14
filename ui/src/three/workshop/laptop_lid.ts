// External
import * as THREE from 'three';

// Ours
import { bench_sound } from '../../sound';

/** The mesh name of an enclosure's lid: a click lifts or shuts it. */
export const HOOD = 'hood';
export const HOOD_WORDS = 'Lid: click to lift or shut it (no door interlock is simulated)';

/** Machines sold with an enclosure and a lid. */
export function has_hood(catalogue_id: string): boolean { return catalogue_id.startsWith('laser'); }

/** The see-through lid of an enclosed machine, hinged along its back top edge, built open. */
export function build_hood(size_mm: readonly [number, number, number]): THREE.Group {
    const [w, d, h] = [size_mm[0] / 1000, size_mm[1] / 1000, size_mm[2] / 1000];
    const lid = new THREE.Group();
    lid.name = 'lid';
    lid.position.set(0, h / 2, -d / 2);
    const pane = new THREE.Mesh(new THREE.BoxGeometry(w * 0.94, d * 0.94, 0.008), new THREE.MeshStandardMaterial({ color: 0x8a3b2a, transparent: true, opacity: 0.35, roughness: 0.2 }));
    pane.position.y = d / 2;
    pane.name = HOOD;
    lid.add(pane);
    return lid;
}

/** Lid rotation about its hinge when shut. */
export const CLOSED_LID_RAD = Math.PI / 2;

/** Only real laptops fold; other screens of the same visual shape are always on. */
export function has_lid(catalogue_id: string): boolean { return catalogue_id.startsWith('laptop'); }

/** Moves a lid towards open or shut; true while it is still moving. */
export function step_lid(group: THREE.Object3D, is_open: boolean, is_instant: boolean): boolean {
    const lid = group.getObjectByName('lid');
    if (lid === undefined) return false;
    const target = is_open ? 0 : CLOSED_LID_RAD;
    const left = target - lid.rotation.x;
    if (left === 0) return false;
    lid.rotation.x = is_instant || Math.abs(left) < 0.01 ? target : lid.rotation.x + left * 0.18;
    return true;
}

/** Which laptops are open; the room is rebuilt often, so the state lives here and not in the meshes. */
export class Lids {
    private readonly open = new Set<string>();
    /** Items that fold; a standing screen has a lid-shaped part too and must stay up. */
    private readonly folding = new Set<string>();

    public is_open(item_id: string): boolean { return this.open.has(item_id); }

    public set(item_id: string, is_open: boolean): void { if (is_open) this.open.add(item_id); else this.open.delete(item_id); }

    /** True when the click was on an enclosure's lid, which then lifts or shuts. */
    public click(item_id: string, mesh_name: string | null): boolean {
        if (mesh_name !== HOOD) return false;
        this.set(item_id, !this.is_open(item_id));
        bench_sound.play(this.is_open(item_id) ? 'laptop_open' : 'laptop_close');
        return true;
    }

    /** Puts a freshly built laptop in its remembered position. */
    public pose(item_id: string, catalogue_id: string, group: THREE.Object3D): void {
        const lid = has_lid(catalogue_id) || has_hood(catalogue_id) ? group.getObjectByName('lid') : undefined;
        if (lid !== undefined) this.folding.add(item_id);
        if (lid !== undefined) lid.rotation.x = this.is_open(item_id) ? 0 : CLOSED_LID_RAD;
    }

    /** One frame of every moving lid; true while any still moves. */
    public step(meshes: ReadonlyMap<string, THREE.Object3D>, is_instant: boolean): boolean {
        let is_moving = false;
        for (const item_id of this.folding) {
            const group = meshes.get(item_id);
            if (group !== undefined) is_moving = step_lid(group, this.is_open(item_id), is_instant) || is_moving;
        }
        return is_moving;
    }
}
