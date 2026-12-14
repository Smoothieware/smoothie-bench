// External
import * as THREE from 'three';

// Ours
import type { Item, ShopEntry } from '@shared-types/generated';
import { WORKSHOP_TUNING } from '../../workshop/tuning';
import { part_of } from './part_role';
import type { ItemPart } from './part_role';
import { build_tray, tray_row } from './machine_view';
import { bed_top_m, clamp_to_bed, is_over_bed, offset_of, point_of } from './work_area';
import type { BedPlace, Offset } from './work_area';

const MM = 0.001;

/** Everything that happens on the beds of the machines in the room: where things stand, what a click hits, the tray. */
export class WorkBeds {
    private glowing: THREE.MeshStandardMaterial | null = null;

    public constructor(
        private readonly meshes: ReadonlyMap<string, THREE.Group>,
        private readonly entry_of: (item_id: string) => ShopEntry | undefined,
        private readonly item_of: (item_id: string) => Item | undefined,
    ) {}

    private size_of(item_id: string): readonly [number, number, number] | undefined {
        return this.item_of(item_id)?.size_mm ?? this.entry_of(item_id)?.size_mm;
    }

    private bed_of(host: THREE.Group): BedPlace | undefined { return host.userData.bed as BedPlace | undefined; }

    private bed_height(host: THREE.Group, entry: ShopEntry): number {
        return host.position.y + (this.bed_of(host)?.top_m ?? bed_top_m(entry.size_mm) - (entry.size_mm[2] / 2) * MM);
    }

    /** Where the bed's centre is in the room. */
    private bed_centre(host: THREE.Group): { x: number; z: number } {
        const centre = this.bed_of(host)?.centre;
        return centre === undefined ? host.position : point_of(centre, host.position, host.rotation.y);
    }

