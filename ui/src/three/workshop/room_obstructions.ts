// External
import * as THREE from 'three';

// Ours
import type { CameraPose } from './camera_levels';

interface Candidate {
    root: THREE.Object3D;
    hide: boolean;
    box: THREE.Box3;
    until: number;
    reasons: Set<'subject' | 'flight'>;
}

/** Bounded, per-visit obstruction tests. Nothing here changes scene presentation. */
export class RoomObstructions {
    private readonly candidates: Candidate[] = [];
    private readonly caster = new THREE.Raycaster();
    private last_eye: THREE.Vector3 | null = null;
    public readonly hidden = new Set<THREE.Object3D>();
    public readonly faded = new Set<THREE.Mesh>();
    public pending = false;

    /** Shell faces are independent. A neighbouring assembly fades as one unit. */
    public register(root: THREE.Object3D, hide = false): void {
        this.candidates.push({ root, hide, box: new THREE.Box3(), until: 0, reasons: new Set() });
    }

    /** Forget all geometry and hysteresis when changing targets. */
    public clear(): void {
        this.candidates.length = 0;
        this.hidden.clear();
        this.faded.clear();
        this.last_eye = null;
        this.pending = false;
    }

    /** Reject empty space and geometry past the subject before intersecting triangles. */
    private crosses(candidate: Candidate, from: THREE.Vector3, to: THREE.Vector3): boolean {
        const { root, box, hide } = candidate;
        const direction = to.clone().sub(from);
        const length = direction.length();
        if (length <= 1e-7) return false;
        this.caster.set(from, direction.divideScalar(length));
        this.caster.far = length - 1e-6;
        const hit = this.caster.ray.intersectBox(box, new THREE.Vector3());
        if (!hit || (!box.containsPoint(from) && hit.distanceTo(from) >= length)) return false;
        if (hide || box.containsPoint(from) && root instanceof THREE.Mesh && root.geometry.type === 'BoxGeometry') return true;
        let blocked = false;
        // Sprites and line helpers have no solid volume. Sprite.raycast also needs a screen camera.
        root.traverseVisible(node => {
            if (blocked || !(node instanceof THREE.Mesh) || node.userData.probe_mark || node.userData.ignore_pick) return;
            const materials: THREE.Material | THREE.Material[] = node.material;
            blocked = this.caster.intersectObject(node, false).some(entry => {
                const material = Array.isArray(materials) ? materials[entry.face?.materialIndex ?? 0] : materials;
                return material?.visible && material.opacity > 0;
            });
        });
        return blocked;
    }

    /** Four inset rays plus the aim ray, and the actual corridor crossed since the previous frame. */
    public update(pose: CameraPose, camera: THREE.PerspectiveCamera, radius: number, now: number): void {
        const eye = new THREE.Vector3().copy(pose.eye);
        const target = new THREE.Vector3().copy(pose.target);
        const half = Math.min(radius * 0.22, eye.distanceTo(target) * Math.tan(camera.fov * Math.PI / 360) * 0.55);
        const points = [target];
        for (const x of [-half, half]) for (const y of [-half, half]) {
            points.push(new THREE.Vector3(x, y, 0).applyQuaternion(camera.quaternion).add(target));
        }
        this.faded.clear();
        this.hidden.clear();
        this.pending = false;
        for (const candidate of this.candidates) {
            const { root, box, reasons } = candidate;
            if (!root.visible) continue;
            root.updateWorldMatrix(true, true);
            box.setFromObject(root);
            reasons.clear();
            if (points.some(point => this.crosses(candidate, eye, point))) reasons.add('subject');
            if (this.last_eye && this.crosses(candidate, this.last_eye, eye)) reasons.add('flight');
            if (reasons.size) candidate.until = now + 120;
            else if (now >= candidate.until) continue;
            else this.pending = true;
            if (reasons.has('flight')) this.pending = true;
            if (candidate.hide) this.hidden.add(root);
            else root.traverseVisible(node => { if (node instanceof THREE.Mesh) this.faded.add(node); });
        }
        this.last_eye = eye;
    }
}
