// External
import * as THREE from 'three';

// Ours
import { Builder, box, cyl, lathe, mat, rbox, tube } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const re = (r: RegExp) => (s: ModelSource): boolean => r.test(s.id);

const alu = () => mat('#b4b9be', 0.45, 0.85);
const dark = () => mat('#2a2d33', 0.5, 0.5);
let accent_id = '';
const BRAND: Array<[RegExp, string]> = [[/prusa/, '#e8691e'], [/ultimaker/, '#e8e9ea'], [/haas/, '#e8e9ea'], [/tormach/, '#2a2d33'], [/shapeoko/, '#c8201a'], [/onefinity/, '#2a2d33'], [/shopbot/, '#2a8a4a']];
const blue = () => mat(BRAND.find(([r]) => r.test(accent_id))?.[1] ?? '#2a6ac8', 0.4, 0.4);

/** A square extrusion post. */
function post(b: Builder, x: number, y0: number, z: number, h: number, s: number, name = 'upright'): void {
    b.add(box(s, h, s), alu(), x, y0 + h / 2, z, name);
    b.add(box(s * 0.35, h * 1.001, s * 0.35), dark(), x, y0 + h / 2, z + s * 0.5, 'slot');
}

function rail_x(b: Builder, x0: number, x1: number, y: number, z: number, s: number, name = 'rail'): void {
    b.add(box(Math.abs(x1 - x0), s, s), alu(), (x0 + x1) / 2, y, z, name);
}

function stepper(b: Builder, x: number, y: number, z: number, s: number, parent?: THREE.Object3D): void {
    b.add(rbox(s, s * 0.9, s, s * 0.08), dark(), x, y, z, 'motor', parent);
    b.add(cyl(s * 0.1, s * 0.1, s * 0.35, 10), mat('chrome', 0.2, 1), x, y + s * 0.62, z, 'motor_shaft', parent);
}

function mill(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    accent_id = source.id;
    const id = source.id;
    const y0 = -h / 2;
    const five = /5axis/.test(id);
    const atc = /atc|haas_vf2|tormach/.test(id);
    const hybrid = /hybrid/.test(id);
    b.add(rbox(w, h * 0.12, d, 0.006), mat('#4a4f56', 0.6, 0.5), 0, y0 + h * 0.06, 0, 'base_casting');
    // column
    b.add(rbox(w * 0.34, h * 0.88, d * 0.2, 0.01), mat('#3a6a9a', 0.45, 0.4), 0, y0 + h * 0.56, -d * 0.38, 'column');
    // table on X slide
    const table = b.pivot('table_x', 0, y0 + h * 0.15, d * 0.05, { kind: 'slide', axis: 'x', travel: w * 0.18 });
    b.add(box(w * 0.78, h * 0.05, d * 0.5), mat('#50555c', 0.5, 0.7), 0, h * 0.02, 0, 'saddle', table);
    if (five) {
        const cradle = b.pivot('a_axis', 0, h * 0.075, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.5 });
        table.add(cradle);
        b.add(cyl(d * 0.17, d * 0.17, w * 0.34, 36), mat('#b4b9be', 0.35, 0.9), 0, h * 0.04, 0, 'trunnion_table', cradle).rotation.z = PI / 2;
        for (const s of [-1, 1]) b.add(rbox(w * 0.06, h * 0.12, d * 0.3, 0.004), dark(), s * w * 0.21, h * 0.08, 0, 'trunnion_support', table);
    } else {
        b.add(box(w * 0.7, h * 0.012, d * 0.44), mat('#c0c4c8', 0.3, 0.9), 0, h * 0.06, 0, 'table_top', table);
        for (let i = 0; i < 5; i++) b.add(box(w * 0.7, h * 0.004, d * 0.02), mat('#15171a'), 0, h * 0.067, -d * 0.18 + i * d * 0.09, 't_slot', table);
    }
    // head on Z slide
    const head = b.pivot('head_z', 0, y0 + h * 0.62, -d * 0.2, { kind: 'slide', axis: 'y', travel: h * 0.1 });
    b.add(rbox(w * 0.28, h * 0.3, d * 0.22, 0.008), mat('#3a6a9a', 0.45, 0.4), 0, h * 0.08, 0, 'head_housing', head);
    stepper(b, 0, h * 0.28, 0, w * 0.1, head);
    const spindle = b.pivot('spindle', 0, -h * 0.07, d * 0.02, { kind: 'spin', axis: 'y', per_click_rad: 1.2 });
    head.add(spindle);
    b.add(cyl(w * 0.05, w * 0.05, h * 0.1, 24), mat('chrome', 0.25, 1), 0, h * 0.02, 0, 'spindle_nose', spindle);
    b.add(lathe([[0.006, 0], [0.012, 0], [0.012, h * 0.04], [0.003, h * 0.06]], 16), mat('steel', 0.3, 0.9), 0, -h * 0.07, 0, 'collet_nut', spindle);
    b.add(cyl(0.003, 0.003, h * 0.09, 10), mat('carbide', 0.3, 0.9), 0, -h * 0.095, 0, 'end_mill', spindle);
    if (hybrid) { b.add(box(w * 0.05, h * 0.08, d * 0.05), blue(), w * 0.14, h * 0.04, d * 0.1, 'extruder_hotend', head); b.add(cyl(0.008, 0.008, h * 0.04, 12), mat('brass', 0.3, 0.9), w * 0.14, -h * 0.015, d * 0.1, 'nozzle', head); }
    if (atc) { const car = b.pivot('tool_carousel', w * 0.3, y0 + h * 0.72, -d * 0.2, { kind: 'spin', axis: 'y', per_click_rad: 0.5 }); b.add(cyl(w * 0.1, w * 0.1, h * 0.03, 24), dark(), 0, 0, 0, 'carousel_disc', car); for (let i = 0; i < 8; i++) { const a = (i / 8) * PI * 2; b.add(cyl(0.006, 0.006, h * 0.08, 10), mat('steel', 0.3, 0.9), Math.cos(a) * w * 0.08, -h * 0.04, Math.sin(a) * w * 0.08, 'tool_holder', car); } }
    // splash guard door
    const door = b.pivot('door', -w * 0.4, y0 + h * 0.2, d * 0.46, { kind: 'hinge', axis: 'y', open_rad: -1.6, closed_rad: 0 });
    b.add(box(w * 0.8, h * 0.45, 0.004), mat('glass', 0.05, 0), w * 0.4, h * 0.225, 0, 'door_window', door);
    b.add(box(w * 0.8, 0.012, 0.01), dark(), w * 0.4, h * 0.45, 0, 'door_frame_top', door);
    b.add(rbox(w * 0.18, h * 0.08, 0.03, 0.004), dark(), w * 0.35, y0 + h * 0.08, d * 0.47, 'control_panel');
    return b.group;
}

