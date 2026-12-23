// External
import * as THREE from 'three';

// Ours
import { estop_face, rocker_face } from './power_rocker';
import { build_dial, DIAL_SPINDLE } from './panel_dial';

/** The mesh names of the LIGHT and PAUSE push buttons. */
export const LIGHT = 'work_light';
export const PAUSE = 'pause';

/** Outer size of the operator box, in metres: width, height, depth. */
export const DIAL_WIDTH = .142;
export const PANEL_SIZE = { w: 0.375, h: 0.115, d: 0.04 } as const;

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

/** A flush industrial push button on a black bezel: a yellow LIGHT or a blue PAUSE. */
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
    for (const part of [bezel, ring, cap]) { part.rotation.x = Math.PI / 2; part.name = name; part.userData.tag = `button:${name}`; }
    if (name === LIGHT) {
        const bulb = new THREE.Mesh(new THREE.TorusGeometry(.004, .0008, 6, 20), new THREE.MeshBasicMaterial({ color: 0x39290e }));
        const base = new THREE.Mesh(new THREE.BoxGeometry(.005, .0014, .001), bulb.material);
        bulb.position.set(0, .001, .011);
        base.position.set(0, -.005, .011);
        for (const mark of [bulb, base]) { mark.name = name; mark.userData.tag = 'button:work_light'; group.add(mark); }
        cap.userData.light_cap = true;
    }
    group.add(bezel, ring, cap);
    return group;
}

/**
 * The operator box of a machine: a grey enclosure with a yellow LIGHT, a blue PAUSE, the power rocker and an emergency stop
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
    // 0.064, feed dial 0.052, spindle dial 0.052, e-stop collar 0.06, with a 0.014 gap and a margin of 0.016 at both ends; the leftover width is shared as extra gap.
    const widths = [0.029, 0.029, 0.064, 0.052, 0.052, 0.06];
    const gap = (w - 2 * 0.016 - widths.reduce((sum, value) => sum + value, 0)) / (widths.length - 1);
    const centres: number[] = [];
    let cursor = -w / 2 + 0.016;
    for (const width of widths) { centres.push(cursor + width / 2); cursor += width + gap; }
    const [start_x, stop_x, rocker_x, dial_x, spindle_x, estop_x] = centres as [number, number, number, number, number, number];
    place(push_button(0xffce53, LIGHT, false), start_x, 0.014);
    place(push_button(0x357fc0, PAUSE, false), stop_x, 0.014);
    place(rocker_face(is_on), rocker_x, 0.014, -0.007);
    place(build_dial(), dial_x, 0.004, 0);
    const spindle_dial = build_dial(DIAL_SPINDLE);
    spindle_dial.traverse(node => { if (node.name === 'dial_confirmed') node.visible = false; });
    place(spindle_dial, spindle_x, 0.004, 0);
    place(estop_face(), estop_x, 0.0, 0);
    // The green power light above the rocker: dark when the machine is off, glowing when it is on.
    const led = new THREE.Mesh(new THREE.CylinderGeometry(0.005, 0.005, 0.004, 16), new THREE.MeshStandardMaterial({
        color: is_on ? 0x6bff9a : 0x123a1f, emissive: is_on ? 0x35ff7a : 0x000000, emissiveIntensity: is_on ? 2 : 0, roughness: 0.3,
    }));
    led.rotation.x = Math.PI / 2;
    led.name = 'power_led';
    place(led, rocker_x, 0.048, 0.002);
    for (const [text, x] of [['LIGHT', start_x], ['PAUSE', stop_x], ['POWER', rocker_x], ['FEED', dial_x], ['SPINDLE', spindle_x]] as const) {
        const mark = legend(text, 0.027);
        if (mark !== null) { mark.name = `legend:${text}`;
            if (text === 'LIGHT' || text === 'PAUSE' || text === 'POWER') mark.userData.tag = 'button:' + (text === 'LIGHT' ? LIGHT : text.toLowerCase());
            mark.position.set(x, -0.03, d + 0.0006); group.add(mark); }
    }
    return group;
}

/** Names whose parts a machine with its own front panel already has: buttons, rocker, emergency stop and their legends. */
const DUPLICATES = new Set([LIGHT, PAUSE, 'power', 'estop', 'power_led', 'legend:LIGHT', 'legend:PAUSE', 'legend:POWER']);

/**
 * Shrinks the operator box to the two override dials for a machine whose model has its own power, function buttons and
 * emergency stop: those stay where the model draws them, and the dials (which no model draws) sit on a compact box.
 */
export function keep_dials_only(panel: THREE.Object3D): void {
    const { w } = PANEL_SIZE;
    const spacing = 0.036;
    const at = new Map<string, number>([['dial:feed', -spacing], ['dial:spindle', spacing]]);
    for (const child of [...panel.children]) {
        let is_duplicate = false;
        child.traverse(node => { if (DUPLICATES.has(node.name)) is_duplicate = true; });
        const dial = child.userData.dial as string | undefined;
        if (dial !== undefined) { child.position.x = at.get(dial) ?? 0; continue; }
        if (child.name === 'legend:FEED') { child.position.x = -spacing; continue; }
        if (child.name === 'legend:SPINDLE') { child.position.x = spacing; continue; }
        if (child.name === 'panel_box') { child.scale.x = DIAL_WIDTH / w; continue; }
        if (child.getObjectByName(LIGHT)) { child.position.set(0, .037, PANEL_SIZE.d); continue; }
        if (is_duplicate) { child.visible = false; continue; }
        // Screws and anything else follow the narrower box.
        child.position.x = Math.sign(child.position.x) * (spacing + 0.035 - 0.006);
    }
}
