// External
import * as THREE from 'three';

// Ours
import { Builder, box, cyl, extrude, lathe, mat, rbox, tube } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const re = (r: RegExp) => (s: ModelSource): boolean => r.test(s.id);
type P2 = [number, number];

function housekeeping(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('broom')) { b.add(cyl(0.012, 0.012, h * 0.85, 12), mat('wood', 0.7), 0, y0 + h * 0.55, 0, 'handle'); b.add(rbox(w * 0.35, h * 0.12, d * 0.15, 0.004), mat('#c8201a', 0.6), 0, y0 + h * 0.06, 0, 'head'); for (let i = 0; i < 24; i++) b.add(box(0.003, h * 0.1, 0.003), mat('#e8c02a', 0.9), (i % 12 - 5.5) * w * 0.028, y0 + h * 0.01, (Math.floor(i / 12) - 0.5) * 0.01, 'bristle'); return b.group; }
    if (n.includes('dustpan')) { b.add(extrude([[0, 0], [w * 0.4, 0], [w * 0.4, 0.004], [0.0, 0.03]] as P2[], d * 0.8, 0.003).translate(0, 0, -d * 0.4), mat('#2a6ac8', 0.5), -w * 0.2, y0, 0, 'pan'); b.add(box(w * 0.3, 0.006, 0.012), mat('#2a6ac8', 0.5), w * 0.3, y0 + h * 0.2, 0, 'handle'); return b.group; }
    if (n.includes('shop vacuum')) { b.add(cyl(w * 0.3, w * 0.26, h * 0.6, 30), mat('#e8a02a', 0.5), 0, y0 + h * 0.4, 0, 'drum'); b.add(cyl(w * 0.32, w * 0.32, h * 0.08, 30), mat('#2c2e33'), 0, y0 + h * 0.74, 0, 'motor_head'); b.add(tube([[w * 0.28, y0 + h * 0.5, 0], [w * 0.5, y0 + h * 0.4, d * 0.2], [w * 0.4, y0 + 0.02, d * 0.4]], 0.02, 40), mat('#4a4f56', 0.7), 0, 0, 0, 'hose'); for (const [x, z] of [[-1, -1], [1, -1], [-1, 1], [1, 1]]) b.add(cyl(0.015, 0.015, 0.012, 14), mat('#15171a'), x * w * 0.25, y0 + 0.015, z * d * 0.25, 'caster'); return b.group; }
    if (n.includes('blow gun')) { b.add(rbox(0.016, h * 0.35, 0.03, 0.004), mat('#c8201a', 0.5), -w * 0.1, y0 + h * 0.25, 0, 'handle'); b.add(cyl(0.006, 0.006, w * 0.5, 10), mat('chrome'), w * 0.15, y0 + h * 0.45, 0, 'barrel').rotation.z = PI / 2; const t = b.pivot('trigger', -w * 0.1, y0 + h * 0.4, 0.012, { kind: 'hinge', axis: 'z', open_rad: 0.0, closed_rad: -0.35 }); b.add(box(0.006, 0.03, 0.004), mat('black_oxide'), 0, -0.015, 0, 'trigger_blade', t); return b.group; }
    if (n.includes('chip tray')) { b.add(extrude([[0, 0], [w * 0.5, 0], [w * 0.55, 0.05], [-w * 0.05, 0.05]] as P2[], d * 0.8, 0.004).translate(-w * 0.25, 0, -d * 0.4), mat('#6a6a68', 0.5, 0.7), 0, y0, 0, 'tray'); for (let i = 0; i < 20; i++) b.add(box(0.004, 0.0008, 0.008), mat('steel'), ((i * 37) % 100 / 100 - 0.5) * w * 0.4, y0 + 0.006, ((i * 53) % 100 / 100 - 0.5) * d * 0.5, 'chip'); return b.group; }
    if (n.includes('crate')) { b.add(rbox(w * 0.7, h * 0.55, d * 0.7, 0.01), mat('#2a8a4a', 0.5), 0, y0 + h * 0.28, 0, 'crate'); for (let i = 0; i < 4; i++) b.add(box(w * 0.5, 0.01, 0.0015), mat('#15171a'), 0, y0 + h * (0.1 + 0.12 * i), d * 0.353, 'slot'); return b.group; }
    const col = n.includes('metal') ? '#6a6a68' : n.includes('plastic') ? '#2a6ac8' : '#8a6a42';
    b.add(lathe([[0.0001, 0], [w * 0.2, 0], [w * 0.22, h * 0.01], [w * 0.28, h * 0.5], [w * 0.28, h * 0.5 + 0.003]], 32), mat(col, 0.5, n.includes('metal') ? 0.7 : 0.1), 0, y0, 0, 'bin');
    const lid = b.pivot('lid', 0, y0 + h * 0.5, -w * 0.28, { kind: 'hinge', axis: 'x', open_rad: -1.4, closed_rad: 0 });
    b.add(cyl(w * 0.29, w * 0.29, 0.006, 32), mat(col, 0.5), 0, 0, w * 0.28, 'lid_disc', lid);
    return b.group;
}

