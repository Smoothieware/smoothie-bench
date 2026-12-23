// External
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';

// Ours
import type { Workshop } from '@shared-types/generated';
import { Juice } from '../three/workshop/juice';
import { build_parcel_visual } from '../three/workshop/parcel';
import { AWAY_MS, FOLD_MS, UnboxExit } from '../three/workshop/unbox_exit';

describe('contents leaving an opened parcel', () => {
    const setup = (reduced = false) => {
        const scene = new THREE.Scene();
        const room = new THREE.Group();
        scene.add(room);
        const box = new THREE.Group();
        box.add(build_parcel_visual({ item_id: 'p1', catalogue_id: 'parcel_small', size_mm: [300, 250, 200], mass_g: 2000, contents: 1 }));
        box.position.set(0, 0.1, 0);
        room.add(box);
        const meshes = new Map<string, THREE.Object3D>([['p1', box]]);
        const focused: string[] = [];
        const juice = new Juice(scene);
        const exit = new UnboxExit({ settle: group => juice.cancel_drop(group), scene: () => scene, height: id => (id === 'm1' ? 0.15 : 0.2), is_held: () => false, is_reduced_motion: () => reduced, focus: id => focused.push(id) });
        const machine = (): THREE.Group => { const group = new THREE.Group(); group.position.set(1, 0.5, 0); room.add(group); return group; };
        return { scene, room, box, meshes, exit, machine, focused, juice };
    };
    const unpacked = { items: { m1: {} } } as unknown as Workshop;

    /** Steps the exit frame by frame (16 ms) from `t` for `ms`; returns the new time. */
    const run = (exit: UnboxExit, meshes: Map<string, THREE.Object3D>, t: number, ms: number): number => { for (let elapsed = 0; elapsed < ms; elapsed += 16) { t += 16; exit.step(t, meshes); } return t; };

    it('rises clear of the box before the box folds, and carries on mid-air when the room is rebuilt', () => {
        const { scene, box, meshes, exit, machine, focused } = setup();
        exit.take('p1', meshes, [300, 250, 200]);
        expect(box.parent).toBe(scene); // out of the room, so a rebuild cannot dispose it
        expect(meshes.has('p1')).toBe(false);
        meshes.set('m1', machine());
        exit.after_sync(unpacked, meshes);
        expect(focused).toEqual(['m1']);
        let t = performance.now();
        exit.step(t, meshes);
        const start = meshes.get('m1')!.getWorldPosition(new THREE.Vector3());
        expect(start.x).toBeCloseTo(0);
        expect(start.y).toBeLessThan(0.2); // inside the box
        t = run(exit, meshes, t, 200);
        expect(box.matrixAutoUpdate).toBe(true); // not folding while the machine is still in it
        expect(box.getObjectByName('fill')!.visible).toBe(true);
        t = run(exit, meshes, t, 400);
        const mid = meshes.get('m1')!.getWorldPosition(new THREE.Vector3());
        meshes.set('m1', machine()); // the definition arrived: a new mesh at the destination
        exit.after_sync(unpacked, meshes);
        exit.step(t, meshes);
        expect(meshes.get('m1')!.getWorldPosition(new THREE.Vector3()).distanceTo(mid)).toBeLessThan(1e-6);
        t = run(exit, meshes, t, 1900);
        expect(meshes.get('m1')!.position.toArray()).toEqual([1, 0.5, 0]);
        expect(box.matrixAutoUpdate).toBe(false); // folding now
        expect(box.getObjectByName('fill')!.visible).toBe(false);
        run(exit, meshes, t, FOLD_MS + AWAY_MS + 50);
        expect(box.parent).toBeNull();
        expect(exit.is_busy).toBe(false);
    });

    it('slows down over a stalled frame instead of skipping the flight', () => {
        const { meshes, exit, machine } = setup();
        exit.take('p1', meshes, [300, 250, 200]);
        meshes.set('m1', machine());
        exit.after_sync(unpacked, meshes);
        const t = performance.now();
        exit.step(t, meshes);
        exit.step(t + 3000, meshes); // shaders compiling: one frame took three seconds
        expect(meshes.get('m1')!.getWorldPosition(new THREE.Vector3()).y).toBeLessThan(0.2); // still about to leave the box
    });

    it('keeps a machine hidden in the box until its model replaces the see-through placeholder', () => {
        const { box, meshes, exit, machine } = setup();
        exit.take('p1', meshes, [300, 250, 200]);
        const placeholder = machine();
        const ghost = new THREE.Group(); ghost.name = 'visual:machine'; placeholder.add(ghost);
        meshes.set('m1', placeholder);
        exit.after_sync(unpacked, meshes);
        let t = run(exit, meshes, performance.now(), 1000);
        expect(placeholder.visible).toBe(false);
        expect(placeholder.position.toArray()).toEqual([1, 0.5, 0]); // not flying yet
        expect(box.matrixAutoUpdate).toBe(true); // and the box waits for it
        const dressed = machine(); // the definition arrived: the room rebuilt it with the model
        meshes.set('m1', dressed);
        exit.after_sync(unpacked, meshes);
        t = run(exit, meshes, t, 100);
        expect(dressed.visible).toBe(true);
        expect(dressed.getWorldPosition(new THREE.Vector3()).x).toBeLessThan(0.1); // leaving the box now
        run(exit, meshes, t, 2000 + FOLD_MS + AWAY_MS);
        expect(exit.is_busy).toBe(false);
    });

    it('lands a thing on its own place, not where its drop-in effect had lifted it', () => {
        const room = new THREE.Scene();
        const juice = new Juice(room);
        const exit = new UnboxExit({ settle: group => juice.cancel_drop(group), scene: () => room, height: () => 0.15, is_held: () => false, is_reduced_motion: () => false, focus: () => undefined });
        const box = new THREE.Group(); box.position.set(0, 0.1, 0); room.add(box);
        const meshes = new Map<string, THREE.Object3D>([['p1', box]]);
        exit.take('p1', meshes, [300, 250, 200]);
        const thing = new THREE.Group(); thing.position.set(1, 0.5, 0); room.add(thing); meshes.set('m1', thing);
        juice.drop_in(thing); // the room lets every new thing fall in, just before the flight starts
        exit.after_sync({ items: { m1: {} } } as unknown as Workshop, meshes);
        juice.step();
        let now = performance.now();
        for (let frame = 0; frame < 600; frame += 1) exit.step(now += 16, meshes);
        expect(thing.position.y).toBeCloseTo(0.5);
    });

    it('puts the sealed parcel back when the bench refuses the unpack', () => {
        const { box, meshes, exit, room } = setup();
        exit.take('p1', meshes, [300, 250, 200]);
        const sealed = new THREE.Group(); room.add(sealed); meshes.set('p1', sealed);
        exit.after_sync({ items: { p1: {} } } as unknown as Workshop, meshes);
        expect(sealed.visible).toBe(false);
        exit.refused(meshes, 'p1');
        expect(sealed.visible).toBe(true);
        expect(box.parent).toBeNull();
        expect(exit.is_busy).toBe(false);
    });

    it('does nothing with reduced motion: the room rebuild takes the box away and things appear in place', () => {
        const { box, meshes, exit, room } = setup(true);
        exit.take('p1', meshes, [300, 250, 200]);
        expect(box.parent).toBe(room);
        expect(exit.is_busy).toBe(false);
    });
});
