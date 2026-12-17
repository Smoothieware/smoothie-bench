// External
import * as THREE from 'three';

// Ours
import type { Item } from '@shared-types/generated';

/** The mesh name a click or a hover on a power switch reports. */
export const ROCKER = 'power';
/** The mesh name of a machine's own emergency stop. */
export const ESTOP = 'estop';

/** Machines carry their own switch; computers have none, they are only ever shut or open. */
export function has_switch(item: Item): boolean {
    return typeof item.kind !== 'string' && 'machine' in item.kind;
}

/** The rocker alone, centred on its housing and facing +z: tipped and lit green when it is on. */
export function rocker_face(is_on: boolean): THREE.Group {
    const group = new THREE.Group();
    const housing = new THREE.Mesh(new THREE.BoxGeometry(0.064, 0.048, 0.014), new THREE.MeshStandardMaterial({ color: 0xd8d2c4, roughness: 0.6 }));
    const rocker = new THREE.Mesh(new THREE.BoxGeometry(0.046, 0.032, 0.014), new THREE.MeshStandardMaterial({
        color: is_on ? 0x6bff9a : 0x24272b, emissive: is_on ? 0x35d06a : 0x000000, emissiveIntensity: is_on ? 1.4 : 0, roughness: 0.4,
    }));
    housing.position.z = 0.007;
    rocker.position.z = 0.015;
    rocker.rotation.x = is_on ? 0.3 : -0.3;
    housing.name = rocker.name = ROCKER;
    group.add(housing, rocker);
    return group;
}

/** A rocker switch on a machine: dark when off, glowing green when on. */
export function build_power_rocker(size_mm: readonly [number, number, number], is_on: boolean): THREE.Group {
    const [w, d, h] = [size_mm[0] / 1000, size_mm[1] / 1000, size_mm[2] / 1000];
    const group = rocker_face(is_on);
    group.position.set(w / 2 - 0.045, -h / 2 + 0.028, d / 2 + 0.005);
    return group;
}

/** The red mushroom of an emergency stop on its yellow collar, facing +z, its back on z = 0. */
export function estop_face(): THREE.Group {
    const group = new THREE.Group();
    const plate = new THREE.Mesh(new THREE.CylinderGeometry(0.03, 0.03, 0.004, 28), new THREE.MeshStandardMaterial({ color: 0xf0c020, roughness: 0.6 }));
    const barrel = new THREE.Mesh(new THREE.CylinderGeometry(0.0185, 0.0185, 0.016, 24), new THREE.MeshStandardMaterial({ color: 0x1b1d21, roughness: 0.6 }));
    const cap = new THREE.Mesh(new THREE.SphereGeometry(0.0235, 28, 10, 0, Math.PI * 2, 0, Math.PI / 2), new THREE.MeshStandardMaterial({ color: 0xd22a20, roughness: 0.3 }));
    const skirt = new THREE.Mesh(new THREE.CylinderGeometry(0.0235, 0.0235, 0.006, 28), new THREE.MeshStandardMaterial({ color: 0xd22a20, roughness: 0.3 }));
    plate.rotation.x = barrel.rotation.x = cap.rotation.x = skirt.rotation.x = Math.PI / 2;
    plate.position.z = 0.002;
    barrel.position.z = 0.012;
    skirt.position.z = 0.023;
    cap.position.z = 0.026;
    plate.name = barrel.name = cap.name = skirt.name = ESTOP;
    group.add(plate, barrel, skirt, cap);
    return group;
}