function industrial(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const R = Math.min(w, d) / 2;
    if (n.includes('cyclone')) { b.add(cyl(R * 0.45, R * 0.45, h * 0.3, 30), mat('#6a6a68', 0.5, 0.7), 0, y0 + h * 0.75, 0, 'barrel'); b.add(lathe([[0.0001, 0], [R * 0.1, 0], [R * 0.45, h * 0.5]], 30), mat('#6a6a68', 0.5, 0.7), 0, y0 + h * 0.25, 0, 'cone'); b.add(cyl(R * 0.12, R * 0.12, h * 0.2, 16), mat('#6a6a68', 0.5, 0.7), 0, y0 + h * 0.98, 0, 'outlet'); b.add(tube([[R * 0.45, y0 + h * 0.8, 0], [R * 0.9, y0 + h * 0.8, R * 0.3], [R * 0.9, y0 + h * 0.5, R * 0.6]], 0.04, 24), mat('#4a4f56', 0.6), 0, 0, 0, 'inlet'); b.add(lathe([[R * 0.25, 0], [R * 0.3, 0], [R * 0.3, h * 0.15], [R * 0.25, h * 0.15]], 26), mat('#2a6ac8', 0.5), 0, y0, 0, 'bin'); return b.group; }
    if (n.includes('dust collector')) { b.add(cyl(R * 0.5, R * 0.5, h * 0.35, 28), mat('#e8c02a', 0.5), 0, y0 + h * 0.2, 0, 'bag_lower'); b.add(cyl(R * 0.5, R * 0.5, h * 0.35, 28), mat('#f2f2ee', 0.9), 0, y0 + h * 0.58, 0, 'filter_bag'); b.add(rbox(R * 1.1, h * 0.2, R * 0.9, 0.01), mat('#c8501a', 0.45), 0, y0 + h * 0.86, 0, 'motor'); const imp = b.pivot('impeller', 0, y0 + h * 0.86, R * 0.46, { kind: 'spin', axis: 'z', per_click_rad: 0.9 }); for (let i = 0; i < 8; i++) b.add(box(R * 0.7, 0.01, 0.003), mat('#2c2e33'), 0, 0, 0, 'blade', imp).rotation.z = (i / 8) * PI * 2; return b.group; }
    if (n.includes('with hose')) { b.add(cyl(R * 0.4, R * 0.34, h * 0.4, 28), mat('#e8a02a', 0.5), 0, y0 + h * 0.22, 0, 'drum'); b.add(cyl(R * 0.42, R * 0.42, 0.04, 28), mat('#2c2e33'), 0, y0 + h * 0.45, 0, 'head'); b.add(tube([[R * 0.3, y0 + h * 0.35, 0], [R * 0.9, y0 + h * 0.45, 0], [R * 0.9, y0 + h * 0.6, R * 0.4], [R * 0.3, y0 + h * 0.8, R * 0.5], [0, y0 + h * 0.95, 0]], 0.025, 60), mat('#4a4f56', 0.7), 0, 0, 0, 'hose'); return b.group; }
    if (n.includes('dust shoe')) { b.add(new THREE.TorusGeometry(R * 0.6, 0.012, 8, 36), mat('#2c2e33'), 0, y0 + 0.03, 0, 'ring').rotation.x = PI / 2; for (let i = 0; i < 40; i++) { const a = (i / 40) * PI * 2; b.add(box(0.003, 0.03, 0.003), mat('#15171a', 0.9), Math.cos(a) * R * 0.6, y0 + 0.012, Math.sin(a) * R * 0.6, 'bristle'); } b.add(cyl(0.035, 0.035, 0.05, 20), mat('#2c2e33'), R * 0.65, y0 + 0.05, 0, 'port').rotation.z = PI / 2; return b.group; }
    const gate = b.pivot('gate', 0, y0 + h * 0.5, 0, { kind: 'slide', axis: 'x', travel: R * 0.8 });
    b.add(rbox(R * 0.9, h * 0.5, 0.01, 0.003), mat('steel'), 0, 0, 0, 'blade', gate);
    b.add(cyl(R * 0.4, R * 0.4, 0.04, 28), mat('#2a6ac8', 0.5), 0, y0 + h * 0.5, 0.0, 'housing').rotation.x = PI / 2;
    return b.group;
}

function air_gear(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('compressor')) { b.add(cyl(h * 0.28, h * 0.28, w * 0.7, 28), mat('#c8201a', 0.4, 0.5), 0, y0 + h * 0.5, 0, 'tank').rotation.z = PI / 2; b.add(rbox(w * 0.3, h * 0.28, d * 0.5, 0.01), mat('#2c2e33'), 0, y0 + h * 0.88, 0, 'pump'); const g = b.pivot('gauge_needle', w * 0.2, y0 + h * 0.98, 0.0, { kind: 'spin', axis: 'y', per_click_rad: 0.4 }); b.add(cyl(0.02, 0.02, 0.01, 22), mat('chrome'), 0, -0.005, 0, 'gauge_face', g); b.add(box(0.016, 0.001, 0.0015), mat('#c8201a'), 0.008, 0.001, 0, 'needle', g); for (const s of [-1, 1]) b.add(cyl(0.02, 0.02, 0.03, 18), mat('#15171a'), s * w * 0.3, y0 + 0.02, 0, 'wheel').rotation.x = PI / 2; return b.group; }
    if (n.includes('regulator')) { b.add(cyl(0.02, 0.02, 0.06, 18), mat('brass', 0.3, 0.9), 0, y0 + h * 0.3, 0, 'body'); const k = b.pivot('pressure_knob', 0, y0 + h * 0.3 + 0.03, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.5 }); b.add(cyl(0.014, 0.014, 0.025, 20), mat('black_oxide'), 0, 0.012, 0, 'knob', k); b.add(cyl(0.02, 0.02, 0.01, 22), mat('chrome'), 0.03, y0 + h * 0.3, 0, 'gauge').rotation.z = PI / 2; return b.group; }
    if (n.includes('hose')) { const pts: Array<[number, number, number]> = Array.from({ length: 40 }, (_, i) => [Math.cos(i / 4) * (0.06 + i * 0.0015), y0 + 0.008 + (i % 2) * 0.0, Math.sin(i / 4) * (0.06 + i * 0.0015)]); b.add(tube(pts, 0.008, 120), mat('#2a6ac8', 0.5), 0, 0, 0, 'hose'); b.add(cyl(0.01, 0.01, 0.03, 14), mat('brass'), pts[39][0], y0 + 0.008, pts[39][2], 'end_fitting'); return b.group; }
    if (n.includes('coupler')) { b.add(cyl(0.012, 0.012, 0.045, 18), mat('chrome'), 0, y0 + 0.012, 0, 'body').rotation.z = PI / 2; const sl = b.pivot('release_sleeve', -0.01, y0 + 0.012, 0, { kind: 'slide', axis: 'x', travel: -0.01 }); b.add(cyl(0.015, 0.015, 0.016, 18), mat('black_oxide', 0.4, 0.7), 0, 0, 0, 'sleeve', sl).rotation.z = PI / 2; return b.group; }
    if (n.includes('air gun')) { b.add(rbox(0.016, h * 0.3, 0.03, 0.004), mat('#2a6ac8', 0.5), -w * 0.1, y0 + h * 0.15, 0, 'handle'); b.add(cyl(0.006, 0.006, w * 0.2, 10), mat('chrome'), w * 0.0, y0 + h * 0.32, 0, 'barrel').rotation.z = PI / 2; const t = b.pivot('trigger', -w * 0.1, y0 + h * 0.3, 0.012, { kind: 'hinge', axis: 'z', open_rad: 0.0, closed_rad: -0.35 }); b.add(box(0.006, 0.025, 0.004), mat('black_oxide'), 0, -0.012, 0, 'trigger_blade', t); return b.group; }
    if (n.includes('filter')) { b.add(cyl(0.025, 0.025, h * 0.25, 22), mat('glass', 0.1, 0), 0, y0 + h * 0.15, 0, 'bowl'); b.add(cyl(0.028, 0.028, 0.03, 22), mat('#2a6ac8'), 0, y0 + h * 0.3, 0, 'head'); const dr = b.pivot('drain_valve', 0, y0 + h * 0.02, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.8 }); b.add(cyl(0.006, 0.006, 0.012, 10), mat('brass'), 0, 0, 0, 'drain', dr); return b.group; }
    b.add(rbox(w * 0.6, h * 0.2, d * 0.5, 0.006), mat('#2c2e33'), 0, y0 + h * 0.1, 0, 'manifold');
    for (let i = 0; i < 4; i++) { b.add(cyl(0.012, 0.012, 0.03, 14), mat('#2a6ac8'), -w * 0.2 + i * w * 0.13, y0 + h * 0.25, 0, 'solenoid'); b.add(cyl(0.004, 0.004, 0.012, 8), mat('led_green'), -w * 0.2 + i * w * 0.13, y0 + h * 0.34, 0, 'indicator'); }
    return b.group;
}

