// External
import * as THREE from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';

/** Statistics of one batching pass (for development counters and tests). */
export interface BatchResult { before: number; after: number }

/**
 * Static batching, as game engines do it: sibling meshes that play the same role (same name, same material, same
 * parent, no children, no user data) are merged into one mesh, so a caliper's hundreds of graduation marks or a
 * laptop's keys cost one draw call per material instead of one each. The merged mesh keeps the shared name, so picking
 * and descriptions by part name are unchanged. Anything that carries user data (panel tags, mechanisms, controls) or
 * has children (pivots) is left as it is, and so is a mesh that is the only one of its kind.
 */
export function batch_static(root: THREE.Object3D): BatchResult {
    let before = 0;
    let after = 0;
    const parents: THREE.Object3D[] = [];
    root.traverse(node => { if (node.children.length > 1) parents.push(node); });
    for (const parent of parents) {
        const groups = new Map<string, THREE.Mesh[]>();
        for (const child of parent.children) {
            const key = batch_key(child);
            if (key === null) continue;
            const list = groups.get(key);
            if (list === undefined) groups.set(key, [child as THREE.Mesh]); else list.push(child as THREE.Mesh);
        }
        for (const meshes of groups.values()) {
            if (meshes.length < 2) continue;
            const merged = merge(meshes);
            if (merged === null) continue;
            before += meshes.length;
            after += 1;
            const index = parent.children.indexOf(meshes[0]!);
            for (const mesh of meshes) {
                parent.remove(mesh);
                if (!mesh.geometry.userData.shared) mesh.geometry.dispose();
            }
            parent.add(merged);
            // Keep the first part's place in the child order (some code looks at the first body child).
            parent.children.splice(parent.children.indexOf(merged), 1);
            parent.children.splice(Math.min(index, parent.children.length), 0, merged);
        }
    }
    return { before, after };
}

/** What a mesh must share with its siblings to be merged with them, or null when it must stay on its own. */
function batch_key(node: THREE.Object3D): string | null {
    // Exactly a mesh: not an instanced, skinned or other derived mesh.
    if (Object.getPrototypeOf(node) !== THREE.Mesh.prototype || node.children.length > 0 || !node.visible || Object.keys(node.userData).length > 0) return null;
    const mesh = node as THREE.Mesh;
    mesh.updateMatrix();
    if (mesh.matrix.determinant() < 0) return null; // A mirrored part draws its faces the other way round: merging it would turn them inside out.
    // One material: geometry groups (a box's six faces) only split draw calls, so the merge drops them.
    if (Array.isArray(mesh.material) || Object.keys(mesh.geometry.morphAttributes).length > 0) return null;
    if (mesh.material.transparent) return null; // Transparent parts are sorted back to front one by one; a merged mesh could not be.
    const attributes = Object.keys(mesh.geometry.attributes).sort().join('+');
    const flags = [mesh.castShadow, mesh.receiveShadow, mesh.frustumCulled, mesh.renderOrder, mesh.layers.mask, mesh.geometry.index !== null].join(',');
    return `${mesh.name}|${mesh.material.uuid}|${attributes}|${flags}`;
}

/** One mesh holding every part's geometry in the parent's frame, or null when the geometries cannot be merged. */
function merge(meshes: readonly THREE.Mesh[]): THREE.Mesh | null {
    const geometries = meshes.map(mesh => {
        mesh.updateMatrix();
        return mesh.geometry.clone().applyMatrix4(mesh.matrix);
    });
    const geometry = mergeGeometries(geometries, false);
    for (const part of geometries) part.dispose();
    if (geometry === null) return null;
    const first = meshes[0]!;
    const merged = new THREE.Mesh(geometry, first.material);
    merged.name = first.name;
    merged.castShadow = first.castShadow;
    merged.receiveShadow = first.receiveShadow;
    merged.renderOrder = first.renderOrder;
    merged.layers.mask = first.layers.mask;
    merged.frustumCulled = first.frustumCulled;
    return merged;
}
