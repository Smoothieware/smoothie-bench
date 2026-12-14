// External
import * as THREE from 'three';

// Ours
import type { Item } from '@shared-types/generated';
import { mounted_on } from '../../workshop/links';
import type { CameraPose } from './camera_levels';
import { MACHINE_PITCH_RAD, machine_pose, vertices_of } from './machine_view';
import { STAGE_LAYER } from './stage_focus';

/** How see-through the other machines are while one machine is in view. */
const GHOST_OPACITY = 0.09;
const PITCH_LIMITS_RAD = [(4 * Math.PI) / 180, (80 * Math.PI) / 180] as const;
/** Radians of turn per pixel of drag. */
const RADIANS_PER_PIXEL = 0.008;

/** What is in the room while one machine is in view: the machine is marked for the backdrop, the other machines fade, and the camera can orbit it. */
export class MachineStage {
    private yaw_rad = 0;
    private pitch_rad = MACHINE_PITCH_RAD;
    private points: THREE.Vector3[] = [];

    /** Back to the first view of a machine. */
    public reset(): void { this.yaw_rad = 0; this.pitch_rad = MACHINE_PITCH_RAD; }

    /** A drag of the pointer turns the camera around the machine (right: the machine seems to turn with the pointer) and up or down. */
    public drag(dx_px: number, dy_px: number): void {
        this.yaw_rad -= dx_px * RADIANS_PER_PIXEL;
        this.pitch_rad = Math.max(PITCH_LIMITS_RAD[0], Math.min(PITCH_LIMITS_RAD[1], this.pitch_rad + dy_px * RADIANS_PER_PIXEL));
    }

    /**
     * Readies the room after each rebuild: puts the machine (and what lies on it) on the backdrop's layer, fades every other machine,
     * and measures the machine for the camera.
     */
    public prepare(view_id: string, groups: ReadonlyMap<string, THREE.Group>, items: Readonly<Record<string, Item | undefined>>, is_machine: (item_id: string) => boolean): void {
        const stage = groups.get(view_id);
        for (const [item_id, group] of groups) {
            const item = items[item_id];
            const is_stage = item_id === view_id || (item !== undefined && mounted_on(item) === view_id);
            if (is_stage) group.traverse(node => node.layers.enable(STAGE_LAYER));
            else if (is_machine(item_id)) fade(group);
        }
        this.points = stage === undefined ? [] : vertices_of(stage);
    }

    /** The camera pose that frames the machine from where the player has turned to. */
    public pose(fov_deg: number, aspect: number): CameraPose { return machine_pose(this.points, fov_deg, aspect, this.yaw_rad, this.pitch_rad); }
}

/** Makes a machine mostly see-through, on copies of its materials (the originals are shared with other machines). */
function fade(group: THREE.Object3D): void {
    group.traverse(node => {
        if (!(node instanceof THREE.Mesh) || node.userData['is_faded'] === true) return;
        const faded = (material: THREE.Material): THREE.Material => {
            const copy = material.clone();
            copy.transparent = true;
            copy.opacity = material.opacity * GHOST_OPACITY;
            copy.depthWrite = false;
            return copy;
        };
        node.material = Array.isArray(node.material) ? node.material.map(faded) : faded(node.material as THREE.Material);
        node.castShadow = false;
        node.userData['is_faded'] = true;
    });
}