function router(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    accent_id = source.id;
    const y0 = -h / 2;
    const s = Math.min(w, d) * 0.04;
    for (const sx of [-1, 1]) for (const sz of [-1, 1]) post(b, sx * (w / 2 - s), y0, sz * (d / 2 - s), h * 0.35, s, 'leg');
    b.add(box(w, s, d), alu(), 0, y0 + h * 0.35, 0, 'frame_top');
    b.add(box(w * 0.94, h * 0.04, d * 0.94), mat('#c8a068', 0.8), 0, y0 + h * 0.375, 0, 'spoilboard');
    for (let i = 0; i < 9; i++) b.add(box(w * 0.94, 0.002, 0.004), mat('#15171a'), 0, y0 + h * 0.396, -d * 0.4 + i * d * 0.1, 'slat_groove');
    for (const sx of [-1, 1]) b.add(box(s * 1.5, s * 2, d * 0.98), alu(), sx * (w / 2 - s), y0 + h * 0.4, 0, 'side_rail');
    const gantry = b.pivot('gantry_x', 0, y0 + h * 0.5, 0, { kind: 'slide', axis: 'x', travel: w * 0.3 });
    for (const sz of [-1, 0]) void sz;
    for (const sx of [-1, 1]) b.add(rbox(s * 2.2, h * 0.34, s * 3, 0.004), blue(), sx * w * 0.42, h * 0.02, 0, 'gantry_leg', gantry);
    b.add(box(w * 0.88, s * 2.2, s * 1.4), blue(), 0, h * 0.18, 0, 'gantry_beam', gantry);
    const carriage = b.pivot('carriage_y', 0, h * 0.18, s, { kind: 'slide', axis: 'z', travel: d * 0.25 });
    gantry.add(carriage);
    b.add(rbox(s * 3, s * 3, s, 0.003), dark(), 0, 0, 0, 'y_plate', carriage);
    const z = b.pivot('z_slide', 0, 0, s * 0.6, { kind: 'slide', axis: 'y', travel: h * 0.08 });
    carriage.add(z);
    b.add(rbox(s * 2.2, h * 0.24, s * 1.6, 0.004), blue(), 0, -h * 0.02, 0, 'z_body', z);
    const sp = b.pivot('spindle', 0, -h * 0.16, s * 0.6, { kind: 'spin', axis: 'y', per_click_rad: 1.4 });
    z.add(sp);
    b.add(cyl(s * 1.1, s * 1.1, h * 0.14, 24), mat('#1c1e22', 0.4, 0.7), 0, 0, 0, 'router_motor', sp);
    for (let i = 0; i < 12; i++) { const a = (i / 12) * PI * 2; b.add(box(0.003, h * 0.1, 0.003), mat('chrome'), Math.cos(a) * s * 1.1, 0, Math.sin(a) * s * 1.1, 'cooling_fin', sp); }
    b.add(cyl(0.004, 0.004, h * 0.06, 8), mat('carbide', 0.3, 0.9), 0, -h * 0.1, 0, 'bit', sp);
    return b.group;
}

