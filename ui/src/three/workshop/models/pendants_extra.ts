// External
import * as THREE from 'three';

// Ours
import { Builder, box, cyl, lathe, mat, rbox, tube } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const re = (r: RegExp) => (s: ModelSource): boolean => r.test(s.id);

function button_grid(b: Builder, x0: number, z0: number, cols: number, rows: number, pitch: number, top: number, colour: string, tag: string): void {
    for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) {
        const p = b.pivot(`${tag}_${r}_${c}`, x0 + c * pitch, top, z0 + r * pitch, { kind: 'press', axis: 'y', depth: 0.0012 });
        b.add(rbox(pitch * 0.78, 0.0035, pitch * 0.78, 0.0012), mat(colour, 0.5), 0, 0.0017, 0, 'key', p);
    }
}

function jog_wheel(b: Builder, x: number, z: number, top: number, R: number, name: string): void {
    const wheel = b.pivot(name, x, top, z, { kind: 'spin', axis: 'y', per_click_rad: 0.26 });
    b.add(lathe([[R, 0], [R, R * 0.35], [R * 0.9, R * 0.4], [R * 0.2, R * 0.4]], 40), mat('#2a2d33', 0.5), 0, 0, 0, 'wheel_body', wheel);
    for (let i = 0; i < 36; i++) { const a = (i / 36) * PI * 2; b.add(box(R * 0.05, R * 0.3, R * 0.06), mat('#15171a'), Math.cos(a) * R, R * 0.18, Math.sin(a) * R, 'grip_rib', wheel).rotation.y = -a; }
    b.add(cyl(R * 0.12, R * 0.12, R * 0.12, 12), mat('#c8201a'), R * 0.55, R * 0.45, 0, 'finger_dimple', wheel);
}

function wireless(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    b.add(rbox(w, h * 0.7, d * 0.9, 0.012), mat('#2a2d33', 0.5), 0, y0 + h * 0.35, 0, 'body');
    b.add(box(w * 0.78, 0.002, d * 0.3), mat('screen'), 0, y0 + h * 0.71, -d * 0.2, 'display');
    button_grid(b, -w * 0.3, -d * 0.02, 4, 3, w * 0.2, y0 + h * 0.7, '#d8dadc', 'key');
    jog_wheel(b, 0, d * 0.28, y0 + h * 0.7, w * 0.12, 'jog_wheel');
    b.add(rbox(w * 0.22, h * 0.9, d * 0.5, 0.006), mat('#15171a', 0.5), w * 0.8, y0 + h * 0.45, 0, 'usb_receiver');
    b.add(box(w * 0.1, h * 0.3, d * 0.2), mat('chrome', 0.2, 1), w * 0.8, y0 + h * 1.0, 0, 'usb_plug');
    return b.group;
}

function mpg(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    b.add(rbox(w, h * 0.5, d, 0.01), mat('#c8201a', 0.5), 0, y0 + h * 0.25, 0, 'box');
    jog_wheel(b, 0, 0, y0 + h * 0.5, w * 0.34, 'handwheel');
    const axis = b.pivot('axis_selector', -w * 0.36, y0 + h * 0.5, d * 0.34, { kind: 'detent', axis: 'y', steps: 3, step_rad: 0.8 });
    b.add(cyl(w * 0.07, w * 0.07, h * 0.18, 16), mat('abs_black'), 0, h * 0.09, 0, 'selector_cap', axis);
    b.add(box(w * 0.02, 0.003, w * 0.07), mat('white_plastic'), 0, h * 0.185, -w * 0.03, 'pointer', axis);
    const mult = b.pivot('multiplier_selector', w * 0.36, y0 + h * 0.5, d * 0.34, { kind: 'detent', axis: 'y', steps: 2, step_rad: 0.9 });
    b.add(cyl(w * 0.07, w * 0.07, h * 0.18, 16), mat('abs_black'), 0, h * 0.09, 0, 'selector_cap', mult);
    b.add(box(w * 0.02, 0.003, w * 0.07), mat('white_plastic'), 0, h * 0.185, -w * 0.03, 'pointer', mult);
    const estop = b.pivot('estop', w * 0.36, y0 + h * 0.5, -d * 0.34, { kind: 'press', axis: 'y', depth: 0.006 });
    b.add(cyl(w * 0.09, w * 0.09, h * 0.2, 20), mat('#c8201a', 0.4), 0, h * 0.1, 0, 'estop_head', estop);
    b.add(cyl(w * 0.11, w * 0.11, 0.004, 20), mat('#e8c02a'), w * 0.36, y0 + h * 0.5 + 0.002, -d * 0.34, 'estop_ring');
    b.add(tube([[0, y0 + h * 0.2, d / 2], [0, y0 + h * 0.1, d * 0.8], [w * 0.4, y0 + 0.003, d * 1.1]], 0.003, 24), mat('#15171a', 0.8), 0, 0, 0, 'cable');
    return b.group;
}

