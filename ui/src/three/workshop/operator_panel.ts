// External
import * as THREE from 'three';

// Ours
import { estop_face, rocker_face } from './power_rocker';

/** The mesh names of the START and STOP push buttons. */
export const START = 'start';
export const STOP = 'stop';

/** Outer size of the operator box, in metres: width, height, depth. */
export const PANEL_SIZE = { w: 0.27, h: 0.115, d: 0.04 } as const;

function legend(text: string, width: number): THREE.Mesh | null {
    if (typeof document === 'undefined') return null;
    const canvas = document.createElement('canvas');
    canvas.width = 128;
    canvas.height = 32;
    const context = canvas.getContext('2d');
    if (context === null) return null;
    context.fillStyle = '#e9e6dc';
    context.fillRect(0, 0, 128, 32);
    context.fillStyle = '#1b1d21';
    context.font = 'bold 22px sans-serif';
    context.textAlign = 'center';
    context.textBaseline = 'middle';
    context.fillText(text, 64, 17);
    const texture = new THREE.CanvasTexture(canvas);
    texture.colorSpace = THREE.SRGBColorSpace;
    return new THREE.Mesh(new THREE.PlaneGeometry(width, width / 4), new THREE.MeshBasicMaterial({ map: texture }));
}

/** A flush industrial push button on a black bezel: a green START or a red STOP. */
function push_button(color: number, name: string, is_lit: boolean): THREE.Group {
    const group = new THREE.Group();
    const bezel = new THREE.Mesh(new THREE.CylinderGeometry(0.0145, 0.0145, 0.006, 24), new THREE.MeshStandardMaterial({ color: 0x1b1d21, roughness: 0.5 }));
    const ring = new THREE.Mesh(new THREE.CylinderGeometry(0.0125, 0.0125, 0.0085, 24), new THREE.MeshStandardMaterial({ color: 0x8a9096, roughness: 0.35, metalness: 0.8 }));
    const cap = new THREE.Mesh(new THREE.CylinderGeometry(0.0105, 0.0105, 0.0105, 24), new THREE.MeshStandardMaterial({
        color, emissive: is_lit ? color : 0x000000, emissiveIntensity: is_lit ? 0.9 : 0, roughness: 0.3,
    }));
    bezel.position.z = 0.003;
    ring.position.z = 0.0043;
    cap.position.z = 0.0054;
    for (const part of [bezel, ring, cap]) { part.rotation.x = Math.PI / 2; part.name = name; }
    group.add(bezel, ring, cap);
    return group;
}

/**
 * The operator box of a machine: a grey enclosure with a green START, a red STOP, the power rocker and an emergency stop
 * on its yellow plate, each with its legend. The origin is the centre of the back, which faces -z; the front faces +z, so
 * the mount only has to press that back against a surface.
 */
export function build_operator_panel(is_on: boolean): THREE.Group {
    const { w, h, d } = PANEL_SIZE;
    const group = new THREE.Group();
    group.name = 'control_panel';
    const box = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), new THREE.MeshStandardMaterial({ color: 0xc9ccd0, roughness: 0.55, metalness: 0.2 }));
    box.position.z = d / 2;
    box.name = 'panel_box';
    group.add(box);
    for (const sx of [-1, 1]) for (const sy of [-1, 1]) {
        const screw = new THREE.Mesh(new THREE.CylinderGeometry(0.0022, 0.0022, 0.0015, 8), new THREE.MeshStandardMaterial({ color: 0x70767c, metalness: 0.8, roughness: 0.4 }));
        screw.rotation.x = Math.PI / 2;
        screw.position.set(sx * (w / 2 - 0.006), sy * (h / 2 - 0.006), d + 0.0005);
        group.add(screw);
    }
    const place = (item: THREE.Object3D, x: number, y: number, depth_offset = 0): void => { item.position.set(x, y, d + depth_offset); group.add(item); };
    // One row, left to right, laid out from measured widths so that nothing overlaps: bezel 0.029, bezel 0.029, rocker housing
    // 0.064, e-stop collar 0.06, with a 0.014 gap and a margin of 0.016 at both ends; the leftover width is shared as extra gap.
    const widths = [0.029, 0.029, 0.064, 0.06];
    const gap = (w - 2 * 0.016 - widths.reduce((sum, value) => sum + value, 0)) / (widths.length - 1);
    const centres: number[] = [];
    let cursor = -w / 2 + 0.016;
    for (const width of widths) { centres.push(cursor + width / 2); cursor += width + gap; }
    const [start_x, stop_x, rocker_x, estop_x] = centres as [number, number, number, number];
    place(push_button(0x2fbf4f, START, is_on), start_x, 0.014);
    place(push_button(0xd22a20, STOP, false), stop_x, 0.014);
    place(rocker_face(is_on), rocker_x, 0.014, -0.007);
    place(estop_face(), estop_x, 0.0, 0);
    for (const [text, x] of [['START', start_x], ['STOP', stop_x], ['POWER', rocker_x]] as const) {
        const mark = legend(text, 0.027);
        if (mark !== null) { mark.position.set(x, -0.03, d + 0.0006); group.add(mark); }
    }
    return group;
}
