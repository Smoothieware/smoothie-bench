// External
import * as THREE from 'three';

// Ours
import type { Item, ShopEntry } from '@shared-types/generated';
import type { PendantTray } from './pendant_tray';
import { alignment } from '../../workshop/placement_guides';
import type { Guides } from '../../workshop/placement_guides';
import { part_of } from './part_role';
import type { ItemPart } from './part_role';
import { build_tray, tray_row } from './machine_view';
import { bed_half_mm, bed_top_m, clamp_to_bed, footprint, offset_of, point_of } from './work_area';
import type { BedGrip, BedPlace, Offset } from './work_area';

const MM = 0.001;
/** How far above or below the bed's height a surface still counts as the work surface, metres. */
const BED_REACH_M = 0.012;

/** The work surface of a machine as a flat rectangle in the room. */
export interface BedQuad { x: number; z: number; y: number; half_x_m: number; half_z_m: number; turn: number }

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
    private point_on(machine_id: string, ray: THREE.Ray, height = 0): Offset | null {
        const host = this.meshes.get(machine_id);
        const entry = this.entry_of(machine_id);
        if (host === undefined || entry === undefined) return null;
        const point = ray.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 1, 0), -this.bed_height(host, entry) - height), new THREE.Vector3());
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
    public part_at(item_id: string, mesh: string | null, point: THREE.Vector3 | undefined, is_core = false): ItemPart {
        const entry = this.entry_of(item_id);
        if (entry === undefined) return 'frame';
        return part_of(entry.visual.shape, mesh, entry.kind === 'machine' && point !== undefined && this.on_bed_surface(item_id, point), is_core);
    }

    /** Whether a point lies on the work surface: inside the bed's footprint and at its height. */
    public on_bed_surface(machine_id: string, point: THREE.Vector3): boolean {
        const quad = this.bed_quad(machine_id);
        if (quad === null) return false;
        const host = this.meshes.get(machine_id);
        if (host === undefined || Math.abs(point.y - quad.y) > BED_REACH_M) return false;
        const at = offset_of(point, quad, quad.turn);
        return Math.abs(at.x_mm) <= quad.half_x_m / MM && Math.abs(at.y_mm) <= quad.half_z_m / MM;
    }

    /** The work surface as a flat rectangle in the room: centre, height, half sizes and turn; null when the machine has none. */
    public bed_quad(machine_id: string): BedQuad | null {
        const host = this.meshes.get(machine_id);
        const entry = this.entry_of(machine_id);
        if (host === undefined || entry === undefined || entry.kind !== 'machine') return null;
        const half = this.bed_of(host)?.half ?? bed_half_mm(entry.size_mm);
        const centre = this.bed_centre(host);
        return { x: centre.x, z: centre.z, y: this.bed_height(host, entry), half_x_m: half.x_mm * MM, half_z_m: half.y_mm * MM, turn: host.rotation.y };
    }

    /** A single receiver-local placement drives both the shadow and the command. */
    public follow_pointer(options: {
        machine_id: string; item_id: string; group: THREE.Group; ray: THREE.Ray; grip: BedGrip; fine: boolean;
        local: THREE.Vector3; height: number; lift: number; camera: THREE.Camera; canvas: HTMLCanvasElement;
        previous: Guides; bypass: boolean;
    }): { at: THREE.Vector3; place: Offset; guides: Guides } | null {
        const { machine_id, item_id, group, ray, grip, fine } = options;
        const kind = this.item_of(item_id)?.kind;
        const host = this.meshes.get(machine_id);
        const entry = this.entry_of(machine_id);
        const size = this.size_of(item_id);
        const pointer = this.point_on(machine_id, ray, options.height);
        const stands = kind === 'stock' || kind === 'workholding' || this.entry_of(item_id)?.tags.includes('tool_setter') === true;
        if (!stands || !host || !entry || !size || !pointer) return null;
        const hand = grip.move(machine_id, pointer, fine);
        const turn = group.rotation.y - host.rotation.y;
        const delta = offset_of(options.local, { x: 0, z: 0 }, -turn);
        const dimensions = footprint(size, turn);
        const half = this.bed_of(host)?.half ?? bed_half_mm(entry.size_mm);
        const bed = this.bed_height(host, entry);
        const desired = { x: hand.x_mm + delta.x_mm + half.x_mm, y: hand.y_mm + delta.y_mm + half.y_mm,
            hw: dimensions[0] / 2, hd: dimensions[1] / 2 };
        if (desired.hw > half.x_mm || desired.hd > half.y_mm) return null;
        const projected = (x_mm: number, y_mm: number): THREE.Vector3 => {
            const p = point_of({ x_mm, y_mm }, this.bed_centre(host), host.rotation.y);
            return new THREE.Vector3(p.x, bed, p.z).project(options.camera);
        };
        const px = desired.x - half.x_mm, py = desired.y - half.y_mm;
        const origin = projected(px, py);
        const pixels = (point: THREE.Vector3): number => Math.hypot((point.x - origin.x) * options.canvas.clientWidth,
            (point.y - origin.y) * options.canvas.clientHeight) / 2;
        const guides = alignment({ desired, bed: true, neighbours: [], previous: options.previous, bypass: options.bypass,
            scale: { x: pixels(projected(px + 1, py)), y: pixels(projected(px, py + 1)) }, size: { x: 2 * half.x_mm, y: 2 * half.y_mm } });
        const centre = { x_mm: (guides.x?.value ?? desired.x) - half.x_mm, y_mm: (guides.y?.value ?? desired.y) - half.y_mm };
        const place = clamp_to_bed(centre, entry.size_mm, dimensions, half);
        const at = point_of(place, this.bed_centre(host), host.rotation.y);
        group.position.set(at.x, bed + (size[2] / 2) * MM + options.lift, at.z);
        return { at: new THREE.Vector3(at.x, bed, at.z), place, guides };
    }

    /** Reapply remote table motion without reclaiming a part being carried. */
    public follow(carried: (id: string) => boolean): void {
        for (const [id, group] of this.meshes) {
            const item = this.item_of(id);
            if (item && !carried(id)) this.stand_on_bed(group, item);
        }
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
        const size = this.size_of(item.item_id);
        const bed = this.bed_of(host);
        const product = this.entry_of(item.item_id);
        const supports_sheet = product?.category === 'laser' && product.subcategory === 'beds';
        const centre = this.bed_centre(host);
        const lift = bed && size ? (supports_sheet ? -0.5 : 0.5) * size[2] * MM : 0;
        const top = bed && size ? host.position.y + bed.top_m : group.position.y;
        group.quaternion.copy(host.quaternion);
        const rotation = bed?.rotation;
        if (rotation) group.quaternion.multiply(new THREE.Quaternion(...rotation));
        group.position.set(offset.x_mm * MM, lift, -offset.y_mm * MM).applyQuaternion(group.quaternion);
        group.position.add(new THREE.Vector3(centre.x, top, centre.z));
        group.rotateY(((placed?.turn_deg ?? 0) + mount.work_area.yaw_deg) * Math.PI / 180);
    }

    /** Lays the loose blanks and workholding on a mat in front of the machine in view. */
    public lay_tray(room: THREE.Group, machine_id: string, loose: readonly Item[], tray: PendantTray, workshop: string): void {
        const host = this.meshes.get(machine_id);
        const entry = this.entry_of(machine_id);
        if (host === undefined || entry === undefined) return;
        const sizes = loose.map(item => (this.size_of(item.item_id) ?? [0, 0, 0]).map(v => v * MM) as [number, number, number]);
        const row = tray_row(sizes.map(size => size[0]));
        // Centre the handwheel even when wide blanks occupy only one side of the row.
        const shift = row[loose.findIndex(item => item.kind === 'pendant')] ?? 0;
        const along = row.map(x => x - shift);
        const depth = Math.max(0.12, ...sizes.map(size => size[1] + 0.04));
        const width = Math.max(entry.size_mm[0] * MM, ...along.map((x, index) => 2 * Math.abs(x) + (sizes[index]?.[0] ?? 0) + 0.04));
        const mat = build_tray(width, depth);
        const yaw = host.rotation.y;
        const centre = point_of({ x_mm: 0, y_mm: -entry.size_mm[1] / 2 - (depth / 2 + 0.03) / MM }, host.position, yaw);
        mat.rotation.y = yaw;
        mat.position.set(centre.x, host.position.y - (entry.size_mm[2] / 2) * MM, centre.z);
        room.add(mat);
        loose.forEach((item, index) => {
            const group = this.meshes.get(item.item_id);
            if (!group) return;
            const at = point_of({ x_mm: (along[index] ?? 0) / MM, y_mm: 0 }, centre, yaw);
            group.position.set(at.x, mat.position.y + (sizes[index]?.[2] ?? 0) / 2 + 0.006, at.z);
            group.rotation.set(0, yaw, 0);
            group.userData.tray_for = machine_id;
            if (item.kind === 'pendant') {
                const [w, d] = sizes[index]!;
                tray.bind(JSON.stringify([workshop, machine_id, item.item_id]), group, new THREE.Vector3(Math.max(0, width - w), 0, Math.max(0, depth - d)));
            }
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