    /** Where the pointer crosses the bed of a machine, from the bed's centre; null when it never does. */
    private point_on(machine_id: string, ray: THREE.Ray): Offset | null {
        const host = this.meshes.get(machine_id);
        const entry = this.entry_of(machine_id);
        if (host === undefined || entry === undefined) return null;
        const point = ray.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 1, 0), -this.bed_height(host, entry)), new THREE.Vector3());
        return point === null ? null : offset_of(point, this.bed_centre(host), host.rotation.y);
    }

    /** Whether the pointer is over the machine's footprint at bed height. */
    public is_over_machine(machine_id: string, ray: THREE.Ray): boolean {
        const entry = this.entry_of(machine_id);
        const at = this.point_on(machine_id, ray);
        const centre = this.bed_of(this.meshes.get(machine_id) ?? new THREE.Group())?.centre ?? { x_mm: 0, y_mm: 0 };
        return entry !== undefined && at !== null && Math.abs(at.x_mm + centre.x_mm) <= entry.size_mm[0] / 2 && Math.abs(at.y_mm + centre.y_mm) <= entry.size_mm[1] / 2;
    }

    /** Frame or core: which part of an item the pointer is on. */
    public part_at(item_id: string, mesh: string | null, ray: THREE.Ray, is_model = false): ItemPart {
        const entry = this.entry_of(item_id);
        if (entry === undefined) return 'frame';
        const at = entry.kind === 'machine' ? this.point_on(item_id, ray) : null;
        const host = this.meshes.get(item_id);
        return part_of(entry.visual.shape, mesh, at !== null && is_over_bed(at, entry.size_mm, host === undefined ? undefined : this.bed_of(host)?.half), is_model);
    }

    /** Where a dragged thing would stand on a bed, kept on the bed. */
    public place(machine_id: string, item_id: string, ray: THREE.Ray): Offset | null {
        const host = this.entry_of(machine_id);
        const mesh = this.meshes.get(machine_id);
        const size = this.size_of(item_id);
        const at = this.point_on(machine_id, ray);
        return host === undefined || size === undefined || at === null ? null : clamp_to_bed(at, host.size_mm, size, mesh === undefined ? undefined : this.bed_of(mesh)?.half);
    }

    /** Moves a held blank or clamp along the bed under the pointer; the bed point under it, else null. */
    public follow(machine_id: string, item_id: string, group: THREE.Group, ray: THREE.Ray): THREE.Vector3 | null {
        const kind = this.item_of(item_id)?.kind;
        const host = this.meshes.get(machine_id);
        const entry = this.entry_of(machine_id);
        const size = this.size_of(item_id);
        const place = this.place(machine_id, item_id, ray);
        if ((kind !== 'stock' && kind !== 'workholding') || host === undefined || entry === undefined || size === undefined || place === null) return null;
        const bed = this.bed_height(host, entry);
        const at = point_of(place, this.bed_centre(host), host.rotation.y);
        group.position.set(at.x, bed + (size[2] / 2) * MM + WORKSHOP_TUNING.pick_lift_m, at.z);
        return new THREE.Vector3(at.x, bed, at.z);
    }

    /** A thing on a work area stands where it was put: its mount plus the player's offset, turned with the machine. */
    public stand_on_bed(group: THREE.Group, item: Item): void {
        const location = item.location;
        if (typeof location === 'string' || !('on_machine' in location)) return;
        const { machine, mount } = location.on_machine;
        const host = this.meshes.get(machine);
        const entry = this.entry_of(machine);
        if (host === undefined || entry === undefined || typeof mount !== 'object' || !('work_area' in mount)) return;
        const placed = item.state.table_placement;
        const offset = { x_mm: mount.work_area.x_mm - entry.size_mm[0] / 2 + (placed?.shift_x_mm ?? 0), y_mm: mount.work_area.y_mm - entry.size_mm[1] / 2 + (placed?.shift_y_mm ?? 0) };
        // On a drawn model the thing stands on the bed itself.
        const at = point_of(offset, this.bed_centre(host), host.rotation.y);
        const size = this.size_of(item.item_id);
        const bed = this.bed_of(host);
        const height = bed === undefined || size === undefined ? group.position.y : host.position.y + bed.top_m + (size[2] / 2) * MM;
        group.position.set(at.x, height, at.z);
        group.rotation.y = host.rotation.y + ((placed?.turn_deg ?? 0) * Math.PI) / 180;
    }

    /** Lays the loose blanks and workholding on a mat in front of the machine in view. */
    public lay_tray(room: THREE.Group, machine_id: string, loose: readonly Item[]): void {
        const host = this.meshes.get(machine_id);
        const entry = this.entry_of(machine_id);
        if (host === undefined || entry === undefined) return;
        const sizes = loose.map(item => (this.size_of(item.item_id) ?? [0, 0, 0]).map(v => v * MM) as [number, number, number]);
        const along = tray_row(sizes.map(size => size[0]));
        const depth = Math.max(0.12, ...sizes.map(size => size[1] + 0.04));
        const width = Math.max(entry.size_mm[0] * MM, ...along.map((x, index) => 2 * Math.abs(x) + (sizes[index]?.[0] ?? 0) + 0.04));
        const mat = build_tray(width, depth);
        const z = host.position.z + (entry.size_mm[1] / 2) * MM + depth / 2 + 0.03;
        mat.position.set(host.position.x, host.position.y - (entry.size_mm[2] / 2) * MM, z);
        room.add(mat);
        loose.forEach((item, index) => {
            const group = this.meshes.get(item.item_id);
            group?.position.set(host.position.x + (along[index] ?? 0), mat.position.y + (sizes[index]?.[2] ?? 0) / 2 + 0.006, z);
            group?.rotation.set(0, 0, 0);
        });
    }

    /** Lights up the part that a click would go into. */
    public glow(item_id: string | null): void {
        const group = item_id === null ? undefined : this.meshes.get(item_id);
        const part = group?.getObjectByName('bed') ?? group?.getObjectByName('display');
        const material = part instanceof THREE.Mesh ? (part.material as THREE.MeshStandardMaterial) : null;
        if (material === this.glowing) return;
        this.glowing?.emissive.setHex(0x000000);
        this.glowing = material;
        material?.emissive.setHex(0x1d4a34);
    }
}
