// External
import * as THREE from 'three';

// Ours
import { WORKSHOP_TUNING } from '../../workshop/tuning';
import { blend, orbit_of } from './camera_levels';
import type { PartCamera } from '../WorkpieceView';
import type { CameraPose } from './camera_levels';

/** The eye of the room: it glides between poses and keeps the player's zoom for each view. */
export class RoomCamera {
    public readonly camera = new THREE.PerspectiveCamera(40, 1, 0.05, 40);
    public is_reduced_motion = false;
    private pose: CameraPose | null = null;
    private from_pose: CameraPose | null = null;
    private to_pose: CameraPose | null = null;
    private transition_start = 0;
    private destination_key = '';
    private readonly zooms = new Map<string, number>();
    private readonly pans = new Map<string, THREE.Vector3>();
    private readonly aim = new THREE.Vector3();
    private readonly sway_to = { x: 0, y: 0 };
    private readonly sway_now = { x: 0, y: 0 };

    /** `view_key` names what is looked at now, so each view keeps its own zoom. */
    public constructor(private readonly view_key: () => string) {}

    /** The head leans a little toward where the pointer is (each in -0.5..0.5 of the window). */
    public sway(x: number, y: number): void {
        this.sway_to.x = this.is_reduced_motion ? 0 : Math.max(-0.5, Math.min(0.5, x));
        this.sway_to.y = this.is_reduced_motion ? 0 : Math.max(-0.5, Math.min(0.5, y));
    }

    /** Each new visit starts squarely on the machine. Keep the bench's pan and zoom for the trip back. */
    public begin_close_up(): void {
        this.zooms.delete(this.view_key());
        this.pans.delete(this.view_key());
        this.sway_now.x = this.sway_now.y = this.sway_to.x = this.sway_to.y = 0;
        this.to_pose = null;
    }

    /** Rebase the displayed eye into the destination's zoom and pan before starting a glide. */
    public go(pose: CameraPose): void {
        const key = this.view_key();
        if (this.destination_key === key && this.to_pose && same_pose(this.to_pose, pose)) return;
        this.destination_key = key;
        if (this.pose) {
            const target = this.aim.clone();
            const eye = this.camera.position.clone().sub(target).multiplyScalar(1 / this.zoom());
            const pan = this.pans.get(key);
            if (pan) target.sub(pan);
            this.from_pose = { target, eye: eye.add(target) };
        }
        this.to_pose = pose;
        this.transition_start = performance.now();
        if (this.is_reduced_motion || this.from_pose === null) { this.pose = pose; this.from_pose = null; this.apply(); }
    }

    /** Puts the camera on a pose at once, with no glide (for a drag that moves it every frame). */
    public jump(pose: CameraPose): void {
        this.destination_key = this.view_key();
        this.pose = pose; this.from_pose = null; this.to_pose = pose;
        this.apply();
    }

    private machine_ratio: number | null = null;
    public covered_px = 0;

    /** Snapshot the applied pose, including any previous room pan and sway. */
    public displayed(): CameraPose { return { eye: this.camera.position.clone(), target: this.aim.clone() }; }

    /** A composed machine pose already contains every manual transform. */
    public machine(pose: CameraPose, ratio: number): void {
        this.machine_ratio = ratio;
        this.jump(pose);
    }

    /** Resume the ordinary room camera from the displayed eye. */
    public end_machine(): void { this.machine_ratio = null; }

    public zoom(): number { return this.machine_ratio ?? this.zooms.get(this.view_key()) ?? 1; }

    /** Distance of the normal framing. Also bounds how far a hand can move the view. */
    private distance(): number {
        if (!this.pose) return 0;
        const { eye, target } = this.pose;
        return Math.hypot(eye.x - target.x, eye.y - target.y, eye.z - target.z);
    }

    /** Track a detail while zooming in. Return to the centred framing as the wheel backs out. */
    public zoom_step(delta: number, nearest: number, farthest: number, point?: THREE.Vector3): void {
        if (!delta) return;
        const key = this.view_key();
        const previous = this.zoom();
        const next = Math.max(nearest, Math.min(farthest, previous * (delta > 0 ? 1.12 : 1 / 1.12)));
        if (previous === next) return;
        const offset = this.pans.get(key) ?? new THREE.Vector3();
        if (point && next < previous && next < 1) {
            offset.addScaledVector(point.clone().sub(this.aim), 1 - next / previous);
        } else if (next > previous && previous < 1) {
            offset.multiplyScalar(Math.max(0, 1 - next) / (1 - previous));
        }
        this.pans.set(key, offset.clampLength(0, this.distance() * 0.6));
        this.zooms.set(key, next);
        this.apply();
    }

