// External
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';

// Ours
import { Mechanisms } from '../three/workshop/mechanisms';
import { build_model } from '../three/workshop/models/registry';

const visual = { shape: 'vise', color: '#4f6d8f', accent: '#ffffff' };

/** Read the actual world-space inner faces, including any model fitting. */
function faces(model: THREE.Group): number[] {
    model.updateMatrixWorld(true);
    const plates: THREE.Box3[] = [];
    model.traverse(node => {
        if (node.name === 'contact') plates.push(new THREE.Box3().setFromObject(node));
    });
    expect(plates).toHaveLength(2);
    plates.sort((a, b) => a.min.x - b.min.x);
    return [plates[0]!.max.x, plates[1]!.min.x];
}

describe('shop controls', () => {
    it('retracts a ballpoint on press and holds it there after the spring returns', () => {
        const model = build_model({id:'pen_ballpoint_pen',name:'Ballpoint pen',size_mm:[150,12,12],visual})!;
        const controls = new Mechanisms();
        const items = new Map([['pen',model]]);
        controls.pose('pen',model);
        const nib = model.getObjectByName('nib')!;
        const button = model.getObjectByName('button')!;
        controls.activate('pen','button');
        for (let frame=0;frame<4;frame++) controls.step(items,true);
        expect(button.position.x).toBe(0);
        expect(nib.position.x).toBeLessThan(-4);
        controls.activate('pen','button');
        controls.step(items,true);
        expect(nib.position.x).toBe(0);
    });

    it.each([8,12,16,24])('indexes one pocket and reverses the %s mm tape feeder', width => {
        const model = build_model({
            id: 'pnp_feeder_tape_feeder_' + width + '_mm', name: 'Tape feeder ' + width + ' mm',
            size_mm: [120,width === 24 ? 38 : 30,50], visual,
        })!;
        const controls = new Mechanisms();
        const items = new Map([['feeder',model]]);
        controls.pose('feeder',model);
        const tape = model.getObjectByName('carrier_tape')!;
        const start = tape.getWorldPosition(new THREE.Vector3()).x;
        controls.activate('feeder','advance_wheel');
        controls.step(items,true);
        const delta = tape.getWorldPosition(new THREE.Vector3()).x - start;
        expect(delta).toBeCloseTo(width === 8 ? 0.004 : 0.008,6);
        controls.activate('feeder','advance_wheel',true);
        controls.step(items,true);
        expect(tape.getWorldPosition(new THREE.Vector3()).x).toBeCloseTo(start,6);
    });

    it('releases both locking jaws and closes them from either grip', () => {
        const model = build_model({ id: 'hand_tool_locking_pliers', name: 'Locking pliers', size_mm: [225,65,21], visual })!;
        const controls = new Mechanisms();
        const items = new Map([['pliers',model]]);
        controls.pose('pliers',model);
        for (const handle of ['upper_jaw','lower_jaw']) {
            const upper = model.getObjectByName('upper_jaw')!;
            const lower = model.getObjectByName('lower_jaw')!;
            expect(controls.activate('pliers','release_lever')).toBe(true);
            controls.step(items,true);
            expect(upper.rotation.z).toBeGreaterThan(0);
            expect(lower.rotation.z).toBeCloseTo(-upper.rotation.z);
            expect(controls.activate('pliers','release_lever')).toBe(true);
            controls.step(items,true);
            expect(upper.rotation.z).toBeGreaterThan(0);
            expect(controls.activate('pliers',handle)).toBe(true);
            controls.step(items,true);
            expect(upper.rotation.z).toBe(0);
            expect(lower.rotation.z).toBe(0);
        }
    });

    it.each(['100 mm', 'self-centring 100 mm'])('closes the %s vise without crossing its faces', name => {
        const build = (): THREE.Group => build_model({ id: 'vise_machine_100_mm', name, size_mm: [250, 120, 80], visual })!;
        const group = build();
        const controls = new Mechanisms();
        const items = new Map([['vise', group]]);
        controls.pose('vise', group);
        const initial = faces(group);
        const hub = group.getObjectByName('hub')!.getWorldPosition(new THREE.Vector3());
        const ray = new THREE.Raycaster(hub.clone().add(new THREE.Vector3(1, 0, 0)), new THREE.Vector3(-1, 0, 0));
        expect(controls.click('vise', group, ray)).toBe(true);
        controls.step(items, true);
        const moved = faces(group);
        expect(moved[1]!).toBeLessThan(initial[1]!);
        if (name.startsWith('self')) expect(moved[0]! + moved[1]!).toBeCloseTo(initial[0]! + initial[1]!, 7);
        else expect(moved[0]).toBe(initial[0]);
        expect(controls.activate('vise', 'handle', true)).toBe(true);
        controls.step(items, true);
        expect(faces(group)).toEqual(initial);
        controls.turn('vise', 'handle', 10000);
        controls.step(items, true);
        const closed = faces(group);
        expect(closed[0]).toBeCloseTo(closed[1]!, 7);
        const rebuilt = build();
        items.set('vise', rebuilt);
        controls.pose('vise', rebuilt);
        expect(faces(rebuilt)).toEqual(closed);
        controls.activate('vise', 'handle');
        controls.step(items, true);
        expect(faces(rebuilt)[1]!).toBeGreaterThan(closed[1]!);
        controls.turn('vise', 'handle', -10000);
        controls.step(items, true);
        expect(faces(rebuilt)).toEqual(initial);
    });

    it('keeps the indicated caliper opening and wheel in step with the contact planes', () => {
        const build = (): THREE.Group => build_model({ id: 'caliper_150', name: '150 mm calipers', size_mm: [250,60,15], visual })!;
        const controls = new Mechanisms();
        const group = build();
        controls.pose('tool', group);
        const meshes = new Map([['tool', group]]);
        const wheel = group.getObjectByName('thumb_wheel')!;
        const start = wheel.getWorldPosition(new THREE.Vector3()).x;
        controls.turn('tool', 'thumb_wheel', 35);
        controls.step(meshes, true);
        group.updateMatrixWorld(true);
        const left = new THREE.Box3().setFromObject(group.getObjectByName('fixed_jaw')!);
        const right = new THREE.Box3().setFromObject(group.getObjectByName('moving_jaw')!);
        expect(right.min.x - left.max.x).toBeCloseTo(0.035, 6);
        expect(wheel.getWorldPosition(new THREE.Vector3()).x - start).toBeCloseTo(0.035, 6);
        const rebuilt = build();
        controls.pose('tool', rebuilt);
        meshes.set('tool', rebuilt);
        const slider = rebuilt.getObjectByName('slider')!;
        expect(slider.userData.reading_mm).toBe(35);
        controls.activate('tool', 'slider');
        controls.step(meshes, true);
        expect(slider.userData.reading_mm).toBe(150);
        controls.turn('tool', 'thumb_wheel', -1);
        controls.step(meshes, true);
        expect(slider.userData.reading_mm).toBe(149);
    });

    it('leaves the reel centre open and uses catalogue depth for its axle', () => {
        const reel = build_model({ id: 'spool_filament_pla', name: 'PLA', size_mm: [200,70,200], visual })!;
        const size = new THREE.Box3().setFromObject(reel).getSize(new THREE.Vector3());
        expect(size.x).toBeCloseTo(0.2, 5);
        expect(size.y).toBeCloseTo(0.2, 5);
        expect(size.z).toBeCloseTo(0.07, 5);
        const ray = new THREE.Raycaster(new THREE.Vector3(0,0,1), new THREE.Vector3(0,0,-1));
        expect(ray.intersectObject(reel, true)).toHaveLength(0);
    });
});