function printer(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    accent_id = source.id;
    const id = source.id;
    const y0 = -h / 2;
    const s = Math.min(w, d) * 0.035;
    if (/delta/.test(id)) {
        const R = Math.min(w, d) * 0.42;
        const pts = [0, 1, 2].map(i => [Math.cos((i / 3) * PI * 2 + PI / 2) * R, Math.sin((i / 3) * PI * 2 + PI / 2) * R] as const);
        b.add(new THREE.CylinderGeometry(R * 1.25, R * 1.3, h * 0.08, 3), dark(), 0, y0 + h * 0.04, 0, 'base_triangle');
        for (const [x, z] of pts) { post(b, x, y0 + h * 0.08, z, h * 0.9, s, 'tower'); b.add(box(s * 1.2, s * 1.2, s * 1.2), dark(), x, y0 + h * 0.96, z, 'top_motor'); }
        b.add(cyl(R * 0.75, R * 0.75, h * 0.015, 40), mat('#2a2d33', 0.3, 0.5), 0, y0 + h * 0.1, 0, 'bed');
        const eff = b.pivot('effector', 0, y0 + h * 0.5, 0, { kind: 'slide', axis: 'y', travel: h * 0.22 });
        b.add(cyl(R * 0.2, R * 0.2, h * 0.03, 6), blue(), 0, 0, 0, 'effector_plate', eff);
        b.add(cyl(0.004, 0.004, h * 0.04, 8), mat('brass', 0.3, 0.9), 0, -h * 0.03, 0, 'nozzle', eff);
        for (const [x, z] of pts) b.add(tube([[x * 0.9, y0 + h * 0.9, z * 0.9], [x * 0.2, y0 + h * 0.5, z * 0.2]], 0.0025, 12), mat('chrome', 0.2, 1), 0, 0, 0, 'arm_rod');
        return b.group;
    }
    // frame: enclosure of extrusions
    for (const sx of [-1, 1]) for (const sz of [-1, 1]) post(b, sx * (w / 2 - s), y0, sz * (d / 2 - s), h, s);
    for (const y of [y0 + s / 2, y0 + h - s / 2]) for (const sz of [-1, 1]) rail_x(b, -w / 2, w / 2, y, sz * (d / 2 - s), s, 'frame_rail');
    for (const y of [y0 + s / 2, y0 + h - s / 2]) for (const sx of [-1, 1]) b.add(box(s, s, d), alu(), sx * (w / 2 - s), y, 0, 'frame_rail_depth');
    for (const sx of [-1, 1]) b.add(box(0.004, h * 0.92, d * 0.96), mat('#bfe0ea', 0.05, 0), sx * (w / 2 - 0.002), 0, 0, 'side_panel').material = mat('#3a4a52', 0.05, 0.1);
    b.add(box(w * 0.96, h * 0.92, 0.004), mat('#3a4a52', 0.05, 0.1), 0, 0, -d / 2 + 0.002, 'back_panel');
    const bed = b.pivot('bed', 0, y0 + h * 0.25, 0, { kind: 'slide', axis: /bedslinger|prusa_mk4s/.test(id) ? 'z' : 'y', travel: /bedslinger|prusa_mk4s/.test(id) ? d * 0.2 : h * 0.4 });
    b.add(box(w * 0.7, 0.01, d * 0.7), mat('#2a2d33', 0.3, 0.5), 0, 0, 0, 'bed_plate', bed);
    b.add(box(w * 0.66, 0.003, d * 0.66), mat('#c8a02a', 0.5), 0, 0.0065, 0, 'pei_sheet', bed);
    const gantry = b.pivot('gantry_y', 0, y0 + h * 0.8, 0, { kind: 'slide', axis: 'z', travel: d * 0.3 });
    for (const sx of [-1, 1]) b.add(box(s * 0.6, s * 0.6, d * 0.8), mat('chrome', 0.2, 1), sx * w * 0.38, 0, 0, 'y_rod', gantry);
    b.add(box(w * 0.8, s, s), alu(), 0, 0, 0, 'x_beam', gantry);
    const tool = b.pivot('toolhead_x', 0, 0, s, { kind: 'slide', axis: 'x', travel: w * 0.25 });
    gantry.add(tool);
    b.add(rbox(s * 4, s * 3.5, s * 3, 0.004), blue(), 0, -s * 0.5, 0, 'toolhead', tool);
    b.add(cyl(0.006, 0.003, s * 1.5, 10), mat('brass', 0.3, 0.9), 0, -s * 2.6, 0, 'nozzle', tool);
    b.add(box(s * 2, s * 2, s * 2), mat('#15171a'), s * 1.5, s * 0.3, -s * 1.5, 'part_fan', tool);
    // spool holder
    const sp = b.pivot('spool', 0, y0 + h + 0.03, -d * 0.2, { kind: 'spin', axis: 'x', per_click_rad: 0.5 });
    b.add(cyl(0.06, 0.06, 0.06, 28), mat('#e8a02a', 0.6), 0, 0, 0, 'filament_spool', sp).rotation.z = PI / 2;
    const door = b.pivot('front_door', -w / 2 + s, y0 + h * 0.5, d / 2, { kind: 'hinge', axis: 'y', open_rad: -1.8, closed_rad: 0 });
    b.add(box(w * 0.96, h * 0.9, 0.004), mat('#3a4a52', 0.05, 0.1), w * 0.48, 0, 0, 'front_door_glass', door);
    b.add(box(0.012, h * 0.2, 0.01), dark(), w * 0.94, 0, 0.007, 'door_handle', door);
    return b.group;
}