function coolant_gear(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('drip tray')) { b.add(extrude([[0, 0], [w * 0.9, 0], [w * 0.9, 0.025], [0, 0.025]] as P2[], d * 0.9, 0.004).translate(-w * 0.45, 0, -d * 0.45), mat('#6a6a68', 0.4, 0.8), 0, y0, 0, 'tray'); b.add(cyl(0.01, 0.01, 0.003, 14), mat('#15171a'), -w * 0.35, y0 + 0.004, 0, 'drain'); return b.group; }
    if (n.includes('splash')) { for (const s of [-1, 1]) b.add(box(0.004, h * 0.8, d * 0.8), mat('#cfe3ef', 0.08, 0), s * w * 0.45, y0 + h * 0.4, 0, 'panel'); b.add(box(w * 0.9, h * 0.8, 0.004), mat('#cfe3ef', 0.08, 0), 0, y0 + h * 0.4, -d * 0.4, 'back_panel'); const door = b.pivot('door', -w * 0.45, y0 + h * 0.4, d * 0.4, { kind: 'slide', axis: 'x', travel: w * 0.45 }); b.add(box(w * 0.45, h * 0.8, 0.004), mat('#cfe3ef', 0.08, 0), w * 0.225, 0, 0, 'sliding_door', door); b.add(box(w * 0.92, 0.01, d * 0.82), mat('#2c2e33'), 0, y0 + 0.005, 0, 'base'); return b.group; }
    if (n.includes('flood')) { b.add(rbox(w * 0.7, h * 0.5, d * 0.7, 0.008), mat('#2a8a4a', 0.5), 0, y0 + h * 0.25, 0, 'tank'); b.add(cyl(0.03, 0.03, h * 0.2, 20), mat('#2c2e33'), w * 0.1, y0 + h * 0.6, 0, 'pump'); b.add(tube([[w * 0.1, y0 + h * 0.7, 0], [w * 0.3, y0 + h * 0.9, 0.0], [w * 0.4, y0 + h * 0.8, d * 0.2]], 0.01, 30), mat('#c8201a', 0.5), 0, 0, 0, 'hose'); b.add(cyl(0.005, 0.005, 0.03, 10), mat('chrome'), w * 0.4, y0 + h * 0.75, d * 0.22, 'nozzle'); const lid = b.pivot('tank_lid', -w * 0.3, y0 + h * 0.5, 0, { kind: 'hinge', axis: 'z', open_rad: 1.0, closed_rad: 0 }); b.add(rbox(w * 0.2, 0.006, d * 0.4, 0.002), mat('#2a8a4a'), w * 0.1, 0, 0, 'lid_panel', lid); return b.group; }
    b.add(cyl(0.05, 0.05, h * 0.5, 26), mat('#2a6ac8', 0.4), 0, y0 + h * 0.25, 0, 'reservoir');
    b.add(cyl(0.015, 0.015, 0.03, 16), mat('chrome'), 0, y0 + h * 0.55, 0, 'neck');
    b.add(tube([[0.02, y0 + h * 0.5, 0], [0.12, y0 + h * 0.8, 0.0], [0.2, y0 + h * 0.75, 0.0]], 0.004, 30), mat('#c8c8c8', 0.4, 0.6), 0, 0, 0, 'flex_arm');
    b.add(lathe([[0.003, 0], [0.0008, 0.015]], 8), mat('chrome'), 0.2, y0 + h * 0.75, 0, 'mist_nozzle');
    return b.group;
}

function vacuum_gear(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('manifold')) { b.add(cyl(0.025, 0.025, w * 0.8, 20), mat('#2c2e33'), 0, y0 + h * 0.3, 0, 'rail').rotation.z = PI / 2; for (let i = 0; i < 5; i++) { b.add(cyl(0.01, 0.01, 0.05, 12), mat('#c8201a'), -w * 0.3 + i * w * 0.15, y0 + h * 0.45, 0, 'port'); const v = b.pivot(`valve_${i}`, -w * 0.3 + i * w * 0.15, y0 + h * 0.58, 0, { kind: 'detent', axis: 'y', steps: 2, step_rad: PI / 2 }); b.add(box(0.03, 0.01, 0.01), mat('#e8a02a'), 0, 0, 0, 'tap_handle', v); } return b.group; }
    if (n.includes('foot')) { b.add(rbox(w * 0.3, 0.02, d * 0.4, 0.005), mat('#2c2e33'), 0, y0 + 0.01, 0, 'base'); const p = b.pivot('pedal', 0, y0 + 0.02, -d * 0.18, { kind: 'hinge', axis: 'x', open_rad: -0.0, closed_rad: 0.35 }); b.add(rbox(w * 0.26, 0.012, d * 0.34, 0.004), mat('#c8201a', 0.5), 0, 0.006, d * 0.17, 'pedal_plate', p); b.add(cyl(0.012, 0.012, 0.03, 14), mat('brass'), w * 0.14, y0 + 0.03, 0, 'valve_body'); return b.group; }
    b.add(rbox(w * 0.7, h * 0.5, d * 0.6, 0.01), mat('#2a6a8a', 0.45, 0.4), 0, y0 + h * 0.25, 0, 'pump_body');
    for (let i = 0; i < 12; i++) b.add(box(0.003, h * 0.4, d * 0.5), mat('#2a6a8a', 0.45, 0.4), -w * 0.3 + i * 0.012, y0 + h * 0.2, 0, 'cooling_fin');
    const fan = b.pivot('motor_fan', w * 0.36, y0 + h * 0.25, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.9 });
    b.add(cyl(h * 0.2, h * 0.2, 0.01, 26), mat('#2c2e33'), 0, 0, 0, 'fan_housing', fan).rotation.z = PI / 2;
    for (let i = 0; i < 6; i++) b.add(box(0.004, h * 0.3, 0.012), mat('#4a4f56'), 0.007, 0, 0, 'blade', fan).rotation.x = (i / 6) * PI * 2;
    b.add(cyl(0.012, 0.012, 0.04, 14), mat('chrome'), -w * 0.2, y0 + h * 0.55, 0, 'inlet');
    return b.group;
}

