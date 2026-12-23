// External
import * as THREE from 'three';

// Ours
import type { MachineDefinition, Shape } from '@shared-types/generated';
import { KinematicTransforms, transform_matrix } from '../kinematics';
import { PLACEHOLDER_SIZE_MM, linear_rgba } from '../shapes';

/**
 * The rough look of a machine, generated from its own definition: every part where the full model puts it, in its own
 * colour, but each link's shapes merged into one mesh of a few low-poly primitives (8-sided cylinders, 8 x 4 spheres)
 * with one material shared by every rough machine. It costs a few milliseconds where the full model (`MachineView`, its
 * effects and controls) costs a few hundred, so the room shows real machines at once and swaps the full models in
 * during idle time (level-of-detail streaming). It has no moving effects, controls or transparent covers; those come
 * with the full model.
 */

/** Sides of a rough cylinder: 8 keeps the axis-aligned extent exact, so the rough and full bounds match. */
const SIDES = 8;

/** One material for every rough machine, never disposed with a room (`userData.shared`). */
const ROUGH_MATERIAL = new THREE.MeshStandardMaterial({ vertexColors: true, metalness: 0.2, roughness: 0.6 });
ROUGH_MATERIAL.userData.shared = true;

/** Each unit primitive's own box (what the full model's separate meshes are measured by). The 3-sided prism's box is the
 * full model's too: same 3 sides. */
const UNIT_BOX = {
    box: new THREE.Box3(new THREE.Vector3(-0.5, -0.5, -0.5), new THREE.Vector3(0.5, 0.5, 0.5)),
    cylinder: new THREE.Box3(new THREE.Vector3(-1, -1, -0.5), new THREE.Vector3(1, 1, 0.5)),
    sphere: new THREE.Box3(new THREE.Vector3(-1, -1, -1), new THREE.Vector3(1, 1, 1)),
    prism: prism_box(),
} as const;

/** The box of the full model's 3-sided prism of unit radius and height. */
function prism_box(): THREE.Box3 {
    const geometry = new THREE.CylinderGeometry(1, 1, 1, 3).rotateX(-Math.PI / 2);
    geometry.computeBoundingBox();
    const box = geometry.boundingBox?.clone() ?? new THREE.Box3();
    geometry.dispose();
    return box;
}

/** Unit primitives as non-indexed positions and normals; built once. */
interface Template { position: Float32Array; normal: Float32Array }
let templates: { box: Template; cylinder: Template; sphere: Template; prism: Template } | null = null;

/** The rough model: its root (one group per link, named like `MachineView`'s) and the bounds the full model will have. */
export interface RoughMachine { root: THREE.Group; bounds: THREE.Box3; triangles: number }

/**
 * Builds the rough model of a machine at its rest pose (every joint at zero), in machine millimetres, Z up.
 *
 * @param definition The machine definition, with the wall equipment already split off by `saved_equipment`.
 * @returns The rough model.
 */
export function build_rough_machine(definition: MachineDefinition): RoughMachine {
    const poses = new KinematicTransforms(definition.tree).apply([]);
    const root = new THREE.Group();
    root.name = `rough:${definition.machine_id}`;
    root.matrixAutoUpdate = false;
    const bounds = new THREE.Box3();
    const scratch = { normal: new THREE.Matrix3(), point: new THREE.Vector3(), box: new THREE.Box3() };
    let triangles = 0;
    for (const link of definition.tree.links) {
        // The workshop hangs the service panel on the room wall, not on the machine (`MachineModels.define`).
        if (link.link_id === 'wall_equipment') continue;
        const pose = poses.get(link.link_id);
        if (pose === undefined) continue;
        const parts: { template: Template; matrix: THREE.Matrix4; color: THREE.Color }[] = [];
        // Bounds as `Box3.setFromObject` measures the full model: merged parts by their vertices, separate meshes
        // (tagged, transparent or placeholder) by their box corners, then the link box through the link pose. A
        // transparent cover is not drawn rough but still counts, so the rough and full models stand in the same place.
        const link_box = new THREE.Box3();
        for (const visual of link.visual) {
            const placed = place(visual.shape);
            const matrix = transform_matrix(visual.offset).multiply(placed.scale);
            const color = linear_rgba(visual.color);
            const is_separate = placed.is_placeholder || color.opacity < 1 || Boolean(visual.material_name);
            if (is_separate) link_box.union(scratch.box.copy(UNIT_BOX[placed.kind]).applyMatrix4(matrix));
            if (placed.is_placeholder || color.opacity < 1) continue;
            parts.push({ template: placed.template, matrix, color: new THREE.Color(color.r, color.g, color.b) });
        }
        if (parts.length === 0) {
            if (!link_box.isEmpty()) bounds.union(link_box.applyMatrix4(pose));
            continue;
        }
        const count = parts.reduce((sum, part) => sum + part.template.position.length / 3, 0);
        const position = new Float32Array(count * 3);
        const normal = new Float32Array(count * 3);
        const colour = new Float32Array(count * 3);
        let at = 0;
        for (const part of parts) at = write_part(part, { position, normal, colour }, at, scratch);
        const geometry = new THREE.BufferGeometry();
        geometry.setAttribute('position', new THREE.BufferAttribute(position, 3));
        geometry.setAttribute('normal', new THREE.BufferAttribute(normal, 3));
        geometry.setAttribute('color', new THREE.BufferAttribute(colour, 3));
        geometry.computeBoundingBox();
        geometry.computeBoundingSphere();
        // The drawn vertices give the merged parts' box; a separate part's corner box already holds its own vertices.
        bounds.union(link_box.union(geometry.boundingBox ?? new THREE.Box3()).applyMatrix4(pose));
        triangles += count / 3;
        const mesh = new THREE.Mesh(geometry, ROUGH_MATERIAL);
        mesh.name = 'rough';
        mesh.castShadow = mesh.receiveShadow = true;
        mesh.matrixAutoUpdate = false;
        const group = new THREE.Group();
        group.name = `link:${link.link_id}`;
        group.matrixAutoUpdate = false;
        group.matrix.copy(pose);
        group.add(mesh);
        root.add(group);
    }
    root.updateMatrixWorld(true);
    return { root, bounds, triangles };
}