function laser(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    accent_id = source.id;
    const y0 = -h / 2;
    const co2 = /co2|signstech|glowforge|epilog|universal|trotec/.test(source.id);
    if (co2) {
        b.add(rbox(w, h * 0.55, d, 0.01), mat('#e8e9ea', 0.4, 0.3), 0, y0 + h * 0.275, 0, 'cabinet');
        b.add(box(w * 0.5, h * 0.07, d * 0.14), mat('#15171a', 0.5), -w * 0.2, y0 + h * 0.6, -d * 0.36, 'rail_bed');
        const lid = b.pivot('lid', 0, y0 + h * 0.55, -d / 2, { kind: 'hinge', axis: 'x', open_rad: -1.2, closed_rad: 0 });
        // a framed orange acrylic window: dark frame on all four sides, a front handle, hinge barrels and a glint bar
        const pane = new THREE.MeshStandardMaterial({ color: '#e0701c', transparent: true, opacity: 0.35, roughness: 0.04, metalness: 0.1 });
        const frame = mat('#1b1d21', 0.5, 0.4);
        const t = Math.max(h * 0.035, 0.008);
        b.add(box(w - 2 * t, h * 0.012, d - 2 * t), pane, 0, h * 0.03, d / 2, 'lid_pane', lid);
        b.add(box(w, h * 0.05, t), frame, 0, h * 0.03, t / 2, 'lid_frame_back', lid);
        b.add(box(w, h * 0.05, t), frame, 0, h * 0.03, d - t / 2, 'lid_frame_front', lid);
        b.add(box(t, h * 0.05, d), frame, -w / 2 + t / 2, h * 0.03, d / 2, 'lid_frame_left', lid);
        b.add(box(t, h * 0.05, d), frame, w / 2 - t / 2, h * 0.03, d / 2, 'lid_frame_right', lid);
        b.add(rbox(w * 0.3, h * 0.04, t * 1.4, h * 0.012), mat('#c8cacd', 0.25, 0.9), 0, h * 0.07, d - t / 2, 'lid_handle', lid);
        b.add(box(w * 0.7, h * 0.004, d * 0.06), mat('#ffffff', 0.05, 0), 0, h * 0.04, d * 0.35, 'lid_glint', lid);
        for (const sx of [-1, 1]) b.add(cyl(h * 0.025, h * 0.025, w * 0.05, 14), mat('#c8cacd', 0.3, 0.9), sx * w * 0.35, h * 0.01, 0, 'lid_hinge', lid).rotation.z = PI / 2;
        b.add(cyl(0.025, 0.025, w * 0.8, 20), mat('#bfe0ea', 0.05, 0), 0, y0 + h * 0.3, -d * 0.3, 'glass_tube').rotation.z = PI / 2;
        b.add(rbox(w * 0.2, h * 0.12, 0.02, 0.004), dark(), w * 0.3, y0 + h * 0.3, d / 2 + 0.01, 'control_panel');
        const head = b.pivot('laser_head', 0, y0 + h * 0.55, 0, { kind: 'slide', axis: 'x', travel: w * 0.3 });
        b.add(box(0.03, 0.04, 0.03), dark(), 0, 0.03, 0, 'head_block', head);
        b.add(cyl(0.006, 0.003, 0.04, 10), mat('brass', 0.3, 0.9), 0, 0, 0, 'focus_lens', head);
        return b.group;
    }
    const s = Math.min(w, d) * 0.035;
    for (const sx of [-1, 1]) for (const sz of [-1, 1]) post(b, sx * (w / 2 - s), y0, sz * (d / 2 - s), h * 0.85, s);
    for (const sz of [-1, 1]) rail_x(b, -w / 2, w / 2, y0 + h * 0.85, sz * (d / 2 - s), s, 'top_rail');
    b.add(box(w * 0.8, 0.01, d * 0.8), mat('#c8a068', 0.8), 0, y0 + h * 0.2, 0, 'work_bed');
    const gantry = b.pivot('gantry_y', 0, y0 + h * 0.6, 0, { kind: 'slide', axis: 'z', travel: d * 0.3 });
    b.add(box(w * 0.9, s, s), alu(), 0, 0, 0, 'x_beam', gantry);
    const head = b.pivot('laser_head', 0, 0, s, { kind: 'slide', axis: 'x', travel: w * 0.3 });
    gantry.add(head);
    b.add(rbox(s * 2.4, s * 2.8, s * 2.4, 0.004), dark(), 0, -s, 0, 'laser_module', head);
    b.add(cyl(s * 0.5, s * 0.8, s * 1.2, 12), mat('#8a1c1c', 0.4), 0, -s * 2.8, 0, 'diode_nozzle', head);
    b.add(box(0.001, h * 0.3, 0.001), mat('#ff3030', 0.2), 0, -h * 0.15 - s * 3, 0, 'beam_hint').material = new THREE.MeshBasicMaterial({ color: '#ff4030', transparent: true, opacity: 0.35 });
    for (let i = 0; i < 4; i++) b.add(box(0.03, 0.003, 0.02), mat('#c8201a', 0.5), -w * 0.3 + i * w * 0.2, y0 + h * 0.2 + 0.006, d * 0.4, 'honeycomb_clip');
    return b.group;
}

function plotter(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    accent_id = source.id;
    const y0 = -h / 2;
    const s = Math.min(w, d) * 0.035;
    for (const sx of [-1, 1]) for (const sz of [-1, 1]) post(b, sx * (w / 2 - s), y0, sz * (d / 2 - s), h * 0.8, s);
    b.add(box(w * 0.9, 0.012, d * 0.9), mat('#f2f2ee', 0.7), 0, y0 + h * 0.18, 0, 'paper_bed');
    b.add(box(w * 0.7, 0.002, d * 0.7), mat('#ffffff', 0.9), 0, y0 + h * 0.18 + 0.007, 0, 'paper');
    for (const sx of [-1, 1]) for (const z of [-0.3, 0.3]) b.add(box(0.02, 0.006, 0.008), mat('#2a2d33'), sx * w * 0.36, y0 + h * 0.18 + 0.01, z * d, 'paper_clip');
    const gantry = b.pivot('gantry_y', 0, y0 + h * 0.5, 0, { kind: 'slide', axis: 'z', travel: d * 0.3 });
    b.add(box(w * 0.92, s, s), alu(), 0, 0, 0, 'x_beam', gantry);
    const carr = b.pivot('pen_carriage', 0, 0, s, { kind: 'slide', axis: 'x', travel: w * 0.3 });
    gantry.add(carr);
    b.add(rbox(s * 2.6, s * 2.4, s * 1.4, 0.004), blue(), 0, 0, 0, 'carriage_body', carr);
    const pen = b.pivot('pen_lift', 0, -s * 0.5, s * 0.2, { kind: 'slide', axis: 'y', travel: 0.015 });
    carr.add(pen);
    b.add(cyl(0.004, 0.004, 0.07, 10), mat('#15171a', 0.4), 0, -0.02, 0, 'pen_barrel', pen);
    b.add(cyl(0.0012, 0.0012, 0.012, 8), mat('#c8201a', 0.3), 0, -0.058, 0, 'pen_tip', pen);
    return b.group;
}

