// External
import * as THREE from 'three';

// Ours
import { extrude, rbox } from '../models/kit';

/**
 * The tools the player holds while opening parcels, drawn in 3D and held on the box instead of a cursor.
 * The knife is an 18 mm snap-off utility knife: yellow body with black rubber grip panels, a steel nose track, a
 * ribbed slider, a scored blade with its angled point, and the snap-off cap at the back. Its blade point is at the
 * origin, the edge along -y, the handle running back along +x.
 */

function standard(color: number, roughness: number, metalness = 0): THREE.MeshStandardMaterial {
    const material = new THREE.MeshStandardMaterial({ color, roughness, metalness });
    return material;
}

function add(parent: THREE.Object3D, geometry: THREE.BufferGeometry, material: THREE.Material, x: number, y: number, z: number, name = 'part'): THREE.Mesh {
    const made = new THREE.Mesh(geometry, material);
    made.position.set(x, y, z);
    made.name = name;
    made.castShadow = true;
    parent.add(made);
    return made;
}

/** Blade exposed past the nose, in metres. */
export const BLADE_OUT = 0.026;

export function build_utility_knife(): THREE.Group {
    const knife = new THREE.Group();
    knife.name = 'tool:knife';
    const yellow = standard(0xf0b419, 0.42);
    const rubber = standard(0x1b1c1e, 0.85);
    const steel = standard(0xc9ced3, 0.28, 0.92);
    const blade_steel = standard(0xdfe3e7, 0.18, 1);
    const dark = standard(0x2a2c2f, 0.5, 0.4);
    const length = 0.142, height = 0.025, width = 0.018;
    const nose = BLADE_OUT;
    const body_x = nose + length / 2;
    const body_y = 0.0085;
    // Body, slightly fatter at the grip.
    add(knife, rbox(length, height, width, 0.006), yellow, body_x, body_y, 0, 'body');
    for (const z of [1, -1]) {
        const panel = add(knife, rbox(length * 0.55, height * 0.72, 0.002, 0.004), rubber, nose + length * 0.62, body_y - 0.001, z * (width / 2 + 0.0004), 'grip');
        panel.scale.z = 1;
        for (let rib = 0; rib < 9; rib += 1) add(knife, new THREE.BoxGeometry(0.0018, height * 0.55, 0.0012), rubber, nose + length * 0.42 + rib * 0.0085, body_y - 0.001, z * (width / 2 + 0.0014), 'grip_rib');
    }
    // Steel track over the nose, and the blade channel slot.
    add(knife, new THREE.BoxGeometry(0.05, height * 0.86, width + 0.0016), steel, nose + 0.024, body_y, 0, 'nose_track');
    add(knife, new THREE.BoxGeometry(0.004, 0.003, width + 0.0018), dark, nose + 0.0015, body_y - height * 0.38, 0, 'lip');
    // Slider with ribs on top.
    add(knife, rbox(0.026, 0.006, 0.012, 0.002), rubber, nose + 0.072, body_y + height / 2 + 0.002, 0, 'slider');
    for (let rib = 0; rib < 6; rib += 1) add(knife, new THREE.BoxGeometry(0.0016, 0.0016, 0.012), dark, nose + 0.062 + rib * 0.004, body_y + height / 2 + 0.0055, 0, 'slider_rib');
    // Snap-off end cap with its slot.
    add(knife, rbox(0.014, height * 0.9, width * 1.02, 0.004), rubber, nose + length - 0.004, body_y, 0, 'end_cap');
    add(knife, new THREE.BoxGeometry(0.002, height * 0.5, width * 1.06), dark, nose + length - 0.007, body_y, 0, 'cap_slot');
    // Blade: an 18 mm parallelogram with the edge along y = 0 and the point at the origin.
    const tall = 0.018, slant = tall / Math.tan((58 * Math.PI) / 180);
    const blade_len = nose + 0.05;
    const outline: Array<[number, number]> = [[0, 0], [blade_len, 0], [blade_len + slant, tall], [slant, tall]];
    const blade = add(knife, extrude(outline, 0.0005), blade_steel, 0, 0, -0.00025, 'blade');
    blade.castShadow = false;
    // The ground edge catches light: a thin brighter band.
    add(knife, new THREE.BoxGeometry(nose, 0.0016, 0.0007), standard(0xf5f7f9, 0.08, 1), nose / 2 + 0.001, 0.0008, 0, 'edge');
    // Score lines, parallel to the point, every 9 mm.
    const score = standard(0x7c8288, 0.4, 0.8);
    for (let k = 1; k * 0.009 < nose; k += 1) {
        const line = add(knife, new THREE.BoxGeometry(0.0004, tall / Math.sin((58 * Math.PI) / 180), 0.0007), score, k * 0.009 + slant / 2, tall / 2, 0, 'score');
        line.rotation.z = -(Math.PI / 2 - (58 * Math.PI) / 180);
    }
    knife.userData.tool = 'knife';
    return knife;
}

/** A hand screwdriver with a cross point: tip at the origin, shaft up +y, red and yellow fluted handle. */
export function build_screwdriver(): THREE.Group {
    const driver = new THREE.Group();
    driver.name = 'tool:driver';
    const steel = standard(0xc9ced3, 0.25, 0.95);
    const red = standard(0xc6282b, 0.38);
    const yellow = standard(0xf0b419, 0.42);
    add(driver, new THREE.ConeGeometry(0.003, 0.008, 4).rotateX(Math.PI), steel, 0, 0.004, 0, 'tip');
    add(driver, new THREE.CylinderGeometry(0.003, 0.003, 0.09, 12), steel, 0, 0.053, 0, 'shaft');
    add(driver, new THREE.CylinderGeometry(0.014, 0.012, 0.1, 10), red, 0, 0.145, 0, 'handle');
    for (let flute = 0; flute < 10; flute += 1) {
        const a = (flute / 10) * Math.PI * 2;
        add(driver, new THREE.BoxGeometry(0.004, 0.07, 0.003), yellow, Math.cos(a) * 0.0135, 0.15, Math.sin(a) * 0.0135, 'flute').rotation.y = -a;
    }
    add(driver, new THREE.SphereGeometry(0.013, 14, 8, 0, Math.PI * 2, 0, Math.PI / 2), red, 0, 0.195, 0, 'butt');
    driver.userData.tool = 'driver';
    return driver;
}
