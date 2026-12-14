// External
import * as THREE from 'three';

// Ours
import { WORKSHOP_TUNING } from '../../workshop/tuning';
import { blend } from './camera_levels';
import type { CameraPose } from './camera_levels';

/** The eye of the room: it glides between poses and keeps the player's zoom for each view. */
export class RoomCamera {
    public readonly camera = new THREE.PerspectiveCamera(40, 1, 0.05, 40);
    public is_reduced_motion = false;
    private pose: CameraPose | null = null;
    private from_pose: CameraPose | null = null;
    private to_pose: CameraPose | null = null;
    private transition_start = 0;
    private readonly zooms = new Map<string, number>();
    private readonly sway_to = { x: 0, y: 0 };
    private readonly sway_now = { x: 0, y: 0 };

    /** `view_key` names what is looked at now, so each view keeps its own zoom. */
    public constructor(private readonly view_key: () => string) {}

    /** The head leans a little toward where the pointer is (each in -0.5..0.5 of the window). */
    public sway(x: number, y: number): void {
        this.sway_to.x = this.is_reduced_motion ? 0 : Math.max(-0.5, Math.min(0.5, x));
        this.sway_to.y = this.is_reduced_motion ? 0 : Math.max(-0.5, Math.min(0.5, y));
    }

    public get is_aimed(): boolean { return this.to_pose !== null; }

    public go(pose: CameraPose): void {
        this.from_pose = this.pose;
        this.to_pose = pose;
        this.transition_start = performance.now();
        if (this.is_reduced_motion || this.from_pose === null) { this.pose = pose; this.from_pose = null; this.apply(); }
    }

    /** Puts the camera on a pose at once, with no glide (for a drag that moves it every frame). */
    public jump(pose: CameraPose): void {
        this.pose = pose; this.from_pose = null; this.to_pose = pose;
        this.apply();
    }

    public zoom(): number { return this.zooms.get(this.view_key()) ?? 1; }

    /** Zooms by one wheel step within the given limits (1 is the standard framing). */
    public zoom_step(delta: number, nearest: number, farthest: number): void {
        this.zooms.set(this.view_key(), Math.max(nearest, Math.min(farthest, this.zoom() * (delta > 0 ? 1.12 : 1 / 1.12))));
        this.apply();
    }

    public reset_zoom(): void {
        this.zooms.delete(this.view_key());
        this.apply();
    }

    /** Advances a glide by one frame; true while it is still moving. */
    public step(): boolean {
        if (this.from_pose !== null && this.to_pose !== null) {
            const t = Math.min(1, (performance.now() - this.transition_start) / WORKSHOP_TUNING.camera_ms);
            this.pose = blend(this.from_pose, this.to_pose, t);
            if (t >= 1) { this.pose = this.to_pose; this.from_pose = null; }
        }
        const dx = this.sway_to.x - this.sway_now.x;
        const dy = this.sway_to.y - this.sway_now.y;
        const is_leaning = Math.abs(dx) + Math.abs(dy) > 0.002;
        if (is_leaning) { this.sway_now.x += dx * 0.08; this.sway_now.y += dy * 0.08; }
        this.apply();
        return this.from_pose !== null || is_leaning;
    }

    private apply(): void {
        if (this.pose === null) return;
        const { eye, target } = this.pose;
        const zoom = this.zoom();
        const reach = Math.hypot(eye.x - target.x, eye.y - target.y, eye.z - target.z) * zoom * 0.035;
        this.camera.position.set(target.x + (eye.x - target.x) * zoom + this.sway_now.x * reach, target.y + (eye.y - target.y) * zoom - this.sway_now.y * reach, target.z + (eye.z - target.z) * zoom);
        this.camera.lookAt(target.x, target.y, target.z);
    }
}