function pick_place(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    accent_id = source.id;
    const y0 = -h / 2;
    if (/scara/.test(source.id)) {
        b.add(rbox(w * 0.9, h * 0.12, d * 0.9, 0.008), mat('#50555c', 0.5, 0.5), 0, y0 + h * 0.06, 0, 'base_plate');
        b.add(cyl(w * 0.1, w * 0.1, h * 0.4, 28), mat('#e8e9ea', 0.4, 0.3), -w * 0.2, y0 + h * 0.3, 0, 'pedestal');
        const j1 = b.pivot('shoulder', -w * 0.2, y0 + h * 0.5, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.5 });
        b.add(rbox(w * 0.42, h * 0.14, w * 0.14, 0.01), mat('#e8e9ea', 0.4, 0.3), w * 0.18, 0, 0, 'upper_arm', j1);
        b.add(cyl(w * 0.075, w * 0.075, h * 0.15, 24), mat('#e8e9ea', 0.4, 0.3), 0, 0, 0, 'shoulder_hub', j1);
        const j2 = b.pivot('elbow', w * 0.38, 0, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.5 });
        j1.add(j2);
        b.add(rbox(w * 0.36, h * 0.12, w * 0.12, 0.01), mat('#e8e9ea', 0.4, 0.3), w * 0.16, 0, 0, 'forearm', j2);
        const quill = b.pivot('z_quill', w * 0.32, 0, 0, { kind: 'slide', axis: 'y', travel: h * 0.12 });
        j2.add(quill);
        b.add(cyl(0.01, 0.01, h * 0.4, 14), mat('chrome', 0.2, 1), 0, -h * 0.1, 0, 'quill_rod', quill);
        b.add(cyl(0.003, 0.0015, 0.02, 10), mat('#c8a02a', 0.3, 0.8), 0, -h * 0.31, 0, 'vacuum_nozzle', quill);
        for (let i = 0; i < 6; i++) b.add(box(0.03, 0.01, 0.02), mat('#2a6ac8', 0.5), w * 0.1 + i * 0.04, y0 + h * 0.125, d * 0.35, 'feeder');
        return b.group;
    }
    const s = Math.min(w, d) * 0.04;
    b.add(rbox(w, h * 0.1, d, 0.006), mat('#50555c', 0.5, 0.5), 0, y0 + h * 0.05, 0, 'base');
    b.add(box(w * 0.5, 0.004, d * 0.5), mat('#1f6b3a', 0.5), w * 0.1, y0 + h * 0.105, 0, 'pcb_board');
    for (let i = 0; i < 10; i++) b.add(rbox(0.018, 0.012, d * 0.08, 0.002), mat('#2a6ac8', 0.5), -w * 0.42, y0 + h * 0.16, -d * 0.4 + i * d * 0.09, 'feeder');
    for (const sx of [-1, 1]) post(b, sx * (w / 2 - s), y0 + h * 0.1, 0, h * 0.55, s, 'gantry_post');
    const gantry = b.pivot('gantry_y', 0, y0 + h * 0.7, 0, { kind: 'slide', axis: 'z', travel: d * 0.3 });
    b.add(box(w * 0.92, s, s), alu(), 0, 0, 0, 'x_beam', gantry);
    const head = b.pivot('head_x', 0, 0, s, { kind: 'slide', axis: 'x', travel: w * 0.3 });
    gantry.add(head);
    b.add(rbox(s * 3, s * 3, s * 2, 0.004), blue(), 0, 0, 0, 'head_body', head);
    for (let i = 0; i < 2; i++) { const n = b.pivot(`nozzle_${i}`, (i - 0.5) * s * 1.4, -s * 1.4, s * 0.6, { kind: 'slide', axis: 'y', travel: 0.012 }); head.add(n); b.add(cyl(0.0035, 0.0035, 0.04, 10), mat('chrome', 0.2, 1), 0, -0.018, 0, 'nozzle_rod', n); b.add(cyl(0.002, 0.001, 0.008, 8), mat('#c8a02a', 0.3, 0.8), 0, -0.04, 0, 'vacuum_tip', n); }
    b.add(cyl(s * 0.9, s * 0.9, 0.003, 18), mat('#e8e9ea', 0.3), 0, -s * 1.6, -s * 0.9, 'up_camera').rotation.x = 0;
    return b.group;
}

