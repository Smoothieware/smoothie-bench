// External
import * as THREE from 'three';

// Ours
import type { Item } from '@shared-types/generated';
import { mounted_on } from '../../workshop/links';
import type { CameraPose } from './camera_levels';
import { MACHINE_PITCH_RAD, machine_pose, vertices_of } from './machine_view';
import { RoomObstructions } from './room_obstructions';
import { STAGE_LAYER } from './stage_focus';

/** How see-through the other machines are while one machine is in view. */
const GHOST_OPACITY = 0.09;
/** What is in the room while one machine is in view: the machine is marked for the backdrop, the other machines fade, and the camera can orbit it. */
export class MachineStage {
    public readonly obstructions = new RoomObstructions();
    public revision = 0;
    public readonly root = new THREE.Matrix4();
    public readonly bounds = new THREE.Box3();
    public diagonal = 0;
    private points: THREE.Vector3[] = [];


    public front_rad = 0;
    private handwheel: THREE.Vector3[] = [];
    private readonly foreground: THREE.Group[] = [];
    private readonly layers = new Map<THREE.Object3D, number>();
    private readonly faded = new Map<THREE.Mesh, {
        original: THREE.Material | THREE.Material[];
        ghost: THREE.Material | THREE.Material[];
        shadow: boolean;
    }>();
    private readonly copies = new Map<THREE.Material, THREE.Material>();

    /** Count draw-only finishes for the room diagnostics. */
    public get ghost_count(): number { return this.copies.size; }

    /** Only the machine, fitted items and tray can answer the pointer during a visit. */
    public get targets(): readonly THREE.Group[] { return this.foreground; }

    /** Release the layout before replacing any models. Nothing on the model stays modified between frames. */
    public restore(): void {
        this.obstructions.clear();
        this.foreground.length = 0;
        this.points = [];
        this.diagonal = 0;
        this.handwheel = [];
        this.layers.clear();
        this.faded.clear();
        for (const material of this.copies.values()) material.dispose();
        this.copies.clear();
    }

    /** Keep temporary finishes and mask layers inside the render call, including on an interrupted render. */
    public draw(render: () => void): void {
        this.faded.clear();
        for (const mesh of this.obstructions.faded) {
            this.faded.set(mesh, { original: mesh.material, ghost: this.finish(mesh.material), shadow: mesh.castShadow });
        }
        const used = new Set<THREE.Material>();
        for (const { original } of this.faded.values()) {
            if (Array.isArray(original)) for (const material of original) used.add(material);
            else used.add(original);
        }
        for (const [source, copy] of this.copies) {
            if (used.has(source)) continue;
            copy.dispose();
            this.copies.delete(source);
        }
        const visibility = new Map<THREE.Object3D, boolean>();
        try {
            for (const node of this.obstructions.hidden) {
                visibility.set(node, node.visible);
                node.visible = false;
            }
            for (const node of this.layers.keys()) {
                this.layers.set(node, node.layers.mask);
                node.layers.enable(STAGE_LAYER);
            }
            for (const [mesh, entry] of this.faded) {
                mesh.material = entry.ghost;
                mesh.castShadow = false;
            }
            render();
        } finally {
            for (const [node, visible] of visibility) node.visible = visible;
            for (const [node, mask] of this.layers) node.layers.mask = mask;
            for (const [mesh, entry] of this.faded) {
                mesh.material = entry.original;
                mesh.castShadow = entry.shadow;
            }
        }
    }

    /** Preserve multi-material groups and their original order. */
    private finish(material: THREE.Material | THREE.Material[]): THREE.Material | THREE.Material[] {
        return Array.isArray(material) ? material.map(m => this.ghost(m)) : this.ghost(material);
    }

    /** Share one translucent copy across meshes using the same finish. Textures belong to the original. */
    private ghost(material: THREE.Material): THREE.Material {
        const existing = this.copies.get(material);
        if (existing) return existing;
        const copy = material.clone();
        copy.transparent = true;
        copy.opacity = material.opacity * GHOST_OPACITY;
        copy.depthWrite = false;
        this.copies.set(material, copy);
        return copy;
    }

    /**
     * Readies the room after each rebuild: puts the machine (and what lies on it) on the backdrop's layer, registers potential obstructions,
     * and measures the machine for the camera.
     */
    public prepare(view_id: string, groups: ReadonlyMap<string, THREE.Group>, items: Readonly<Record<string, Item | undefined>>, is_machine: (item_id: string) => boolean): void {
        this.restore();
        const stage = groups.get(view_id);
        if (!stage) return;
        this.front_rad = stage.rotation.y;
        this.revision++;
        for (const [item_id, group] of groups) {
            const item = items[item_id];
            const host = item ? mounted_on(item) : null;
            if (item_id === view_id || host === view_id || group.userData.tray_for === view_id) {
                this.foreground.push(group);
                if (group.userData.tray_for === view_id && item?.kind === 'pendant') this.handwheel = vertices_of(group);
                group.traverse(node => {
                    if (node instanceof THREE.Mesh && !node.userData.room_tile && !node.userData.probe_mark) this.layers.set(node, node.layers.mask);
                });
            } else if (is_machine(item_id) || host !== null || item?.kind === 'furniture') {
                this.obstructions.register(group);
            }
        }
        // Tray layout depends on inventory and can be on a different bench at the
        // start of a glide. It must never pull the camera off the machine.
        this.points = vertices_of(stage);
        this.root.copy(stage.matrixWorld);
        const inverse = this.root.clone().invert();
        this.bounds.makeEmpty();
        if (this.root.determinant()) for (const point of this.points) this.bounds.expandByPoint(point.clone().applyMatrix4(inverse));
        this.diagonal = this.bounds.getSize(new THREE.Vector3()).length();
        if (!this.diagonal) {
            const centre = stage.getWorldPosition(new THREE.Vector3());
            this.points = [centre.clone().addScalar(-0.2), centre.clone().addScalar(0.2)];
        }
    }

    /** Register scenery outside the item map, once per room rebuild. */
    public scenery(scene: THREE.Scene): void {
        scene.traverse(node => {
            if (node.userData.obstruction) this.obstructions.register(node, node.userData.obstruction === 'face');
        });
    }

    /** The camera pose that frames the machine from where the player has turned to. */
    public pose(fov_deg: number, aspect: number, orbit = { yaw: 0, pitch: MACHINE_PITCH_RAD }): CameraPose {
        return machine_pose(this.points, fov_deg, aspect, this.front_rad + orbit.yaw, orbit.pitch, this.handwheel);
    }
}