function workbench(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = n.includes('steel') || n.includes('welding');
    const top = steel ? mat('#6a6a68', 0.4, 0.7) : n.includes('esd') ? mat('#2a2d33', 0.6) : mat('wood', 0.7);
    const frame = steel ? mat('#3a4a6a', 0.45, 0.6) : n.includes('esd') ? mat('#2a6a8a', 0.45, 0.6) : mat('#2c2e33', 0.5, 0.6);
    const th = 0.04;
    b.add(rbox(w, th, d, 0.004), top, 0, y0 + h - th / 2, 0, 'top');
    for (const sx of [-1, 1]) for (const sz of [-1, 1]) b.add(box(0.05, h - th, 0.05), frame, sx * (w / 2 - 0.04), y0 + (h - th) / 2, sz * (d / 2 - 0.04), 'leg');
    b.add(box(w - 0.1, 0.03, 0.03), frame, 0, y0 + h * 0.18, -d / 2 + 0.04, 'rear_stretcher');
    b.add(box(w - 0.1, 0.012, d - 0.1), frame, 0, y0 + h * 0.2, 0, 'lower_shelf');
    if (n.includes('height-adjustable')) { for (const sx of [-1, 1]) b.add(box(0.035, h * 0.4, 0.035), mat('chrome', 0.3, 0.9), sx * (w / 2 - 0.04), y0 + h * 0.55, d / 2 - 0.04, 'telescoping_inner'); const crank = b.pivot('crank', w / 2 + 0.01, y0 + h * 0.5, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.6 }); b.add(cyl(0.005, 0.005, 0.1, 8), mat('steel'), 0.05, 0, 0.0, 'crank_arm', crank).rotation.x = PI / 2; b.add(cyl(0.01, 0.01, 0.04, 10), mat('black_oxide'), 0.05, 0, 0.05, 'crank_handle', crank).rotation.z = PI / 2; }
    if (n.includes('welding')) for (let i = 0; i < 10; i++) for (let j = 0; j < 6; j++) b.add(cyl(0.008, 0.008, 0.001, 10), mat('#15171a'), (i - 4.5) * w * 0.09, y0 + h + 0.0002, (j - 2.5) * d * 0.14, 'fixture_hole');
    if (n.includes('esd')) b.add(box(w * 0.98, 0.002, d * 0.98), mat('#2a6a8a', 0.6), 0, y0 + h + 0.001, 0, 'esd_mat');
    const drawer = b.pivot('drawer', 0, y0 + h * 0.85, d * 0.5 - 0.01, { kind: 'slide', axis: 'z', travel: d * 0.5 });
    b.add(rbox(w * 0.3, 0.1, 0.012, 0.003), frame, -w * 0.28, 0, 0, 'drawer_front', drawer); b.add(box(0.1, 0.012, 0.012), mat('chrome'), -w * 0.28, 0, 0.012, 'drawer_pull', drawer);
    b.add(rbox(w * 0.28, 0.08, d * 0.7, 0.003), mat('#4a4f56', 0.5), -w * 0.28, 0, -d * 0.35, 'drawer_box', drawer);
    return b.group;
}

function wall_hanger(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('#2c2e33', 0.45, 0.6);
    b.add(box(w * 0.4, h * 0.6, 0.004), steel, 0, y0 + h * 0.5, -d / 2 + 0.002, 'plate');
    if (n.includes('hook')) {
        const wires=n.includes('double') ? [-0.016,0.016] : [0];
        const rise=n.includes('angled') ? h*0.47 : h*0.08;
        for (const x of wires) {
            b.add(tube([[0,0,-d/2+0.002],[x,-0.01,-d/2+0.013],[x,rise-0.012,d/2-0.018],
                [x,rise-0.005,d/2-0.008],[x,rise+0.01,d/2-0.006]],0.0038,28),mat('steel'),0,0,0,'hook');
            b.add(new THREE.SphereGeometry(0.005,16,10),mat('#d86724'),x,rise+0.01,d/2-0.006,'cap');
        }
        for (const sign of [-1,1]) b.add(cyl(0.004,0.004,0.003,6),mat('chrome'),0,sign*h*0.21,-d/2+0.005,'bolt').rotation.x=PI/2;
        return b.group;
    }
    if (n.includes('bracket')) { b.add(extrude([[0, 0], [d * 0.9, 0], [0, h * 0.8]] as P2[], 0.012, 0.001).rotateY(PI / 2), steel, 0, y0, -d / 2 + 0.004, 'bracket'); return b.group; }
    if (n.includes('clip')) { b.add(extrude([[0, 0], [0.02, 0], [0.02, 0.02], [0.012, 0.03], [0.008, 0.03], [0.012, 0.02], [0.008, 0.012], [0, 0.012]] as P2[], 0.02, 0.001), mat('#c8201a', 0.5), 0, y0 + h * 0.3, 0, 'spring_clip'); return b.group; }
    if (n.includes('bin')) { b.add(extrude([[0, 0], [d * 0.9, 0], [d * 0.9, h * 0.35], [0, h * 0.8]] as P2[], w * 0.9, 0.003).rotateY(PI / 2).translate(-w * 0.45, y0, -d / 2), mat('#2a6ac8', 0.5), 0, 0, 0, 'bin'); return b.group; }
    if (n.includes('spool peg')) { b.add(cyl(0.008, 0.008, d * 0.9, 14), steel, 0, y0 + h * 0.5, 0, 'peg').rotation.x = PI / 2; b.add(cyl(0.014, 0.014, 0.004, 16), steel, 0, y0 + h * 0.5, d * 0.45, 'peg_cap').rotation.x = PI / 2; return b.group; }
    if (n.includes('magnetic')) { b.add(rbox(w * 0.95, 0.025, 0.02, 0.003), mat('#4a4f56', 0.4, 0.7), 0, y0 + h * 0.5, -d / 2 + 0.014, 'strip'); for (let i = 0; i < 4; i++) b.add(box(0.012, 0.008, 0.07), mat('steel', 0.3, 0.9), -w * 0.3 + i * w * 0.2, y0 + h * 0.5, 0.0, 'held_bit'); return b.group; }
    if (n.includes('paper')) { b.add(cyl(0.004, 0.004, d * 0.7, 10), steel, 0, y0 + h * 0.6, 0, 'dowel').rotation.x = PI / 2; const roll = b.pivot('paper_roll', 0, y0 + h * 0.6, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.6 }); b.add(cyl(0.025, 0.025, w * 0.6, 24), mat('#f2f2ee', 0.9), 0, 0, 0, 'roll', roll).rotation.z = PI / 2; return b.group; }
    b.add(box(w * 0.95, h * 0.95, 0.008), mat('#c9a06a', 0.8), 0, y0 + h * 0.5, -d / 2 + 0.004, 'pegboard');
    for (let i = 0; i < 6; i++) for (let j = 0; j < 4; j++) b.add(cyl(0.0025, 0.0025, 0.001, 8), mat('#2a1a10'), -w * 0.35 + i * w * 0.14, y0 + h * 0.2 + j * h * 0.2, -d / 2 + 0.0085, 'peg_hole');
    return b.group;
}

