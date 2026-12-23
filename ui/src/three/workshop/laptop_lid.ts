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

const TRAVEL_MS = 260;

interface LidTravel {
    from: number;
    to: number;
    started_at: number;
    duration: number;
}

/** Which laptops are open, and the displayed hinge pose across scene rebuilds. */
export class Lids {
    private readonly open = new Set<string>();
    private readonly angles = new Map<string, number>();
    private readonly travel = new Map<string, LidTravel>();
    private readonly pending = new Set<string>();
    private readonly quiet_after = new Map<string, number>();

    public constructor(private readonly contact = (opened: boolean): void => {
        bench_sound.play(opened ? 'laptop_open' : 'laptop_close');
    }) {}

    /** Target state used by the click handler and the existing stacking rules. */
    public is_open(item_id: string): boolean { return this.open.has(item_id); }

    /** Screen input is available only at the open stop. */
    public can_use(item_id: string): boolean { return this.is_open(item_id) && this.angles.get(item_id) === 0; }

    /** Change direction from the last displayed position, preserving the authored hinge. */
    public set(item_id: string, is_open: boolean): void {
        if (this.is_open(item_id) === is_open) return;
        if (is_open) this.open.add(item_id); else this.open.delete(item_id);
        this.travel.delete(item_id);
        this.pending.add(item_id);
        this.quiet_after.set(item_id, performance.now() + 700);
    }

    /** True when the click was on an enclosure's lid, which then lifts or shuts. */
    public click(item_id: string, mesh_name: string | null): boolean {
        if (mesh_name !== HOOD) return false;
        this.set(item_id, !this.is_open(item_id));
        return true;
    }

    /** Puts a rebuilt lid at the last displayed angle. */
    public pose(item_id: string, catalogue_id: string, group: THREE.Object3D): void {
        const lid = has_lid(catalogue_id) || has_hood(catalogue_id) ? group.getObjectByName('lid') : undefined;
        if (lid === undefined) return;
        const angle = this.angles.get(item_id) ?? (this.is_open(item_id) ? 0 : CLOSED_LID_RAD);
        this.angles.set(item_id, angle);
        lid.rotation.x = angle;
    }

    /** Apply one frame of travel and consume the endpoint contact exactly once. */
    public step(meshes: ReadonlyMap<string, THREE.Object3D>, is_instant: boolean, now_ms = performance.now()): boolean {
        let changed = false;
        for (const [id, from] of this.angles) {
            const lid = meshes.get(id)?.getObjectByName('lid');
            if (lid === undefined) {
                this.angles.delete(id);
                this.pending.delete(id);
                this.travel.delete(id);
                this.quiet_after.delete(id);
                this.open.delete(id);
                continue;
            }
            const to = this.is_open(id) ? 0 : CLOSED_LID_RAD;
            if (from === to) {
                this.pending.delete(id);
                this.quiet_after.delete(id);
                continue;
            }
            let motion = this.travel.get(id);
            if (!motion) {
                motion = { from, to, started_at: now_ms, duration: TRAVEL_MS * Math.abs(from - to) / CLOSED_LID_RAD };
                this.travel.set(id, motion);
            }
            const fraction = is_instant ? 1 : Math.min(1, Math.max(0, (now_ms - motion.started_at) / motion.duration));
            const angle = fraction === 1 ? to : motion.from + (motion.to - motion.from) * fraction ** 2 * (3 - 2 * fraction);
            lid.rotation.x = angle;
            this.angles.set(id, angle);
            changed = true;
            if (fraction < 1) continue;
            this.travel.delete(id);
            const deadline = this.quiet_after.get(id) ?? -Infinity;
            this.quiet_after.delete(id);
            if (this.pending.delete(id) && now_ms < deadline && !globalThis.document?.hidden) this.contact(to === 0);
        }
        return changed;
    }
}