function touch(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    b.add(rbox(w, h, d, 0.01), mat('#2a2d33', 0.5), 0, 0, 0, 'tablet_body');
    b.add(box(w * 0.92, 0.001, d * 0.86), mat('screen'), 0, h / 2 + 0.0005, 0, 'display');
    for (let i = 0; i < 6; i++) b.add(box(w * 0.12, 0.0004, d * 0.18), mat('#3a6a9a', 0.4), -w * 0.34 + i * w * 0.136, h / 2 + 0.0012, d * 0.3, 'touch_button');
    for (const s of [-1, 1]) b.add(rbox(w * 0.1, h * 1.4, d * 0.95, 0.005), mat('#15171a', 0.8), s * w * 0.46, 0, 0, 'rubber_grip');
    const estop = b.pivot('estop', w * 0.34, h / 2, -d * 0.3, { kind: 'press', axis: 'y', depth: 0.004 });
    b.add(cyl(0.014, 0.014, 0.012, 18), mat('#c8201a', 0.4), 0, 0.006, 0, 'estop_head', estop);
    b.add(tube([[-w * 0.5, 0, 0], [-w * 0.7, -h * 0.4, d * 0.2], [-w * 0.9, y0, d * 0.5]], 0.0025, 20), mat('#15171a', 0.8), 0, 0, 0, 'cable');
    return b.group;
}

function gamepad(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    b.add(rbox(w * 0.7, h * 0.6, d * 0.5, 0.02), mat('#2a2d33', 0.5), 0, y0 + h * 0.3, 0, 'centre_body');
    for (const s of [-1, 1]) { const g = b.add(rbox(w * 0.2, h * 0.6, d * 0.9, 0.025), mat('#2a2d33', 0.5), s * w * 0.4, y0 + h * 0.3, d * 0.1, 'grip'); g.rotation.z = -s * 0.2; g.rotation.x = 0.25; }
    for (const s of [-1, 1]) { const tr = b.pivot(s < 0 ? 'left_trigger' : 'right_trigger', s * w * 0.3, y0 + h * 0.6, -d * 0.22, { kind: 'hinge', axis: 'x', open_rad: 0, closed_rad: 0.3 }); b.add(rbox(w * 0.14, h * 0.12, d * 0.1, 0.008), mat('#15171a'), 0, 0, 0, 'trigger', tr); }
    const stick = (x: number, z: number, n: string) => { const st = b.pivot(n, x, y0 + h * 0.6, z, { kind: 'detent', axis: 'y', steps: 4, step_rad: 0.4 }); b.add(cyl(w * 0.05, w * 0.07, h * 0.1, 14), mat('#15171a', 0.6), 0, h * 0.05, 0, 'stick', st); };
    stick(-w * 0.2, -d * 0.02, 'left_stick'); stick(w * 0.12, d * 0.14, 'right_stick');
    for (let i = 0; i < 4; i++) { const a = (i / 4) * PI * 2; const p = b.pivot(`face_button_${i}`, w * 0.27 + Math.cos(a) * w * 0.07, y0 + h * 0.6, -d * 0.1 + Math.sin(a) * w * 0.07, { kind: 'press', axis: 'y', depth: 0.0015 }); b.add(cyl(w * 0.035, w * 0.035, 0.004, 14), mat(['#c8201a', '#2a8a4a', '#2a6ac8', '#e8c02a'][i], 0.4), 0, 0.002, 0, 'button', p); }
    b.add(box(w * 0.14, 0.004, w * 0.04), mat('#15171a'), -w * 0.2 + w * 0.0, y0 + h * 0.6 + 0.002, d * 0.14, 'dpad_h'); b.add(box(w * 0.04, 0.004, w * 0.14), mat('#15171a'), -w * 0.2, y0 + h * 0.6 + 0.002, d * 0.14, 'dpad_v');
    b.add(tube([[0, y0 + h * 0.35, -d * 0.25], [0, y0 + h * 0.3, -d * 0.6], [w * 0.2, y0 + 0.003, -d * 1.0]], 0.002, 20), mat('#15171a', 0.8), 0, 0, 0, 'cable');
    return b.group;
}

