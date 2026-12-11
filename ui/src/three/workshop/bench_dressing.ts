import * as THREE from 'three';

import type { BenchFrame } from './workshop_layout';
import { wall_top_y } from './workshop_layout';
import { WORKSHOP_TUNING } from '../../workshop/tuning';

/** The name plate over a bench's pegboard. */
function plate(text: string): THREE.Mesh {
    const canvas = document.createElement('canvas');
    canvas.width = 512; canvas.height = 80;
    const draw = canvas.getContext('2d');
    if (draw !== null) {
        draw.fillStyle = '#20242b'; draw.fillRect(0, 0, 512, 80);
        draw.fillStyle = '#e8eaed'; draw.font = '40px sans-serif'; draw.textAlign = 'center'; draw.textBaseline = 'middle';
        draw.fillText(text.slice(0, 28), 256, 42);
    }
    return new THREE.Mesh(new THREE.PlaneGeometry(0.46, 0.072), new THREE.MeshBasicMaterial({ map: new THREE.CanvasTexture(canvas) }));
}

/** A name plate and a jointed task lamp for one bench. The lamp glows but casts no light, so it costs nothing to draw. */
export function bench_dressing(frame: BenchFrame, label: string): THREE.Group {
    const group = new THREE.Group();
    group.name = 'dressing';
    const back_z = -frame.depth / 2;
    const name = plate(label);
    name.position.set(frame.left_x + (frame.wall_columns * WORKSHOP_TUNING.wall_pitch_m) / 2, wall_top_y(frame) - 0.09, back_z + 0.02);
    group.add(name);
    const metal = new THREE.MeshStandardMaterial({ color: 0x2c3038, metalness: 0.6, roughness: 0.4 });
    const x = frame.left_x + 0.07;
    const z = back_z + 0.09;
    const base = new THREE.Mesh(new THREE.CylinderGeometry(0.05, 0.055, 0.02, 20), metal);
    base.position.set(x, frame.height + 0.01, z);
    const arm = new THREE.Mesh(new THREE.CylinderGeometry(0.007, 0.007, 0.34, 8), metal);
    arm.position.set(x, frame.height + 0.18, z);
    const fore = new THREE.Mesh(new THREE.CylinderGeometry(0.007, 0.007, 0.2, 8), metal);
    fore.rotation.z = -Math.PI / 2.6;
    fore.position.set(x + 0.088, frame.height + 0.385, z);
    const shade = new THREE.Mesh(new THREE.ConeGeometry(0.055, 0.07, 20, 1, true), metal);
    shade.position.set(x + 0.18, frame.height + 0.405, z);
    const bulb = new THREE.Mesh(new THREE.SphereGeometry(0.022, 12, 8), new THREE.MeshBasicMaterial({ color: 0xfff1c4 }));
    bulb.position.set(x + 0.18, frame.height + 0.385, z);
    group.add(base, arm, fore, shade, bulb);
    return group;
}
