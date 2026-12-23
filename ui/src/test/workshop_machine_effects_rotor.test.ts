import { describe, expect, it } from 'vitest';
import * as THREE from 'three';

import type { MachineDefinition, PeripheralView } from '@shared-types/generated';
import { MachineEffects } from '../three/workshop/machine_effects';
import type { MachineView } from '../three/MachineView';

function effects() {
    const mesh = new THREE.Mesh(new THREE.CylinderGeometry(1, 1, 1), new THREE.MeshStandardMaterial());
    mesh.userData.tag = 'spin:spindle';
    mesh.updateMatrix();
    const group = new THREE.Group();
    group.add(mesh);
    const view = { part_frame: new THREE.Group(), link_group: () => group } as unknown as MachineView;
    const definition = { peripherals: [{ type: 'spindle', peripheral_id: 'spindle' }], tree: { links: [{ link_id: 'a' }], joints: [] } } as unknown as MachineDefinition;
    return new MachineEffects(view, definition);
}

function spindle(value: number, is_on: boolean, target = 0): PeripheralView {
    return { peripheral_id: 'spindle', kind: 'spindle', is_on, value, detail: '', spindle: { target_rpm: target, clockwise: true, cutting_ready: false } };
}

describe('rotor effects', () => {
    it('reaches the rotor when only the speed changes and keeps coasting with is_on false', () => {
        const machine = effects();
        expect(machine.set_peripherals([spindle(3000, true, 3000)], true, 0)).toBe(true);
        expect(machine.set_peripherals([spindle(3000, true, 3000)], true, 0)).toBe(false);
        expect(machine.set_peripherals([spindle(6000, true, 6000)], true, 100_000)).toBe(true);
        machine.set_peripherals([spindle(420, false)], true, 200_000);
        machine.advance(0.016, []);
        expect(machine.is_spinning).toBe(true);
    });
    it('freezes when paused and stays still in reduced motion', () => {
        const machine = effects();
        machine.set_peripherals([spindle(600, true, 600)], true, 0);
        machine.set_peripherals([spindle(600, true, 600)], true, 50_000);
        machine.is_paused = true;
        machine.advance(0.016, []);
        expect(machine.is_spinning).toBe(false);
        machine.is_paused = false;
        machine.is_reduced_motion = true;
        machine.advance(0.016, []);
        expect(machine.is_spinning).toBe(false);
    });
});