function lathe_machine(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    accent_id = source.id;
    const y0 = -h / 2;
    const big = /bench/.test(source.id);
    b.add(rbox(w, h * 0.12, d * 0.8, 0.006), mat('#4a4f56', 0.55, 0.5), 0, y0 + h * 0.06, 0, 'bed_ways');
    for (const z of [-0.2, 0.2]) b.add(box(w * 0.96, h * 0.04, d * 0.06), mat('#c0c4c8', 0.3, 0.9), 0, y0 + h * 0.14, z * d, 'way');
    b.add(rbox(w * 0.28, h * 0.62, d * 0.8, 0.01), mat(big ? '#2a6ac8' : '#c8201a', 0.45, 0.4), -w * 0.36, y0 + h * 0.42, 0, 'headstock');
    const chuck = b.pivot('chuck', -w * 0.2, y0 + h * 0.45, 0, { kind: 'spin', axis: 'x', per_click_rad: 1.2 });
    b.add(cyl(h * 0.2, h * 0.2, w * 0.04, 36), mat('#2c2e33', 0.4, 0.8), 0, 0, 0, 'chuck_body', chuck).rotation.z = PI / 2;
    for (let i = 0; i < 3; i++) { const a = (i / 3) * PI * 2; b.add(box(w * 0.05, h * 0.06, h * 0.05), mat('chrome', 0.3, 1), w * 0.015, Math.cos(a) * h * 0.1, Math.sin(a) * h * 0.1, 'jaw', chuck); }
    b.add(cyl(h * 0.035, h * 0.035, w * 0.3, 18), mat('#9fa4a9', 0.35, 0.9), w * 0.15, 0, 0, 'workpiece', chuck).rotation.z = PI / 2;
    const carriage = b.pivot('carriage', 0, y0 + h * 0.2, 0, { kind: 'slide', axis: 'x', travel: w * 0.35 });
    b.add(rbox(w * 0.18, h * 0.12, d * 0.7, 0.006), mat('#50555c', 0.5, 0.6), 0, 0, 0, 'saddle', carriage);
    const cross = b.pivot('cross_slide', 0, h * 0.08, 0, { kind: 'slide', axis: 'z', travel: d * 0.12 });
    carriage.add(cross);
    b.add(box(w * 0.12, h * 0.04, d * 0.3), mat('#c0c4c8', 0.3, 0.9), 0, 0, 0, 'cross_slide_body', cross);
    b.add(box(w * 0.04, h * 0.04, h * 0.05), mat('#c8a02a', 0.4, 0.8), 0, h * 0.04, d * 0.1, 'tool_post', cross);
    const wheel = b.pivot('handwheel', w * 0.02, y0 + h * 0.2, d * 0.45, { kind: 'spin', axis: 'z', per_click_rad: 0.8 });
    b.add(cyl(h * 0.07, h * 0.07, 0.01, 24), mat('chrome', 0.3, 1), 0, 0, 0, 'wheel', wheel).rotation.x = PI / 2;
    b.add(cyl(0.006, 0.006, h * 0.08, 8), mat('#15171a'), h * 0.05, 0, 0.01, 'wheel_handle', wheel);
    const tail = b.pivot('tailstock', w * 0.4, y0 + h * 0.3, 0, { kind: 'slide', axis: 'x', travel: -w * 0.2 });
    b.add(rbox(w * 0.1, h * 0.3, d * 0.3, 0.008), mat('#4a4f56', 0.55, 0.5), 0, 0, 0, 'tailstock_body', tail);
    b.add(cyl(h * 0.025, h * 0.01, w * 0.08, 16), mat('chrome', 0.3, 1), -w * 0.09, h * 0.1, 0, 'live_centre', tail).rotation.z = PI / 2;
    return b.group;
}


/** An enclosed vertical machining centre (Haas, Tormach): sheet-metal cabinet, sliding door, spindle head, side tool changer. */
function vmc(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    accent_id = source.id;
    const b = new Builder();
    const y0 = -h / 2;
    const tor = /tormach/.test(source.id);
    const body = mat(tor ? '#2a2d33' : '#e8e9ea', 0.45, 0.3);
    const trim = mat(tor ? '#c8201a' : '#1c3c8a', 0.45, 0.3);
    b.add(rbox(w * 0.62, h * 0.38, d * 0.9, 0.01), body, -w * 0.18, y0 + h * 0.19, 0, 'base_cabinet');
    b.add(rbox(w * 0.62, h * 0.56, d * 0.4, 0.01), body, -w * 0.18, y0 + h * 0.66, -d * 0.25, 'column');
    b.add(rbox(w * 0.3, h * 0.2, d * 0.5, 0.01), body, -w * 0.18, y0 + h * 0.92, -d * 0.1, 'spindle_head_housing');
    const spindle = b.pivot('spindle', -w * 0.18, y0 + h * 0.78, d * 0.02, { kind: 'spin', axis: 'y', per_click_rad: 1.2 });
    b.add(cyl(w * 0.05, w * 0.04, h * 0.1, 24), mat('chrome', 0.25, 1), 0, 0, 0, 'spindle_nose', spindle);
    b.add(cyl(0.004, 0.004, h * 0.06, 10), mat('carbide', 0.3, 0.9), 0, -h * 0.07, 0, 'end_mill', spindle);
    const table = b.pivot('table_x', -w * 0.18, y0 + h * 0.4, d * 0.1, { kind: 'slide', axis: 'x', travel: w * 0.14 });
    b.add(box(w * 0.5, h * 0.03, d * 0.4), mat('#c0c4c8', 0.3, 0.9), 0, 0, 0, 'table', table);
    for (let i = 0; i < 5; i++) b.add(box(w * 0.5, 0.003, d * 0.012), mat('#15171a'), 0, h * 0.016, -d * 0.15 + i * d * 0.075, 't_slot', table);
    // front door slides sideways
    const door = b.pivot('door', -w * 0.18, y0 + h * 0.56, d * 0.47, { kind: 'slide', axis: 'x', travel: w * 0.26 });
    b.add(box(w * 0.58, h * 0.4, 0.012), mat('#3a4a52', 0.05, 0.1), 0, 0, 0, 'door_window', door);
    b.add(box(w * 0.58, h * 0.025, 0.016), trim, 0, h * 0.2, 0, 'door_top_rail', door);
    b.add(box(0.012, h * 0.16, 0.02), mat('chrome', 0.3, 0.9), w * 0.27, 0, 0.012, 'door_handle', door);
    // tool changer carousel on the side
    const car = b.pivot('tool_changer', w * 0.22, y0 + h * 0.8, -d * 0.15, { kind: 'spin', axis: 'y', per_click_rad: 0.4 });
    b.add(cyl(w * 0.1, w * 0.1, h * 0.04, 28), mat('#2a2d33', 0.5), 0, 0, 0, 'carousel', car);
    for (let i = 0; i < 12; i++) { const a = (i / 12) * PI * 2; b.add(cyl(0.01, 0.007, h * 0.08, 10), mat('steel', 0.3, 0.9), Math.cos(a) * w * 0.08, -h * 0.05, Math.sin(a) * w * 0.08, 'tool_holder', car); }
    // swing-arm control pendant
    b.add(box(w * 0.18, h * 0.012, d * 0.02), dark(), w * 0.14, y0 + h * 0.66, d * 0.45, 'pendant_arm');
    b.add(rbox(w * 0.14, h * 0.12, d * 0.05, 0.006), mat('#2a2d33', 0.5), w * 0.25, y0 + h * 0.6, d * 0.46, 'control_pendant');
    b.add(box(w * 0.11, h * 0.07, 0.004), mat('screen'), w * 0.25, y0 + h * 0.62, d * 0.49, 'pendant_screen');
    b.add(box(w * 0.62, h * 0.03, d * 0.9), trim, -w * 0.18, y0 + h * 0.385, 0, 'accent_band');
    // chip conveyor stub
    b.add(rbox(w * 0.3, h * 0.12, d * 0.3, 0.008), mat('#50555c', 0.6, 0.5), w * 0.3, y0 + h * 0.06, d * 0.2, 'chip_bin');
    return b.group;
}