function storage(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const body = mat('#c8501a', 0.45, 0.4);
    if (n.includes('foam')) { b.add(rbox(w * 0.9, 0.03, d * 0.9, 0.004), mat('#2c2e33', 0.95), 0, y0 + 0.015, 0, 'foam'); for (let i = 0; i < 6; i++) b.add(rbox(0.035, 0.032, 0.09, 0.004), mat('#15171a', 0.95), -w * 0.3 + (i % 3) * w * 0.3, y0 + 0.016, (Math.floor(i / 3) - 0.5) * d * 0.4, 'cutout'); return b.group; }
    if (n.includes('dividers')) { for (let i = 0; i < 5; i++) b.add(box(0.002, h * 0.5, d * 0.8), mat('#e8e9ea', 0.5), -w * 0.3 + i * w * 0.15, y0 + h * 0.25, 0, 'divider'); b.add(rbox(w * 0.8, 0.003, d * 0.8, 0.001), mat('#e8e9ea', 0.5), 0, y0 + 0.0015, 0, 'tray'); return b.group; }
    if (n.includes('label')) { b.add(rbox(w * 0.3, h * 0.7, d * 0.3, 0.012), mat('#2a6ac8', 0.5), 0, y0 + h * 0.35, 0, 'body'); b.add(box(w * 0.2, 0.002, d * 0.12), mat('#9fb0a0', 0.2), 0, y0 + h * 0.71, -d * 0.05, 'display'); for (let i = 0; i < 12; i++) b.add(box(0.012, 0.003, 0.012), mat('#f2f2ee'), -0.04 + (i % 4) * 0.026, y0 + h * 0.7, d * 0.05 + Math.floor(i / 4) * 0.02, 'key'); const tape = b.pivot('label_tape', w * 0.1, y0 + h * 0.5, d * 0.16, { kind: 'slide', axis: 'z', travel: 0.03 }); b.add(box(0.012, 0.0008, 0.02), mat('#f2f2ee'), 0, 0, 0.01, 'label_strip', tape); return b.group; }
    const drawers = Number(n.match(/[357]/)?.[0] ?? (n.includes('deep') ? 2 : 3));
    const pitch=(h-0.02)/drawers;
    const steel=mat('steel');
    const liner=mat('#414a54');
    for (const side of [-1,1]) {
        b.add(rbox(w,0.01,d,0.003),body,0,side*(h/2-0.005),0,'deck');
        b.add(box(0.012,h-0.02,d),body,side*(w/2-0.006),0,0,'side');
    }
    b.add(box(w-0.024,h-0.02,0.008),body,0,0,0.004-d/2,'back');
    for (let i=0;i<drawers;i++) {
        const yy=y0+0.01+pitch*(i+0.5);
        const drawer=b.pivot('drawer_'+i,0,yy,d/2-0.032,{kind:'slide',axis:'z',travel:d*0.73});
        b.add(rbox(w-0.029,pitch-0.004,0.012,0.002),mat('#dce2e5'),0,0,0,'front',drawer);
        b.add(rbox(w*0.69,0.008,0.019,0.003),steel,0,pitch*0.22,0.014,'pull',drawer);
        b.add(box(w*0.15,pitch*0.22,0.002),mat('paper'),-w*0.26,-pitch*0.17,0.007,'label',drawer);
        b.add(box(w-0.04,0.005,d*0.85),liner,0,-pitch*0.41,-d*0.425,'floor',drawer);
        b.add(box(w-0.04,pitch*0.81,0.006),liner,0,0,-d*0.85,'rear',drawer);
        for (const sign of [-1,1]) b.add(box(0.006,pitch*0.81,d*0.85),liner,sign*(w/2-0.021),0,-d*0.425,'wall',drawer);
        if (n.includes('shallow')) for (let k=-2;k<=2;k++) b.add(box(0.003,pitch*0.75,d*0.84),steel,k*w*0.15,0,-d*0.425,'divider',drawer);
    }
    return b.group;
}

