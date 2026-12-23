// External
import * as THREE from 'three';

/** A contact candidate on the live stock, in the view's local frame (part − stock origin). */
export interface ProbeHit {
    point: THREE.Vector3;
    /** Local unit normal of the face; null on a section cap. */
    normal: THREE.Vector3 | null;
    /** Distance from the eye along the ray, local mm. */
    distance: number;
}

/** A section contact: on the cap plane, snapped to an occupied/air transition when one is near. */
export interface SectionContact {
    point: THREE.Vector3;
    spacing_mm: number;
    is_edge: boolean;
    /** Plane identity, so a moved or removed plane makes the contact stale. */
    plane: string;
    distance: number;
}

/** What the calipers may ask of the scene around the pointer; built for one pointer position. */
export interface CaliperProbe {
    /** The visible stock hit at a CSS-pixel offset from the pointer, or null (air, a hidden face). */
    cast: (dx_px: number, dy_px: number) => ProbeHit | null;
    /** CSS-pixel offset of a local point from the pointer. */
    offset_px: (local: THREE.Vector3) => [number, number];
    /** The section contact under the pointer, if a section is drawn there and nearer than the surface. */
    section: () => SectionContact | null;
    /** Alt bypasses snapping. */
    is_free: boolean;
}

export interface ProbeScene {
    camera: THREE.Camera;
    canvas: HTMLCanvasElement;
    client_x: number;
    client_y: number;
    is_free: boolean;
}

/**
 * Builds a probe that raycasts only the live stock meshes under `root`, skipping the cut-away side of a
 * section and hidden meshes; results are in `root`'s local frame.
 */
export function make_probe(scene: ProbeScene, root: THREE.Object3D, hides: (local: THREE.Vector3) => boolean,
    section: (ray: THREE.Ray, offset_px: (local: THREE.Vector3) => [number, number]) => SectionContact | null): CaliperProbe {
    const rect = scene.canvas.getBoundingClientRect();
    const ray = new THREE.Raycaster();
    root.updateWorldMatrix(true, true);
    const inverse = root.matrixWorld.clone().invert();
    const scale = root.matrixWorld.getMaxScaleOnAxis();
    const aim = (dx: number, dy: number): void => {
        const x = ((scene.client_x + dx - rect.left) / Math.max(1, rect.width)) * 2 - 1;
        const y = -((scene.client_y + dy - rect.top) / Math.max(1, rect.height)) * 2 + 1;
        ray.setFromCamera(new THREE.Vector2(x, y), scene.camera);
    };
    const offset_px = (local: THREE.Vector3): [number, number] => {
        const ndc = root.localToWorld(local.clone()).project(scene.camera);
        return [rect.left + (ndc.x + 1) / 2 * rect.width - scene.client_x, rect.top + (1 - ndc.y) / 2 * rect.height - scene.client_y];
    };
    const cast = (dx: number, dy: number): ProbeHit | null => {
        aim(dx, dy);
        for (const hit of ray.intersectObject(root, true)) {
            let shown = true;
            for (let at: THREE.Object3D | null = hit.object; at && at !== root.parent; at = at.parent) if (!at.visible) shown = false;
            if (!shown || !(hit.object as THREE.Mesh).isMesh || hit.object.userData.ignore_pick) continue;
            const point = hit.point.clone().applyMatrix4(inverse);
            if (hides(point)) continue;
            // A face turned away from the eye is a hidden back face, not a contact.
            const normal = hit.face ? hit.face.normal.clone().transformDirection(hit.object.matrixWorld) : null;
            if (normal && normal.dot(ray.ray.direction) > 0) continue;
            const local_normal = normal ? normal.transformDirection(inverse) : null;
            return { point, normal: local_normal, distance: hit.distance / scale };
        }
        return null;
    };
    return {
        cast, offset_px, is_free: scene.is_free,
        section: () => { aim(0, 0); return section(ray.ray.clone(), offset_px); },
    };
}