/** An open i3 printer (Prusa MK4S, Core One): upright frame, y-moving heated bed, x gantry with a toolhead, spool on top. */
function prusa(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    accent_id = source.id;
    const b = new Builder();
    const y0 = -h / 2;
    const core = /core_one/.test(source.id);
    const orange = mat('#e8691e', 0.45, 0.2);
    const black = mat('#1c1e22', 0.5, 0.3);
    b.add(rbox(w * 0.7, h * 0.07, d * 0.7, 0.008), black, 0, y0 + h * 0.035, 0, 'base');
    for (const s of [-1, 1]) b.add(rbox(w * 0.06, h * 0.8, d * 0.1, 0.006), orange, s * w * 0.3, y0 + h * 0.44, -d * 0.2, 'frame_upright');
    b.add(rbox(w * 0.66, h * 0.05, d * 0.1, 0.006), orange, 0, y0 + h * 0.84, -d * 0.2, 'top_brace');
    const bed = b.pivot('bed_y', 0, y0 + h * 0.14, 0, { kind: 'slide', axis: 'z', travel: d * 0.2 });
    b.add(box(w * 0.5, 0.01, d * 0.5), mat('#2a2d33', 0.4, 0.4), 0, 0, 0, 'heatbed', bed);
    b.add(box(w * 0.46, 0.003, d * 0.46), mat('#1c1e22', 0.7, 0.2), 0, 0.0065, 0, 'textured_sheet', bed);
    b.add(box(w * 0.07, 0.006, d * 0.04), mat('#c8201a'), w * 0.18, 0.011, d * 0.22, 'bed_cable_tab', bed);
    const gantry = b.pivot('gantry_z', 0, y0 + h * 0.5, -d * 0.15, { kind: 'slide', axis: 'y', travel: h * 0.28 });
    b.add(box(w * 0.66, h * 0.04, d * 0.06), mat('chrome', 0.25, 1), 0, 0, 0, 'x_rod', gantry);
    const tool = b.pivot('toolhead_x', 0, 0, d * 0.05, { kind: 'slide', axis: 'x', travel: w * 0.22 });
    gantry.add(tool);
    b.add(rbox(w * 0.14, h * 0.14, d * 0.12, 0.008), mat('#2a2d33', 0.5, 0.3), 0, -h * 0.04, 0, 'extruder', tool);
    b.add(box(w * 0.04, h * 0.1, d * 0.04), orange, w * 0.08, -h * 0.02, d * 0.04, 'fan_shroud', tool);
    b.add(cyl(0.005, 0.002, h * 0.03, 10), mat('brass', 0.3, 0.9), 0, -h * 0.13, d * 0.02, 'nozzle', tool);
    const sp = b.pivot('spool', 0, y0 + h * 0.97, -d * 0.2, { kind: 'spin', axis: 'x', per_click_rad: 0.5 });
    b.add(cyl(h * 0.12, h * 0.12, d * 0.14, 30), mat('#e8691e', 0.5), 0, 0, 0, 'filament_spool', sp).rotation.z = PI / 2;
    b.add(rbox(w * 0.2, h * 0.14, d * 0.04, 0.006), black, w * 0.3, y0 + h * 0.2, d * 0.32, 'lcd_housing');
    b.add(box(w * 0.15, h * 0.09, 0.003), mat('screen'), w * 0.3, y0 + h * 0.21, d * 0.34, 'lcd');
    if (core) {
        for (const s of [-1, 1]) b.add(box(0.004, h * 0.85, d * 0.7), mat('#3a4a52', 0.05, 0.1), s * w * 0.33, y0 + h * 0.5, 0, 'enclosure_side_glass');
        b.add(box(w * 0.66, h * 0.85, 0.004), mat('#3a4a52', 0.05, 0.1), 0, y0 + h * 0.5, -d * 0.33, 'enclosure_back_glass');
        const lid = b.pivot('lid', 0, y0 + h * 0.93, -d * 0.33, { kind: 'hinge', axis: 'x', open_rad: -1.2, closed_rad: 0 });
        b.add(box(w * 0.66, 0.004, d * 0.66), mat('#3a4a52', 0.05, 0.1), 0, 0, d * 0.33, 'lid_glass', lid);
    }
    return b.group;
}