function container(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('component')) { b.add(rbox(w, h, d, 0.006), mat('#4a4f56', 0.5), 0, y0 + h / 2, 0, 'cabinet'); for (let i = 0; i < 12; i++) { const r = Math.floor(i / 4), c = i % 4; const dr = b.pivot(`drawer_${i}`, (c - 1.5) * w * 0.24, y0 + h * (0.2 + 0.28 * r), d / 2, { kind: 'slide', axis: 'z', travel: d * 0.4 }); b.add(rbox(w * 0.22, h * 0.24, 0.008, 0.003), mat('#2a6ac8', 0.45), 0, 0, 0.004, 'front', dr); b.add(box(w * 0.06, 0.006, 0.01), mat('chrome'), 0, 0, 0.012, 'pull', dr); } return b.group; }
    if (n.includes('parts tray')) { b.add(rbox(w, h * 0.35, d, 0.006), mat('#e8a02a', 0.5), 0, y0 + h * 0.17, 0, 'tray'); for (let i = 0; i < 3; i++) b.add(box(0.003, h * 0.3, d * 0.9), mat('#e8a02a', 0.5), -w * 0.25 + i * w * 0.25, y0 + h * 0.22, 0, 'divider'); return b.group; }
    if (n.includes('sortimo')) { b.add(rbox(w, h * 0.55, d, 0.012), mat('#2c2e33', 0.5), 0, y0 + h * 0.28, 0, 'case_body'); const lid = b.pivot('lid', 0, y0 + h * 0.56, -d / 2, { kind: 'hinge', axis: 'x', open_rad: -1.6, closed_rad: 0 }); b.add(rbox(w, h * 0.3, d, 0.012), mat('#2c2e33', 0.5), 0, h * 0.15, d / 2, 'lid_shell', lid); for (const s of [-1, 1]) b.add(box(0.03, 0.02, 0.01), mat('#c8201a'), s * w * 0.3, y0 + h * 0.56, d / 2, 'latch'); return b.group; }
    const tote = n.includes('tote');
    b.add(extrude([[-w / 2, 0], [w / 2, 0], [w / 2 + 0.01, h * 0.85], [-w / 2 - 0.01, h * 0.85]] as P2[], d * 0.9, 0.006).translate(0, 0, -d * 0.45), mat(tote ? '#2a8a4a' : '#e8e9ea', 0.35, 0.1), 0, y0, 0, 'tub');
    const lid = b.pivot('lid', 0, y0 + h * 0.85, -d * 0.45, { kind: 'hinge', axis: 'x', open_rad: -1.5, closed_rad: 0 });
    b.add(rbox(w * 1.02, 0.008, d * 0.92, 0.003), mat(tote ? '#2a8a4a' : '#cfe3ef', 0.3), 0, 0.004, d * 0.45, 'lid_panel', lid);
    return b.group;
}

function room_unit(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const metal = mat('#3a4a6a', 0.45, 0.6);
    if (n.includes('shelf')) { for (const sx of [-1, 1]) for (const sz of [-1, 1]) b.add(box(0.03, h, 0.03), metal, sx * (w / 2 - 0.015), y0 + h / 2, sz * (d / 2 - 0.015), 'post'); for (let i = 0; i < 5; i++) b.add(box(w, 0.025, d), mat('wood', 0.7), 0, y0 + 0.02 + (i / 4) * (h - 0.05), 0, 'shelf'); return b.group; }
    if (n.includes('cart')) { b.add(box(w, 0.025, d), mat('#6a6a68', 0.4, 0.7), 0, y0 + h * 0.2, 0, 'lower_tray'); b.add(box(w, 0.025, d), mat('#6a6a68', 0.4, 0.7), 0, y0 + h * 0.85, 0, 'top_tray'); for (const sx of [-1, 1]) for (const sz of [-1, 1]) { b.add(box(0.025, h * 0.85, 0.025), metal, sx * (w / 2 - 0.013), y0 + h * 0.5, sz * (d / 2 - 0.013), 'post'); b.add(cyl(0.035, 0.035, 0.03, 18), mat('#15171a'), sx * (w / 2 - 0.02), y0 + 0.04, sz * (d / 2 - 0.02), 'caster').rotation.z = PI / 2; } b.add(cyl(0.012, 0.012, d * 0.9, 12), metal, -w / 2 + 0.01, y0 + h * 0.95, 0, 'push_bar').rotation.x = PI / 2; return b.group; }
    if (n.includes('sheet rack')) { for (let i = 0; i < 6; i++) b.add(box(0.004, h * 0.8, d * 0.9), mat(['#c9a06a', '#c0c4c8', '#e8c02a'][i % 3], 0.6), -w * 0.35 + i * w * 0.14, y0 + h * 0.5, 0, 'stored_sheet'); b.add(box(w, 0.03, d), metal, 0, y0 + 0.015, 0, 'base'); for (let i = 0; i < 7; i++) b.add(box(0.01, h * 0.8, 0.02), metal, -w * 0.42 + i * w * 0.14, y0 + h * 0.45, d * 0.45, 'slot_divider'); return b.group; }
    if (n.includes('bar rack')) { for (const sx of [-1, 1]) b.add(box(0.04, h, d), metal, sx * (w / 2 - 0.02), y0 + h / 2, 0, 'side_frame'); for (let i = 0; i < 5; i++) { b.add(cyl(0.012, 0.012, w * 0.95, 14), mat(i % 2 ? 'steel' : 'brass', 0.4, 0.9), 0, y0 + h * 0.2 + i * h * 0.15, d * 0.3 * (i % 2 ? 1 : -1), 'stored_bar').rotation.z = PI / 2; b.add(box(0.012, 0.05, 0.1), metal, -w * 0.2, y0 + h * 0.2 + i * h * 0.15 - 0.02, d * 0.3 * (i % 2 ? 1 : -1), 'support_arm'); } return b.group; }
    if (n.includes('enclosure')) { for (const sx of [-1, 1]) for (const sz of [-1, 1]) b.add(box(0.035, h, 0.035), metal, sx * (w / 2 - 0.018), y0 + h / 2, sz * (d / 2 - 0.018), 'post'); for (const s of [-1, 1]) b.add(box(0.004, h * 0.95, d * 0.95), mat('#cfe3ef', 0.06, 0), s * w * 0.49, y0 + h * 0.5, 0, 'side_panel'); b.add(box(w * 0.95, h * 0.95, 0.004), mat('#cfe3ef', 0.06, 0), 0, y0 + h * 0.5, -d * 0.49, 'back_panel'); b.add(box(w, 0.012, d), metal, 0, y0 + h - 0.006, 0, 'roof'); const door = b.pivot('door', -w * 0.48, y0 + h * 0.5, d * 0.49, { kind: 'hinge', axis: 'y', open_rad: -1.7, closed_rad: 0 }); b.add(box(w * 0.96, h * 0.93, 0.004), mat('#cfe3ef', 0.06, 0), w * 0.48, 0, 0, 'door_panel', door); b.add(box(0.015, 0.12, 0.015), mat('black_oxide'), w * 0.92, 0, 0.01, 'handle', door); return b.group; }
    // machine stand
    b.add(box(w * 0.95, 0.04, d * 0.95), mat('#2c2e33', 0.5, 0.5), 0, y0 + h - 0.02, 0, 'top_plate');
    for (const sx of [-1, 1]) for (const sz of [-1, 1]) { b.add(box(0.05, h - 0.05, 0.05), metal, sx * (w / 2 - 0.04), y0 + (h - 0.05) / 2, sz * (d / 2 - 0.04), 'leg'); const foot = b.pivot(`level_foot_${sx}_${sz}`, sx * (w / 2 - 0.04), y0 + 0.01, sz * (d / 2 - 0.04), { kind: 'spin', axis: 'y', per_click_rad: 0.8 }); b.add(cyl(0.025, 0.03, 0.015, 16), mat('rubber'), 0, 0, 0, 'pad', foot); }
    b.add(box(w * 0.9, 0.03, 0.03), metal, 0, y0 + h * 0.3, -d / 2 + 0.04, 'cross_brace');
    return b.group;
}

