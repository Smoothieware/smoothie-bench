// External
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';

// Ours
import type { KinematicTreeDefinition, VisualDefinition } from '@shared-types/generated';
import { saved_equipment } from '../three/workshop/saved_equipment';
import { mount_equipment } from '../three/workshop/wall_equipment';
import type { BenchFrame } from '../three/workshop/workshop_layout';

/** Synthetic backer, mill and stand in room coordinates. */
function fixture() {
    const room = new THREE.Group();
    const group = new THREE.Group();
    room.add(group);
    const frame: BenchFrame = {
        slot_id: 'mill', left_x: -1.5, width: 3, depth: 1.4, height: 0.8, wall_columns: 0, wall_rows: 0,
        drawer_count: 0, drawer_inner_mm: [], leg_m: 0.08,
    };
    const equipment = new THREE.Group();
    const board = new THREE.Mesh(new THREE.BoxGeometry(460, 18, 360));
    board.position.set(-900, 600, 400);
    board.userData.tag = 'wall';
    equipment.add(board);
    return { equipment, group, room, frames: [frame], size: [1400, 1000, 1800] as const, occupied: [] as THREE.Box3[] };
}

describe('machine wall equipment', () => {
    it('sits against the rear wall, clear of the mill, even when the mill turns', () => {
        const setup = fixture();
        mount_equipment(setup);
        setup.group.rotation.y = Math.PI;
        setup.room.updateMatrixWorld(true);
        const box = new THREE.Box3().setFromObject(setup.equipment);
        expect(box.min.z).toBeCloseTo(-0.779);
        expect(box.max.x).toBeLessThan(-0.7);
        expect(box.getCenter(new THREE.Vector3()).y).toBeCloseTo(1.55);
        setup.equipment.removeFromParent();
        mount_equipment({ ...setup, occupied: [] });
        setup.room.updateMatrixWorld(true);
        const rebuilt = new THREE.Box3().setFromObject(setup.equipment);
        expect(rebuilt.min.distanceTo(box.min)).toBeLessThan(0.00001);
    });

    it('selects the other side for a second panel and places both on the pegboard', () => {
        const setup = fixture();
        setup.frames[0]!.wall_columns = 30;
        mount_equipment(setup);
        const second = fixture().equipment;
        mount_equipment({ ...setup, equipment: second });
        setup.room.updateMatrixWorld(true);
        expect(new THREE.Box3().setFromObject(second).min.x).toBeGreaterThan(0.7);
        for (const panel of [setup.equipment, second]) {
            expect(new THREE.Box3().setFromObject(panel).min.z).toBeCloseTo(-0.689);
        }
    });
});

describe('delivered mill controls', () => {
    it.each([75, 80])('moves the original %i-part cabinet and drive without editing the saved tree', count => {
        const visual: VisualDefinition[] = Array.from({ length: count+11 }, () => ({
            shape: { sphere: { radius: 1 } }, material_name: null, color: [0,0,0,1],
            offset: { translation: [0,0,0], rotation_euler_deg: [0,0,0] },
        }));
        const tree: KinematicTreeDefinition = { root: 'frame', joints: [], links: [{
            link_id: 'frame', visual, parent_joint: null, collision: [], attachments: [],
            origin: { translation: [0,0,0], rotation_euler_deg: [0,0,0] },
        }] };
        visual[0]!.shape = { box: { size: [170,240,6] } };
        expect(saved_equipment(tree)).toBe(tree);
        for (const index of [1,2]) visual[index]!.shape = { box: { size: [6,240,70] } };
        visual[3]!.shape = { box: { size: [170,6,70] } };
        visual[4]!.shape = { box: { size: [170,6,90] } };
        visual[count-4]!.shape = { box: { size: [54,40,54] } };
        visual[count-1]!.shape = { sphere: { radius: 17 } };
        visual[count]!.shape = { box: { size: [130,120,190] } };
        visual[count+1]!.shape = { box: { size: [100,4,60] } };
        visual[count+2]!.shape = { box: { size: [70,2,24] } };
        visual[count+10]!.shape = { box: { size: [132,6,3] } };
        const upgraded = saved_equipment(tree);
        expect(upgraded.links[0]!.visual).toHaveLength(0);
        expect(upgraded.links[1]!.visual).toHaveLength(count+12);
        expect(tree.links[0]!.visual).toHaveLength(count+11);
        expect(saved_equipment(upgraded)).toBe(upgraded);
    });
});
