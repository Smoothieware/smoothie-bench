import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import type { Item, ShopEntry } from '@shared-types/generated';
import { WorkBeds } from '../three/workshop/work_beds';
import { build_hold_marks } from '../three/workshop/tool_rail';
import { guide_filament } from '../three/workshop/filament_guide';

describe('mounted work in Machine View', () => {
    it('keeps the entire tape footprint beneath the blank', () => {
        const tape = new THREE.Box3().setFromObject(build_hold_marks('taped', [100, 100, 20]));
        expect(tape.max.y).toBeCloseTo(-0.01);
        expect(tape.max.z).toBeLessThan(0.05);
        expect(tape.min.z).toBeGreaterThan(-0.05);
    });

    it('translates and rotates every work area mount without moving a carried item', () => {
        const host = new THREE.Group(), group = new THREE.Group();
        const bed = { centre: { x_mm: 0, y_mm: 0 }, top_m: 0, rotation: [0, 0, 0, 1] };
        host.userData.bed = bed;
        const item = { item_id: 'clamp', state: {}, location: { on_machine: { machine: 'mill',
            mount: { work_area: { x_mm: 70, y_mm: 50, yaw_deg: 0 } } } } } as Item;
        const entry = { size_mm: [100, 100, 20] } as ShopEntry;
        const beds = new WorkBeds(new Map([['mill', host], ['clamp', group]]), () => entry, id => id === 'clamp' ? item : undefined);
        beds.follow(() => false);
        expect(group.position.x).toBeCloseTo(0.02);
        bed.centre.x_mm = 35;
        bed.rotation = [0, Math.SQRT1_2, 0, Math.SQRT1_2];
        beds.follow(() => true);
        expect(group.position.x).toBeCloseTo(0.02);
        beds.follow(() => false);
        expect(group.position.x).toBeCloseTo(0.035);
        expect(group.position.z).toBeCloseTo(-0.02);
    });

    it('feeds one fitted spool into the moving head', () => {
        const machine = new THREE.Group(), supply = new THREE.Group(), tip = new THREE.Group(), reel = new THREE.Group();
        reel.name = 'spin:extruder';
        reel.add(new THREE.Mesh(new THREE.CylinderGeometry(90, 90, 5)));
        tip.name = 'tool_tip:hotend';
        machine.add(reel, tip);
        supply.add(new THREE.Group());
        guide_filament(machine, supply);
        const guide = supply.getObjectByName('filament_guide');
        expect(supply.children.filter(child => child.visible)).toEqual([guide]);
        tip.position.x = 0.1;
        guide_filament(machine, supply);
        expect(guide?.userData.end.x).toBeCloseTo(0.1);
        expect(supply.children).toHaveLength(2);
    });
});