function decoration(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('stool')) { b.add(cyl(w * 0.4, w * 0.4, 0.04, 28), mat('#2c2e33', 0.7), 0, y0 + h * 0.95, 0, 'seat'); for (let i = 0; i < 3; i++) { const a = (i / 3) * PI * 2; b.add(cyl(0.008, 0.008, h * 0.95, 8), mat('chrome'), Math.cos(a) * w * 0.28, y0 + h * 0.47, Math.sin(a) * w * 0.28, 'leg').rotation.z = Math.cos(a) * 0.12; } b.add(new THREE.TorusGeometry(w * 0.3, 0.004, 6, 28), mat('chrome'), 0, y0 + h * 0.35, 0, 'foot_ring').rotation.x = PI / 2; return b.group; }
    if (n.includes('anti-fatigue')) { b.add(rbox(w * 0.95, 0.02, d * 0.6, 0.008), mat('#2c2e33', 0.8), 0, y0 + 0.01, 0, 'mat'); for (let i = 0; i < 6; i++) b.add(box(w * 0.9, 0.0015, 0.006), mat('#e8c02a'), 0, y0 + 0.021, (i - 2.5) * d * 0.09, 'stripe'); return b.group; }
    if (n.includes('clock')) { b.add(cyl(w * 0.4, w * 0.4, 0.03, 40), mat('#2c2e33', 0.5), 0, y0 + h * 0.5, 0, 'frame').rotation.x = PI / 2; b.add(cyl(w * 0.37, w * 0.37, 0.002, 40), mat('#f2f2ee', 0.6), 0, y0 + h * 0.5, 0.0155, 'face').rotation.x = PI / 2; for (let i = 0; i < 12; i++) { const a = (i / 12) * PI * 2; b.add(box(0.003, 0.012, 0.001), mat('#15171a'), Math.sin(a) * w * 0.31, y0 + h * 0.5 + Math.cos(a) * w * 0.31, 0.0172, 'hour_mark').rotation.z = -a; } const hh = b.pivot('hour_hand', 0, y0 + h * 0.5, 0.019, { kind: 'spin', axis: 'z', per_click_rad: 0.5 }); b.add(box(0.005, w * 0.2, 0.001), mat('#15171a'), 0, w * 0.1, 0, 'hour', hh); const mh = b.pivot('minute_hand', 0, y0 + h * 0.5, 0.0205, { kind: 'spin', axis: 'z', per_click_rad: 0.9 }); b.add(box(0.003, w * 0.3, 0.001), mat('#15171a'), 0, w * 0.15, 0, 'minute', mh); return b.group; }
    if (n.includes('whiteboard')) { b.add(rbox(w * 0.95, h * 0.7, 0.02, 0.003), mat('#9fa4a9', 0.4, 0.8), 0, y0 + h * 0.55, 0, 'frame'); b.add(box(w * 0.9, h * 0.65, 0.004), mat('#f8f8f6', 0.3), 0, y0 + h * 0.55, 0.011, 'board'); b.add(box(w * 0.4, 0.012, 0.012), mat('#9fa4a9'), 0, y0 + h * 0.18, 0.02, 'marker_tray'); for (let i = 0; i < 3; i++) b.add(cyl(0.004, 0.004, 0.04, 8), mat(['#c8201a', '#2a6ac8', '#15171a'][i]), -0.04 + i * 0.04, y0 + h * 0.2, 0.026, 'marker').rotation.z = PI / 2; return b.group; }
    if (n.includes('calendar')) { b.add(box(w * 0.55, h * 0.8, 0.006), mat('#f2f2ee', 0.8), 0, y0 + h * 0.5, 0, 'page'); b.add(box(w * 0.55, h * 0.3, 0.007), mat('#2a6ac8', 0.6), 0, y0 + h * 0.75, 0.0005, 'photo'); for (let i = 0; i < 5; i++) for (let j = 0; j < 7; j++) b.add(box(w * 0.05, h * 0.04, 0.0008), mat('#2c2e33', 0.7), (j - 3) * w * 0.07, y0 + h * 0.5 - i * h * 0.08, 0.0035, 'day'); const flip = b.pivot('page_flip', 0, y0 + h * 0.9, 0.004, { kind: 'hinge', axis: 'x', open_rad: -1.2, closed_rad: 0 }); b.add(box(w * 0.55, h * 0.78, 0.002), mat('#f2f2ee', 0.8), 0, -h * 0.4, 0, 'next_page', flip); return b.group; }
    if (n.includes('poster')) { b.add(box(w * 0.55, h * 0.85, 0.003), mat('#f2f2ee', 0.8), 0, y0 + h * 0.5, 0, 'paper'); b.add(box(w * 0.5, h * 0.55, 0.0035), mat('#2a6ac8', 0.6), 0, y0 + h * 0.58, 0.0003, 'art'); b.add(box(w * 0.3, h * 0.03, 0.0035), mat('#15171a', 0.7), 0, y0 + h * 0.2, 0.0003, 'caption'); return b.group; }
    if (n.includes('plant')) { b.add(lathe([[0.0001, 0], [w * 0.2, 0], [w * 0.28, h * 0.3], [w * 0.3, h * 0.32], [0.0001, h * 0.32]], 24), mat('#c8501a', 0.8), 0, y0, 0, 'pot'); b.add(cyl(w * 0.28, w * 0.28, 0.003, 24), mat('#4a3020', 0.95), 0, y0 + h * 0.31, 0, 'soil'); for (let i = 0; i < 9; i++) { const a = (i / 9) * PI * 2; const L = h * (0.4 + 0.1 * (i % 3)); const leaf = b.add(new THREE.SphereGeometry(w * 0.1, 12, 8), mat(i % 2 ? '#2c9a52' : '#3aae60', 0.7), Math.cos(a) * w * 0.12, y0 + h * 0.32 + L * 0.7, Math.sin(a) * w * 0.12, 'leaf'); leaf.scale.set(0.5, 1.8, 0.2); leaf.rotation.set(Math.sin(a) * 0.4, -a, Math.cos(a) * 0.4); } return b.group; }
    if (n.includes('mug')) { b.add(lathe([[0.0001, 0], [w * 0.2, 0], [w * 0.22, h * 0.02], [w * 0.22, h * 0.85], [w * 0.2, h * 0.85]], 28), mat('#f2f2ee', 0.3), 0, y0, 0, 'mug'); b.add(cyl(w * 0.2, w * 0.2, 0.002, 28), mat('#3a2010', 0.2), 0, y0 + h * 0.78, 0, 'coffee'); b.add(new THREE.TorusGeometry(h * 0.2, 0.006, 8, 18, PI), mat('#f2f2ee', 0.3), w * 0.22, y0 + h * 0.45, 0, 'handle').rotation.z = -PI / 2; return b.group; }
    if (n.includes('radio')) { b.add(rbox(w * 0.9, h * 0.6, d * 0.4, 0.012), mat('#8a5a3a', 0.6), 0, y0 + h * 0.3, 0, 'case'); b.add(cyl(h * 0.15, h * 0.15, 0.004, 24), mat('#2c2e33', 0.9), -w * 0.25, y0 + h * 0.3, d * 0.2, 'speaker').rotation.x = PI / 2; b.add(box(w * 0.3, h * 0.12, 0.003), mat('#e8d8a0', 0.4), w * 0.15, y0 + h * 0.4, d * 0.205, 'dial_window'); const k = b.pivot('tuning_knob', w * 0.3, y0 + h * 0.18, d * 0.2, { kind: 'spin', axis: 'z', per_click_rad: 0.7 }); b.add(cyl(0.012, 0.012, 0.012, 18), mat('#e8d8a0', 0.5), 0, 0, 0.006, 'knob', k).rotation.x = PI / 2; const ant = b.pivot('antenna', w * 0.35, y0 + h * 0.6, 0, { kind: 'hinge', axis: 'z', open_rad: -0.4, closed_rad: 0 }); b.add(cyl(0.002, 0.002, h * 0.5, 6), mat('chrome'), 0, h * 0.25, 0, 'rod', ant); return b.group; }
    // workshop cat
    b.add(new THREE.SphereGeometry(w * 0.22, 18, 14), mat('#e8a050', 0.9), 0, y0 + h * 0.22, 0, 'body').scale.set(1.3, 1, 1);
    b.add(new THREE.SphereGeometry(w * 0.13, 16, 12), mat('#e8a050', 0.9), w * 0.24, y0 + h * 0.46, 0, 'head');
    for (const s of [-1, 1]) { b.add(new THREE.ConeGeometry(w * 0.04, w * 0.07, 4), mat('#e8a050', 0.9), w * 0.24, y0 + h * 0.6, s * w * 0.08, 'ear'); b.add(new THREE.SphereGeometry(w * 0.018, 8, 6), mat('#2c9a52', 0.2), w * 0.35, y0 + h * 0.5, s * w * 0.05, 'eye'); }
    const tail = b.pivot('tail', -w * 0.28, y0 + h * 0.2, 0, { kind: 'hinge', axis: 'z', open_rad: 0.7, closed_rad: -0.1 });
    b.add(tube([[0, 0, 0], [-w * 0.1, h * 0.1, 0], [-w * 0.14, h * 0.3, 0]], w * 0.025, 20), mat('#e8a050', 0.9), 0, 0, 0, 'tail_curve', tail);
    return b.group;
}

