// External
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';

// Ours
import type { MachineDefinition } from '@shared-types/generated';
import { MachineView } from '../three/MachineView';
import { build_rough_machine, dispose_rough } from '../three/workshop/machine_rough';
import { MachineModels } from '../three/workshop/machine_models';

const at = (translation: number[], rotation: number[] = [0, 0, 0]) => ({ translation, rotation_euler_deg: rotation });
const grey = [0.5, 0.5, 0.5, 1];

/** A frame with plain, turned, tagged and see-through parts, and a carriage on a slide carrying a capsule and a prism. */
const definition = {
    machine_id: 'rough_test',
    tools: [], peripherals: [], axes: [], actuators: [], endstops: [], probes: [],
    tree: {
        root: 'frame',
        joints: [{ joint_id: 'z', parent_link: 'frame', kind: 'prismatic', axis_in_parent: [0, 0, 1], value_source: { constant: { value: 0 } }, limits: null, scale: 1, offset: 0 }],
        links: [
            {
                link_id: 'frame', parent_joint: null, origin: at([0, 0, 0]), collision: [], attachments: [],
                visual: [
                    { shape: { box: { size: [400, 300, 20] } }, offset: at([0, 0, 10]), color: grey, material_name: null },
                    { shape: { cylinder: { radius: 20, height: 300 } }, offset: at([150, 0, 170], [90, 0, 0]), color: [0.2, 0.3, 0.8, 1], material_name: null },
                    { shape: { sphere: { radius: 15 } }, offset: at([-150, 100, 40]), color: grey, material_name: null },
                    { shape: { cylinder: { radius: 30, height: 60 } }, offset: at([0, -120, 50]), color: grey, material_name: 'spin:spindle' },
                    { shape: { box: { size: [420, 320, 380] } }, offset: at([0, 0, 190]), color: [0.8, 0.9, 1, 0.2], material_name: null },
                ],
            },
            {
                link_id: 'carriage', parent_joint: 'z', origin: at([0, 0, 200]), collision: [], attachments: [],
                visual: [
                    { shape: { capsule: { radius: 10, height: 80 } }, offset: at([0, 0, 0]), color: grey, material_name: null },
                    { shape: { triangle_prism: { side: 40, height: 30 } }, offset: at([50, 0, 0]), color: grey, material_name: null },
                ],
            },
        ],
    },
} as unknown as MachineDefinition;

/** Triangles drawn under a root. */
function triangles(root: THREE.Object3D): number {
    let count = 0;
    root.traverse(node => { if (node instanceof THREE.Mesh) count += (node.geometry.index?.count ?? node.geometry.getAttribute('position').count) / 3; });
    return count;
}

describe('rough machine models', () => {
    it('stands where the full model stands, with one shared material and far fewer triangles', () => {
        const full = new MachineView(definition, false);
        full.root.updateMatrixWorld(true);
        const full_bounds = new THREE.Box3().setFromObject(full.root);
        const rough = build_rough_machine(definition);
        for (const axis of ['x', 'y', 'z'] as const) {
            expect(Math.abs(rough.bounds.min[axis] - full_bounds.min[axis])).toBeLessThan(0.5);
            expect(Math.abs(rough.bounds.max[axis] - full_bounds.max[axis])).toBeLessThan(0.5);
        }
        const meshes: THREE.Mesh[] = [];
        rough.root.traverse(node => { if (node instanceof THREE.Mesh) meshes.push(node); });
        expect(meshes).toHaveLength(2); // one per link
        expect(new Set(meshes.map(mesh => mesh.material)).size).toBe(1);
        expect(rough.root.getObjectByName('link:carriage')?.matrix.elements[14]).toBe(200);
        expect(triangles(rough.root)).toBeLessThan(triangles(full.root) / 2);
        full.dispose();
        dispose_rough(rough);
    });

    it('swaps the full model in place, keeping its position and the joints heard meanwhile', () => {
        const models = new MachineModels();
        const group = new THREE.Group();
        const placeholder = new THREE.Group();
        placeholder.name = 'visual:machine';
        group.add(placeholder);
        const items = new Map([['m1', group]]);
        const size_of = (): [number, number, number] => [500, 400, 450];
        models.define('m1', definition, true);
        expect(models.has('m1')).toBe(true);
        expect(models.is_full('m1')).toBe(false);
        models.dress(items, size_of);
        const rough_holder = group.children.find(child => child.name === 'model')!;
        expect(rough_holder.getObjectByName('rough:rough_test')).toBeDefined();
        expect(models.set_joints('m1', [12])).toBe(false);
        expect(models.rough_items()).toEqual(['m1']);
        expect(models.upgrade('m1', items, size_of)).toBe(true);
        const holder = group.children.find(child => child.name === 'model')!;
        expect(holder).not.toBe(rough_holder);
        expect(holder.position.distanceTo(rough_holder.position)).toBeLessThan(0.0005);
        expect(holder.getObjectByName('machine:rough_test')).toBeDefined();
        expect(holder.getObjectByName('rough:rough_test')).toBeUndefined();
        expect(models.is_full('m1')).toBe(true);
        expect(models.rough_items()).toEqual([]);
        expect(models.set_joints('m1', [12])).toBe(false); // the full model already aims at the joints heard while rough
        expect(models.upgrade('m1', items, size_of)).toBe(false);
        models.define('m1', definition, true); // a newer definition of a machine shown in full
        expect(models.is_full('m1')).toBe(true);
        expect(models.rough_items()).toEqual([]);
        models.dispose();
    });
});