/** Frees a rough model's geometry (the shared material stays). */
export function dispose_rough(rough: RoughMachine): void {
    rough.root.removeFromParent();
    rough.root.traverse(node => { if (node instanceof THREE.Mesh) node.geometry.dispose(); });
}

/** The unit template of a shape and the scale that makes it that shape (same axes as `shape_geometry`). */
function place(shape: Shape): { template: Template; kind: keyof typeof UNIT_BOX; scale: THREE.Matrix4; is_placeholder: boolean } {
    const units = templates ??= build_templates();
    const scale = new THREE.Matrix4();
    if ('box' in shape) return { template: units.box, kind: 'box', scale: scale.makeScale(...shape.box.size), is_placeholder: false };
    if ('cylinder' in shape) return { template: units.cylinder, kind: 'cylinder', scale: scale.makeScale(shape.cylinder.radius, shape.cylinder.radius, shape.cylinder.height), is_placeholder: false };
    if ('sphere' in shape) return { template: units.sphere, kind: 'sphere', scale: scale.makeScale(shape.sphere.radius, shape.sphere.radius, shape.sphere.radius), is_placeholder: false };
    if ('capsule' in shape) {
        const { radius, height } = shape.capsule;
        return { template: units.cylinder, kind: 'cylinder', scale: scale.makeScale(radius, radius, height + 2 * radius), is_placeholder: false };
    }
    if ('triangle_prism' in shape) {
        const radius = shape.triangle_prism.side / Math.sqrt(3);
        return { template: units.prism, kind: 'prism', scale: scale.makeScale(radius, radius, shape.triangle_prism.height), is_placeholder: false };
    }
    return { template: units.box, kind: 'box', scale: scale.makeScale(PLACEHOLDER_SIZE_MM, PLACEHOLDER_SIZE_MM, PLACEHOLDER_SIZE_MM), is_placeholder: true };
}

/** Writes one part's transformed vertices, normals and colour from index `at`; returns the next index. */
function write_part(part: { template: Template; matrix: THREE.Matrix4; color: THREE.Color },
    out: { position: Float32Array; normal: Float32Array; colour: Float32Array }, at: number,
    scratch: { normal: THREE.Matrix3; point: THREE.Vector3 }): number {
    const { position, normal } = part.template;
    scratch.normal.getNormalMatrix(part.matrix);
    for (let i = 0; i < position.length; i += 3, at += 3) {
        scratch.point.set(position[i]!, position[i + 1]!, position[i + 2]!).applyMatrix4(part.matrix);
        out.position[at] = scratch.point.x; out.position[at + 1] = scratch.point.y; out.position[at + 2] = scratch.point.z;
        scratch.point.set(normal[i]!, normal[i + 1]!, normal[i + 2]!).applyMatrix3(scratch.normal).normalize();
        out.normal[at] = scratch.point.x; out.normal[at + 1] = scratch.point.y; out.normal[at + 2] = scratch.point.z;
        out.colour[at] = part.color.r; out.colour[at + 1] = part.color.g; out.colour[at + 2] = part.color.b;
    }
    return at;
}

/** The unit primitives: a 1 mm box, unit-radius cylinders along Z (8 and 3 sides) and a unit sphere. */
function build_templates(): { box: Template; cylinder: Template; sphere: Template; prism: Template } {
    const take = (geometry: THREE.BufferGeometry): Template => {
        const flat = geometry.toNonIndexed();
        geometry.dispose();
        const template = { position: flat.getAttribute('position').array as Float32Array, normal: flat.getAttribute('normal').array as Float32Array };
        flat.dispose();
        return template;
    };
    return {
        box: take(new THREE.BoxGeometry(1, 1, 1)),
        cylinder: take(new THREE.CylinderGeometry(1, 1, 1, SIDES).rotateX(Math.PI / 2)),
        sphere: take(new THREE.SphereGeometry(1, SIDES, SIDES / 2)),
        prism: take(new THREE.CylinderGeometry(1, 1, 1, 3).rotateX(-Math.PI / 2)),
    };
}