/** Blank slate before the player writes on it in the room. */
function name_plate(_source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    b.add(rbox(w, h, d - 0.001, 0.003), mat('#3a404b'), 0, 0, -0.0005, 'frame');
    b.add(rbox(w - 0.008, h - 0.008, 0.001, 0.0004), mat('#20242b'), 0, 0, d / 2 - 0.0005, 'slate');
    return b.group;
}

export const FURNITURE_RULES: ModelRule[] = [
    { name: 'name_plate', match: re(/^name_plate$/), build: name_plate, pose: { az: -32, el: 20 } },
    { name: 'housekeeping', match: re(/^housekeeping_/), build: housekeeping, pose: { az: -30, el: 24 } },
    { name: 'industrial', match: re(/^dust_gear_/), build: industrial, pose: { az: -30, el: 22 } },
    { name: 'air_gear', match: re(/^air_gear_/), build: air_gear, pose: { az: -30, el: 28, zoom: 1.0 } },
    { name: 'coolant_gear', match: re(/^coolant_gear_/), build: coolant_gear, pose: { az: -30, el: 26 } },
    { name: 'vacuum_gear', match: re(/^vacuum_gear_/), build: vacuum_gear, pose: { az: -30, el: 28 } },
    { name: 'workbench', match: re(/^workbench_/), build: workbench, pose: { az: -32, el: 24 } },
    { name: 'wall_hanger', match: re(/^wall_hanger_/), build: wall_hanger, pose: { az: -35, el: 20, zoom: 1.1 } },
    { name: 'storage', match: re(/^storage_unit_/), build: storage, pose: { az: -32, el: 24 } },
    { name: 'container', match: re(/^container_/), build: container, pose: { az: -32, el: 28 } },
    { name: 'room_unit', match: re(/^room_unit_/), build: room_unit, pose: { az: -32, el: 22 } },
    { name: 'decoration', match: re(/^decoration_/), build: decoration, pose: { az: -28, el: 18 } },
];