function holder(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    b.add(rbox(w, 0.012, d, 0.004), mat('#2a2d33', 0.5), 0, y0 + 0.006, 0, 'foot');
    b.add(rbox(w * 0.9, h * 0.8, 0.008, 0.003), mat('#50555c', 0.5, 0.6), 0, y0 + h * 0.45, -d * 0.3, 'back_plate');
    b.add(rbox(w * 0.9, h * 0.22, d * 0.55, 0.004), mat('#2a2d33', 0.5), 0, y0 + h * 0.22, -d * 0.02, 'cradle_shelf');
    b.add(box(w * 0.9, h * 0.08, 0.006), mat('#2a2d33', 0.5), 0, y0 + h * 0.32, d * 0.25, 'lip');
    const hook = b.pivot('cable_hook', w * 0.35, y0 + h * 0.8, -d * 0.25, { kind: 'hinge', axis: 'z', open_rad: -0.6, closed_rad: 0 });
    b.add(tube([[0, 0, 0], [0.012, 0.0, 0], [0.012, -0.012, 0]], 0.003, 12), mat('chrome'), 0, 0, 0, 'hook', hook);
    b.add(rbox(w * 0.5, h * 0.4, d * 0.2, 0.01), mat('#3a6a9a', 0.5), 0, y0 + h * 0.47, d * 0.02, 'resting_pendant');
    return b.group;
}

function accessory(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    const n = source.name.toLowerCase();
    if (n.includes('cable')) { const pts: Array<[number, number, number]> = []; for (let i = 0; i <= 80; i++) { const a = i * 0.45; pts.push([i / 80 * w * 0.5 - w * 0.25, y0 + h * 0.5 + Math.sin(a) * h * 0.3, Math.cos(a) * d * 0.3]); } b.add(tube(pts, 0.003, 400), mat('#15171a', 0.7), 0, 0, 0, 'coil'); b.add(rbox(0.02, 0.012, 0.012, 0.002), mat('#2a2d33'), w * 0.3, y0 + h * 0.5, 0, 'plug_a'); b.add(rbox(0.02, 0.012, 0.012, 0.002), mat('#2a2d33'), -w * 0.3, y0 + h * 0.5, 0, 'plug_b'); return b.group; }
    if (n.includes('batter')) { for (let i = 0; i < 4; i++) { const bt = b.pivot(`battery_${i}`, -w * 0.25 + (i % 2) * w * 0.5, y0 + 0.007, (Math.floor(i / 2) - 0.5) * d * 0.4, { kind: 'spin', axis: 'x', per_click_rad: 0.8 }); b.add(cyl(0.007, 0.007, 0.05, 16), mat('#e8c02a', 0.4, 0.5), 0, 0, 0, 'cell', bt).rotation.z = PI / 2; b.add(cyl(0.0035, 0.0035, 0.003, 10), mat('chrome'), 0.026, 0, 0, 'terminal', bt); } return b.group; }
    b.add(rbox(w, h * 0.5, d, 0.008), mat('#2a2d33', 0.5), 0, y0 + h * 0.25, 0, 'charger_base');
    b.add(box(w * 0.6, 0.002, d * 0.5), mat('#15171a'), 0, y0 + h * 0.51, 0, 'cradle');
    b.add(cyl(0.004, 0.004, 0.002, 10), mat('led_green'), w * 0.38, y0 + h * 0.51, d * 0.38, 'status_led');
    b.add(tube([[-w * 0.5, y0 + h * 0.25, 0], [-w * 0.8, y0 + 0.003, d * 0.2], [-w * 1.1, y0 + 0.003, d * 0.4]], 0.0025, 20), mat('#15171a', 0.8), 0, 0, 0, 'usb_cable');
    return b.group;
}

export const PENDANT_EXTRA_RULES: ModelRule[] = [
    { name: 'pendant_wireless', match: re(/^pendant_wireless/), build: wireless, pose: { az: -28, el: 38, zoom: 1.3 } },
    { name: 'pendant_mpg', match: re(/^pendant_mpg/), build: mpg, pose: { az: -28, el: 34, zoom: 1.2 } },
    { name: 'pendant_touch', match: re(/^pendant_tethered/), build: touch, pose: { az: -24, el: 40, zoom: 1.2 } },
    { name: 'pendant_gamepad', match: re(/^pendant_gamepad/), build: gamepad, pose: { az: -24, el: 36, zoom: 1.2 } },
    { name: 'pendant_holder', match: re(/^pendant_holder/), build: holder, pose: { az: -30, el: 22 } },
    { name: 'pendant_accessory', match: re(/^pendant_accessory_/), build: accessory, pose: { az: -30, el: 34, zoom: 1.2 } },
];
void tube;
