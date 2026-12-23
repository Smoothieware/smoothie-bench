// External
import * as THREE from 'three';
import { STLLoader } from 'three/examples/jsm/loaders/STLLoader.js';

// Ours
import { decode_sbms } from '../../format/sbms';
import type { PrecisionWindowView, WorkpieceSummary } from '@shared-types/generated';
import { material_color } from '../stock_color';
import type { RoomTiles } from './room_tiles';
import type { ProbeScene } from './caliper_probe';
import { corners } from './auto_camera';
import { STAGE_LAYER } from './stage_focus';

interface Surface {
    turning?: boolean;
    piece: WorkpieceSummary;
    frame: THREE.Object3D;
    mesh: THREE.Mesh<THREE.BufferGeometry, THREE.MeshStandardMaterial>;
    stock: string | null;
}

/** Part-frame geometry lives longer than a room rebuild. Only the matching plain blank is hidden. */
export class RoomParts {
    private readonly surfaces = new Map<string, Surface>();

    private readonly consumed = new Map<string, string>();

    /** Do not reintroduce a solid blank when the last material is milled away. */
    public empty(machine: string, stock: string): void {
        if (this.consumed.get(machine) === stock) return;
        this.drop(machine);
        this.consumed.set(machine, stock);
        this.plain(stock, false);
    }

    private live: RoomTiles | null = null;
    private cursor: THREE.Vector3 | null = null;
    private gauging = false;

    /** Picking up the height gauge reveals the sampling levels without changing the model. */
    public gauge(on: boolean): void {
        if (this.gauging === on) return;
        this.gauging = on;
        this.live?.gauge(on);
    }

    /** Cursor hit in room coordinates. The machine origin is not a substitute for an empty hit. */
    public get focus_point(): THREE.Vector3 | null { return this.cursor?.clone() ?? null; }

    /** Do not keep a stale point after the pointer leaves the part. */
    public clear_cursor(): void { this.cursor = null; }

    /** Keep a low-cost overview mesh as a fallback until the detailed view is ready. */
    public focus(tiles: RoomTiles): void {
        this.release_focus();
        this.live = tiles;
        if (this.gauging) tiles.gauge(true);
    }

    /** Leaving the close-up ends the live stock and its inspection at once, not at the next room rebuild. */
    public leave(): void { this.release_focus(); }

    /** Drop the focused subscription without disturbing other machines. */
    private release_focus(): void {
        if (this.live?.stock) this.plain(this.live.stock, true);
        this.clear_cursor();
        this.live?.dispose();
        this.live = null;
    }

    /** The measuring tool follows the same lifetime and part frame as the visible tiles. */
    public measure(point: THREE.Vector3 | null, commit: boolean, scene?: ProbeScene): string | null {
        if (point) this.cursor = point;
        const live = this.live;
        if (!live) return null;
        return live.calipers.measure(point, commit, scene ? live.caliper_probe(scene) : undefined);
    }

    /** The focused stock, for the inspection tools (section, comparison, trace). */
    public get live_tiles(): RoomTiles | null { return this.live; }

    /** Put both jaws away when the tool returns to the rail. */
    public clear_measurement(): void { this.live?.calipers.clear(); }

    /** Inspect the top surface without tracing the entire scene twice. */
    public inspect(point: THREE.Vector3): string | null {
        this.cursor = point;
        return this.live?.inspect(point) ?? null;
    }

    /** The active probe region, if the simulator committed one for this part. */
    public layout(piece: WorkpieceSummary, window: PrecisionWindowView | null): void { this.live?.layout(piece, window); }

    /** Advance even while the rest of the room is idle, so arriving tiles wake the renderer. */
    public advance(now: number): boolean { return this.live?.advance(now) ?? false; }

    /** The workpiece's corners in room metres, from the simulator's own bounds; null when there is none. */
    public bounds(machine: string): THREE.Vector3[] | null {
        const part = this.live?.machine === machine ? this.live : this.surfaces.get(machine);
        if (!part) return null;
        const { piece, frame } = part;
        const origin = new THREE.Vector3(...piece.origin_in_machine_mm);
        const box = new THREE.Box3(new THREE.Vector3(...piece.bounds_min_mm), new THREE.Vector3(...piece.bounds_max_mm)).translate(origin);
        frame.updateWorldMatrix(true, false);
        return corners(box).map(point => frame.localToWorld(point));
    }

    /** The machine currently receiving incremental tile updates. */
    public get focused(): string | null { return this.live?.machine ?? null; }

    public constructor(private readonly groups: ReadonlyMap<string, THREE.Group>) {}