    /** Rotate the displayed eye around a room object, folding in the current pan and zoom once. */
    public orbit_around(target: THREE.Vector3, delta: { x: number; y: number }): void {
        const angle = orbit_of({ eye: this.camera.position, target });
        const yaw = angle.yaw - delta.x * 0.008;
        const pitch = THREE.MathUtils.clamp(angle.pitch + delta.y * 0.008, -Math.PI / 12, 85 * Math.PI / 180);
        const radius = Math.max(0.01, angle.distance) / this.zoom();
        const ground = Math.cos(pitch) * radius;
        this.pans.delete(this.view_key());
        this.sway_now.x = this.sway_now.y = this.sway_to.x = this.sway_to.y = 0;
        this.jump({ target, eye: {
            x: target.x + Math.sin(yaw) * ground,
            y: target.y + Math.sin(pitch) * radius,
            z: target.z + Math.cos(yaw) * ground,
        } });
    }

    /** Convert a screen drag to a translation parallel to the image plane at the current target depth. */
    public pan(dx: number, dy: number, height: number): void {
        if (!this.pose || height <= 0) return;
        const key = this.view_key();
        const offset = this.pans.get(key) ?? new THREE.Vector3();
        const pixel = 2 * this.camera.position.distanceTo(this.aim) * Math.tan(this.camera.fov * Math.PI / 360) / height;
        offset.add(new THREE.Vector3(-dx * pixel, dy * pixel, 0).applyQuaternion(this.camera.quaternion));
        this.pans.set(key, offset.clampLength(0, this.distance() * 0.6));
        this.apply();
    }

    /** Reset both the zoom and the centre of this view, leaving other machines alone. */
    public reset_zoom(): void {
        this.zooms.delete(this.view_key());
        this.pans.delete(this.view_key());
        this.apply();
    }

    /** Advances a glide by one frame; true while it is still moving. */
    public step(): boolean {
        if (this.from_pose !== null && this.to_pose !== null) {
            const t = this.is_reduced_motion ? 1 : Math.min(1, (performance.now() - this.transition_start) / WORKSHOP_TUNING.camera_ms);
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

    /** Machine coordinates drive server interest. Moving stock coordinates drive client decimation. */
    public in_frame(frame: THREE.Object3D, canvas: HTMLCanvasElement): PartCamera {
        const eye = this.camera.getWorldPosition(new THREE.Vector3());
        const aim = this.aim.clone();
        frame.updateWorldMatrix(true, false);
        const inverse = frame.matrixWorld.clone().invert();
        const above = new THREE.Vector3(0, 1, 0).applyQuaternion(this.camera.quaternion);
        return {
            camera: {
                kind: 'perspective', fov_y_deg: this.camera.fov,
                position: eye.applyMatrix4(inverse).toArray(), target: aim.applyMatrix4(inverse).toArray(),
                up: above.transformDirection(inverse).toArray(),
            },
            viewport_px: { width: Math.max(1, canvas.clientWidth - this.covered_px), height: canvas.clientHeight },
        };
    }

    private apply(): void {
        if (this.pose === null) return;
        const { eye, target } = this.pose;
        const zoom = this.machine_ratio === null ? this.zoom() : 1;
        const reach = Math.hypot(eye.x - target.x, eye.y - target.y, eye.z - target.z) * zoom * (this.machine_ratio === null ? 0.035 : 0);
        this.camera.position.set(target.x + (eye.x - target.x) * zoom + this.sway_now.x * reach, target.y + (eye.y - target.y) * zoom - this.sway_now.y * reach, target.z + (eye.z - target.z) * zoom);
        this.aim.set(target.x, target.y, target.z);
        const offset = this.machine_ratio === null ? this.pans.get(this.view_key()) : undefined;
        if (offset) { this.camera.position.add(offset); this.aim.add(offset); }
        this.camera.lookAt(this.aim);
        const near = this.machine_ratio !== null ? Math.max(0.00001, Math.min(0.005, this.distance() / 100)) : Math.max(0.001, Math.min(0.05, this.distance() * zoom * 0.05));
        const far = Math.max(40, this.distance() * zoom * 3);
        if (this.camera.near !== near || this.camera.far !== far) {
            this.camera.far = far;
            this.camera.near = near;
            this.camera.updateProjectionMatrix();
        }
        this.camera.updateMatrixWorld();
    }
}

/** An unrelated room refresh must not restart a glide already in progress. */
function same_pose(a: CameraPose, b: CameraPose): boolean {
    return a.eye.x === b.eye.x && a.eye.y === b.eye.y && a.eye.z === b.eye.z
        && a.target.x === b.target.x && a.target.y === b.target.y && a.target.z === b.target.z;
}
