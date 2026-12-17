// External
import * as THREE from 'three';

// Ours
import { build_screwdriver, build_utility_knife } from './tools';

/**
 * The tool in the player's hand: it follows the pointer on the parcel with a little lag, the knife leaning back
 * along the way it is being drawn with its point in the cut, the screwdriver upright on the screw. When the job
 * for the tool is done it is laid down on the bench beside the parcel.
 */
export class HeldTool {
    public readonly group = new THREE.Group();
    private readonly knife = build_utility_knife();
    private readonly driver = build_screwdriver();
    private readonly target = new THREE.Vector3();
    private yaw = Math.PI;
    private yaw_target = Math.PI;
    private last: THREE.Vector3 | null = null;
    private spin = 0;
    public kind: 'knife' | 'driver' | 'none' = 'none';
    public is_shown = false;
    /** True while the point is pressed into the work. */
    public is_pressed = false;
    /** Spinning the screwdriver (radians per frame). */
    public turning = 0;
    private resting: { position: THREE.Vector3; yaw: number } | null = null;

    public constructor() {
        this.group.name = 'held_tool';
        this.group.add(this.knife, this.driver);
        this.knife.visible = this.driver.visible = false;
    }

    public use(kind: 'knife' | 'driver' | 'none'): void {
        if (this.kind === kind) return;
        this.kind = kind;
        this.last = null;
    }

    /** Lay the tool down at `position` (parcel coordinates, the bench surface) pointing along `yaw`. */
    public put_down(position: THREE.Vector3, yaw: number): void { this.resting = { position: position.clone(), yaw }; }

    /** Points the tool at `point` on the work (null: the pointer left the parcel). */
    public aim(point: THREE.Vector3 | null, along?: THREE.Vector2): void {
        this.is_shown = point !== null;
        if (point === null) { this.last = null; return; }
        this.resting = null;
        this.target.copy(point);
        if (along !== undefined) this.yaw_target = Math.atan2(along.y, -along.x);
        else if (this.last !== null) {
            const dx = point.x - this.last.x, dz = point.z - this.last.z;
            // Only a real stroke turns the knife; jitter does not.
            if (Math.hypot(dx, dz) > 0.004) { this.yaw_target = Math.atan2(dz, -dx); this.last = point.clone(); }
        } else this.last = point.clone();
    }

    /** Moves the tool a step toward where it should be; true while it is still moving. */
    public step(is_instant: boolean): boolean {
        const knife = this.kind === 'knife', driver = this.kind === 'driver';
        const resting = this.resting !== null;
        this.knife.visible = knife && (this.is_shown || resting);
        this.driver.visible = driver && (this.is_shown || resting);
        const tool = knife ? this.knife : driver ? this.driver : null;
        if (tool === null || !tool.visible) return false;
        const k = is_instant ? 1 : 0.35;
        let moving: boolean;
        if (this.resting !== null) {
            const before = tool.position.clone();
            tool.position.lerp(this.resting.position, k);
            // Lying on its side on the bench.
            if (knife) tool.rotation.set(-Math.PI / 2, this.resting.yaw, 0, 'YXZ');
            else tool.rotation.set(0, this.resting.yaw, Math.PI / 2, 'YXZ');
            return before.distanceTo(tool.position) > 1e-5;
        }
        const goal = this.target.clone();
        if (knife) goal.y += this.is_pressed ? -0.0025 : 0.01;
        if (driver) goal.y += this.is_pressed ? 0 : 0.012;
        const before = tool.position.clone();
        tool.position.lerp(goal, k);
        moving = before.distanceTo(tool.position) > 1e-5;
        if (knife) {
            let delta = this.yaw_target - this.yaw;
            while (delta > Math.PI) delta -= Math.PI * 2;
            while (delta < -Math.PI) delta += Math.PI * 2;
            this.yaw += delta * (is_instant ? 1 : 0.25);
            if (Math.abs(delta) > 1e-3) moving = true;
            // Held like a pen: leaning back about 40 degrees, a little tilted toward the hand.
            tool.rotation.set(0.12, this.yaw, this.is_pressed ? 0.62 : 0.75, 'YZX');
        } else {
            this.spin += this.turning;
            tool.rotation.set(0.08, this.spin, 0, 'YXZ');
            if (this.turning !== 0) moving = true;
        }
        return moving;
    }
}

/** A green arrow showing where the hand should go next: it bobs and fades in and out. */
export class HintArrow {
    public readonly group = new THREE.Group();
    private readonly material = new THREE.MeshBasicMaterial({ color: 0x3ddc97, transparent: true, opacity: 0.8, depthTest: false });
    private born = 0;

    public constructor(size: number) {
        this.group.name = 'hint_arrow';
        const head = new THREE.Mesh(new THREE.ConeGeometry(size * 0.35, size * 0.6, 12), this.material);
        head.position.y = -size * 0.3;
        head.rotation.x = Math.PI;
        const shaft = new THREE.Mesh(new THREE.CylinderGeometry(size * 0.12, size * 0.12, size * 0.7, 8), this.material);
        shaft.position.y = size * 0.35;
        this.group.add(head, shaft);
        this.group.renderOrder = 10;
        for (const part of [head, shaft]) part.renderOrder = 10;
        this.group.visible = false;
    }

    /** Points the arrow at `at` from the direction `from` (unit, parcel coordinates); null hides it. */
    public show(at: THREE.Vector3 | null, from = new THREE.Vector3(0, 1, 0)): void {
        if (at === null) { this.group.visible = false; return; }
        if (!this.group.visible) this.born = performance.now();
        this.group.visible = true;
        this.group.position.copy(at);
        this.group.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), from.clone().normalize());
    }

    /** True while it is visible and moving. */
    public step(now: number, is_reduced: boolean): boolean {
        if (!this.group.visible) return false;
        const t = (now - this.born) / 1000;
        this.material.opacity = is_reduced ? 0.8 : 0.45 + 0.4 * (0.5 + 0.5 * Math.sin(t * 4));
        const children = this.group.children;
        const bob = is_reduced ? 0 : Math.sin(t * 4) * 0.006;
        children[0]!.position.y = children[0]!.userData.y0 ??= children[0]!.position.y;
        children[0]!.position.y += bob;
        children[1]!.position.y = (children[1]!.userData.y0 ??= children[1]!.position.y) + bob;
        return !is_reduced;
    }

    public dispose(): void { this.material.dispose(); }
}