    /** The shared contour is stock-local. Exported STL already includes the part origin. */
    public install(options: { machine: string; stock: string | null; frame: THREE.Object3D; piece: WorkpieceSummary; turning?: boolean; bytes: ArrayBuffer }): boolean {
        const { machine, stock, frame, piece, bytes } = options;
        let geometry: THREE.BufferGeometry;
        if (options.turning) {
            const data = decode_sbms(bytes, piece.epoch);
            if (!data || data.version < piece.version) return false;
            geometry = new THREE.BufferGeometry();
            geometry.setAttribute('position', new THREE.BufferAttribute(data.positions, 3));
            geometry.setAttribute('normal', new THREE.BufferAttribute(data.normals, 3, true));
            geometry.setIndex(new THREE.BufferAttribute(data.indices, 1));
            const offset = new THREE.Vector3(...piece.origin_in_machine_mm).add(new THREE.Vector3(...data.origin));
            geometry.translate(offset.x, offset.y, offset.z);
        } else {
            if (bytes.byteLength < 84) return false;
            const triangles = new DataView(bytes).getUint32(80, true);
            if (!triangles || 84 + 50 * triangles !== bytes.byteLength) return false;
            geometry = new STLLoader().parse(bytes);
        }
        const material = new THREE.MeshStandardMaterial({
            color: material_color(piece.materials_present), metalness: 0.35, roughness: 0.45, flatShading: true,
        });
        const mesh = new THREE.Mesh(geometry, material);
        mesh.name = 'real_workpiece';
        mesh.castShadow = true;
        if (stock) mesh.userData.item_id = stock;
        mesh.layers.enable(STAGE_LAYER);
        this.remove_overview(machine);
        frame.add(mesh);
        this.surfaces.set(machine, { mesh, stock, frame, piece, turning: options.turning });
        return true;
    }

    /** A workshop move can arrive before the next simulator snapshot. Never align a loose blank to the old bed. */
    public reconcile_mounts(mounted_on: (stock: string) => string | null): void {
        const live = this.live;
        if (live?.stock && mounted_on(live.stock) !== live.machine) this.drop(live.machine);
        for (const [machine, surface] of this.surfaces) {
            if (surface.stock && mounted_on(surface.stock) !== machine) this.drop(machine);
        }
        for (const [machine, stock] of this.consumed) {
            if (mounted_on(stock) !== machine) this.drop(machine);
        }
    }

    /** Reapply visibility after the workshop rebuilds a blank or the player picks it up. */
    public sync(focused: string | null, carries: (id: string) => boolean): void {
        if (this.live && this.live.machine !== focused) this.release_focus();
        for (const stock of this.consumed.values()) this.plain(stock, carries(stock));
        const live = this.live;
        const surface = live && this.surfaces.get(live.machine);
        if (live) live.turned = surface?.turning && surface.piece.removed_mm3 > 0 ? surface : null;
        const showing = live !== null && live.show(!live.stock || !carries(live.stock));
        if (live?.stock) {
            this.plain(live.stock, !showing);
            if (!carries(live.stock)) this.align(live.stock, live);
        }
        for (const [machine, surface] of this.surfaces) {
            const { mesh, stock } = surface;
            if (stock && stock !== live?.stock && !carries(stock)) this.align(stock, surface);
            const detailed = showing && machine === focused;
            if (detailed && live?.turned?.mesh === mesh) continue;
            mesh.visible = !detailed && (focused === null || machine === focused) && (!stock || !carries(stock));
            if (stock) this.plain(stock, !mesh.visible && !detailed);
        }
    }

    /** Glue, clamps and the label belong at the simulated stock centre on the moving table. */
    private align(stock: string, surface: Pick<Surface, 'piece' | 'frame'>): void {
        const group = this.groups.get(stock);
        if (!group?.parent) return;
        const { frame, piece } = surface;
        const centre = group.position.fromArray(piece.bounds_max_mm).add(new THREE.Vector3(...piece.bounds_min_mm)).multiplyScalar(0.5);
        centre.add(new THREE.Vector3(...piece.origin_in_machine_mm));
        group.parent.worldToLocal(frame.localToWorld(centre));
    }

    /** Leave the rest of the item's grip and label hierarchy intact. */
    private plain(stock: string, show: boolean): void {
        for (const child of this.groups.get(stock)?.children ?? []) {
            if (child.name.startsWith('visual:')) child.visible = show;
        }
    }

    /** Release the previous surface and restore its pickable blank. */
    private remove_overview(machine: string): void {
        const entry = this.surfaces.get(machine);
        if (!entry) return;
        if (entry.stock) this.plain(entry.stock, true);
        entry.mesh.removeFromParent();
        entry.mesh.geometry.dispose();
        entry.mesh.material.dispose();
        this.surfaces.delete(machine);
    }

    /** Forget both representations when the session or part changes. */
    public drop(machine: string): void {
        const empty = this.consumed.get(machine);
        if (empty) this.plain(empty, true);
        this.consumed.delete(machine);
        if (this.live?.machine === machine) this.release_focus();
        this.remove_overview(machine);
    }

    /** Release surfaces before disposing the machine models they are mounted on. */
    public dispose(): void {
        this.release_focus();
        for (const machine of this.consumed.keys()) this.drop(machine);
        for (const machine of this.surfaces.keys()) this.drop(machine);
    }
}