/** A closed-lid desktop laser (Glowforge, Epilog, Universal, Trotec): cabinet, hinged smoked lid, front panel, head under the lid. */
function clamshell(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    accent_id = source.id;
    const b = new Builder();
    const y0 = -h / 2;
    const id = source.id;
    const col = /glowforge/.test(id) ? '#d8dadc' : /epilog/.test(id) ? '#e8e9ea' : /universal/.test(id) ? '#c8ccd0' : '#e8e9ea';
    const trim = /glowforge/.test(id) ? '#2a2d33' : /epilog/.test(id) ? '#c8201a' : /universal/.test(id) ? '#1c3c8a' : '#1c1e22';
    b.add(rbox(w, h * 0.62, d, 0.012), mat(col, 0.4, 0.3), 0, y0 + h * 0.31, 0, 'cabinet');
    b.add(box(w * 0.98, h * 0.04, d * 0.98), mat(trim, 0.5, 0.3), 0, y0 + h * 0.33, 0, 'trim_band');
    b.add(box(w * 0.8, 0.006, d * 0.78), mat('#c8a068', 0.8), 0, y0 + h * 0.4, 0, 'honeycomb_bed');
    for (let i = 0; i < 10; i++) b.add(box(w * 0.8, 0.0016, 0.003), mat('#15171a'), 0, y0 + h * 0.405, -d * 0.35 + i * d * 0.078, 'bed_slat');
    const head = b.pivot('laser_head', 0, y0 + h * 0.58, 0, { kind: 'slide', axis: 'x', travel: w * 0.3 });
    b.add(box(w * 0.02, 0.01, d * 0.9), mat('chrome', 0.3, 1), 0, 0, 0, 'x_beam', head);
    b.add(rbox(w * 0.05, h * 0.07, d * 0.05, 0.004), mat('#2a2d33'), 0, -h * 0.04, 0, 'lens_carriage', head);
    const lid = b.pivot('lid', 0, y0 + h * 0.62, -d / 2, { kind: 'hinge', axis: 'x', open_rad: -1.25, closed_rad: 0 });
    const pane = new THREE.MeshStandardMaterial({ color: '#d26a1a', transparent: true, opacity: 0.3, roughness: 0.05 });
    b.add(box(w, h * 0.34, 0.008), pane, 0, h * 0.17, d, 'lid_front_pane', lid);
    for (const sx of [-1, 1]) b.add(box(0.008, h * 0.34, d), pane, sx * w / 2, h * 0.17, d / 2, 'lid_side_pane', lid);
    b.add(box(w, 0.012, d), mat(col, 0.4, 0.3), 0, h * 0.34, d / 2, 'lid_top', lid);
    b.add(box(w * 0.5, h * 0.03, 0.01), mat(trim, 0.5, 0.3), 0, h * 0.32, d + 0.008, 'lid_handle', lid);
    b.add(rbox(w * 0.22, h * 0.08, 0.012, 0.004), mat('#15171a', 0.4), w * 0.32, y0 + h * 0.2, d / 2 + 0.006, 'control_panel');
    const key = b.pivot('start_button', w * 0.38, y0 + h * 0.2, d / 2 + 0.014, { kind: 'press', axis: 'z', depth: 0.003 });
    b.add(cyl(0.006, 0.006, 0.004, 14), mat('#2a8a4a', 0.4), 0, 0, 0, 'start', key).rotation.x = PI / 2;
    return b.group;
}

export const MACHINE_RULES: ModelRule[] = [
    { name: 'machine', match: re(/^(haas_|tormach_)/), build: vmc, pose: { az: -32, el: 22, zoom: 1.1 } },
    { name: 'machine', match: re(/^prusa_/), build: prusa, pose: { az: -32, el: 24, zoom: 1.1 } },
    { name: 'machine', match: re(/^(glowforge|epilog|universal_vls|trotec)/), build: clamshell, pose: { az: -32, el: 28, zoom: 1.1 } },
    { name: 'machine', match: re(/^(mill_|hybrid_mill)/), build: mill, pose: { az: -32, el: 22, zoom: 1.1 } },
    { name: 'machine', match: re(/^(router_|shapeoko|onefinity|shopbot)/), build: router, pose: { az: -32, el: 26, zoom: 1.1 } },
    { name: 'machine', match: re(/^(printer_|delta_spindle|prusa_|ultimaker)/), build: printer, pose: { az: -32, el: 22, zoom: 1.1 } },
    { name: 'machine', match: re(/^(laser_(corexy|co2)|signstech_|glowforge|epilog|universal_vls|trotec)/), build: laser, pose: { az: -32, el: 26, zoom: 1.1 } },
    { name: 'machine', match: re(/^plotter_/), build: plotter, pose: { az: -32, el: 28, zoom: 1.1 } },
    { name: 'machine', match: re(/^pick_place_/), build: pick_place, pose: { az: -32, el: 28, zoom: 1.1 } },
    { name: 'lathe_machine', match: re(/^lathe_machine_/), build: lathe_machine, pose: { az: -28, el: 22, zoom: 1.1 } },
];
void dark; 
