// External
import * as THREE from 'three';

// Ours
import { Builder, box, cyl, extrude, lathe, mat, rbox, tube } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const re = (r: RegExp) => (s: ModelSource): boolean => r.test(s.id);
type P2 = [number, number];

function pnp_nozzle(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('rack')) { b.add(rbox(w * 0.95, h * 0.2, d * 0.95, 0.002), mat('#2c2e33'), 0, y0 + h * 0.1, 0, 'base'); for (let i = 0; i < 6; i++) b.add(lathe([[0.0003, 0], [0.002, 0], [0.003, 0.015], [0.003, 0.03]], 14), mat('steel', 0.3, 0.9), -0.008 + (i % 3) * 0.008, y0 + h * 0.2, (i < 3 ? -1 : 1) * 0.005, 'nozzle'); return b.group; }
    const k = parseInt(/(\d{3})/.exec(n)?.[1] ?? '501') - 500;
    const tipR = 0.0004 + k * 0.00035;
    const noz = b.pivot('nozzle', 0, y0, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.8 });
    b.add(lathe([[0.0003, 0], [tipR, 0], [tipR + 0.0008, 0.003], [0.0025, 0.012], [0.0035, 0.013], [0.0035, 0.02], [0.0025, 0.021], [0.0025, h * 0.95]], 24), mat('steel', 0.25, 0.95), 0, 0, 0, 'body', noz);
    b.add(cyl(0.0042, 0.0042, 0.004, 20), mat('brass', 0.3, 0.9), 0, 0.017, 0, 'flange', noz);
    return b.group;
}

function pnp_feeder(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('tray')) { b.add(rbox(w * 0.9, h * 0.2, d * 3, 0.002), mat('#2c2e33'), 0, y0 + h * 0.1, 0, 'tray'); for (let i = 0; i < 24; i++) b.add(box(0.006, 0.003, 0.006), mat('#15171a'), -w * 0.4 + (i % 8) * 0.012, y0 + h * 0.22, (Math.floor(i / 8) - 1) * d * 0.5, 'part'); return b.group; }
    if (n.includes('tube')) { b.add(box(w * 0.9, 0.003, d * 0.8), mat('#2c2e33'), 0, y0 + 0.0015, 0, 'rail'); b.add(extrude([[-0.007, 0], [0.007, 0], [0.007, 0.012], [-0.007, 0.012]] as P2[], w * 0.8, 0.002).rotateY(PI / 2), mat('glass', 0.1, 0), -w * 0.4, y0 + 0.004, -0.007, 'tube'); return b.group; }
    if (n.includes('vibratory')) { b.add(cyl(w * 0.2, w * 0.25, h * 0.35, 28), mat('#2c2e33'), -w * 0.2, y0 + h * 0.2, 0, 'bowl'); const bowl = b.pivot('vibrate', -w * 0.2, y0 + h * 0.4, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.4 }); b.add(new THREE.TorusGeometry(w * 0.18, 0.003, 6, 36), mat('steel'), 0, 0, 0, 'ramp', bowl).rotation.x = PI / 2; b.add(box(w * 0.4, 0.003, 0.012), mat('steel'), w * 0.2, y0 + h * 0.3, 0, 'track'); return b.group; }
    const wid = parseInt(/(\d+)\s*mm/.exec(n)?.[1] ?? '8');
    b.add(rbox(w * 0.95, h * 0.7, 0.03, 0.003), mat(n.includes('powered') ? '#1f56c8' : '#2c2e33', 0.5), 0, y0 + h * 0.4, 0, 'body');
    b.add(box(w * 0.8, 0.0005, wid * 0.001), mat('#e8e0c0', 0.8), 0, y0 + h * 0.76, 0, 'carrier_tape');
    for (let i = 0; i < 20; i++) b.add(box(0.001, 0.0008, 0.0012), mat('#15171a'), -w * 0.4 + i * 0.012, y0 + h * 0.762, 0, 'component');
    const lever = b.pivot('advance_lever', w * 0.3, y0 + h * 0.5, 0.017, { kind: 'hinge', axis: 'z', open_rad: -0.5, closed_rad: 0 });
    b.add(box(0.03, 0.005, 0.004), mat('#c8201a'), 0.015, 0, 0, 'lever_arm', lever);
    const sp = b.pivot('reel_hub', -w * 0.35, y0 + h * 0.45, 0.017, { kind: 'spin', axis: 'z', per_click_rad: 0.5 });
    b.add(cyl(0.012, 0.012, 0.004, 20), mat('steel'), 0, 0, 0, 'hub', sp).rotation.x = PI / 2;
    return b.group;
}

function reel(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const R = Math.min(w, d) / 2;
    if (n.includes('tray')) { b.add(rbox(w * 0.9, 0.006, d * 0.9, 0.002), mat('#2c2e33'), 0, -h / 2 + 0.003, 0, 'tray'); for (let i = 0; i < 20; i++) b.add(box(0.008, 0.002, 0.008), mat('#15171a'), -w * 0.35 + (i % 5) * 0.03, -h / 2 + 0.007, (Math.floor(i / 5) - 1.5) * 0.03, 'qfp'); return b.group; }
    if (n.includes('strip')) { b.add(box(w * 0.9, 0.001, 0.012), mat('#e8e0c0', 0.8), 0, -h / 2 + 0.0005, 0, 'strip'); for (let i = 0; i < 16; i++) b.add(box(0.004, 0.0015, 0.004), mat('#15171a'), -w * 0.4 + i * 0.01, -h / 2 + 0.0015, 0, 'part'); return b.group; }
    const body = n.includes('led') ? '#f2d84a' : n.includes('capacitor') ? '#b8805a' : n.includes('diode') || n.includes('sot') || n.includes('soic') ? '#101214' : '#15171a';
    const s = b.pivot('reel', 0, 0, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.5 });
    for (const sg of [-1, 1]) b.add(lathe([[R * 0.2, 0], [R, 0], [R, 0.0012], [R * 0.2, 0.0012]], 56), mat('#4a8fd0', 0.3, 0), 0, sg * (h / 2 - 0.0006), 0, 'flange', s);
    b.add(cyl(R * 0.3, R * 0.3, h, 32), mat('#4a8fd0', 0.3, 0), 0, 0, 0, 'hub', s);
    b.add(cyl(R * 0.82, R * 0.82, h * 0.7, 56), mat('#e8e0c0', 0.8), 0, 0, 0, 'wound_tape', s);
    for (let i = 0; i < 30; i++) { const a = (i / 30) * PI * 2; b.add(box(0.004, h * 0.55, 0.003), mat(body, 0.4), Math.cos(a) * R * 0.83, 0, Math.sin(a) * R * 0.83, 'part', s).rotation.y = -a; }
    return b.group;
}

function pcb(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const clad = n.includes('copper');
    const fr1 = n.includes('fr1');
    const base = clad ? '#b87333' : fr1 ? '#c8a878' : '#1f6b3a';
    b.add(rbox(w, h, d, 0.0004), mat(base, clad ? 0.35 : 0.5, clad ? 0.8 : 0.1), 0, y0 + h / 2, 0, 'board');
    if (n.includes('double')) b.add(box(w * 0.99, 0.0001, d * 0.99), mat('#b87333', 0.35, 0.8), 0, y0 - 0.00005, 0, 'bottom_copper');
    if (!clad && !fr1) {
        for (let i = 0; i < 14; i++) { const x = ((i * 37) % 100) / 100 - 0.5, z = ((i * 53) % 100) / 100 - 0.5; b.add(box(w * 0.18, 0.0001, 0.0006), mat('#d8c058', 0.3, 0.9), x * w * 0.8, y0 + h + 0.00005, z * d * 0.8, 'trace'); }
        for (let i = 0; i < 8; i++) { const x = ((i * 29 + 7) % 100) / 100 - 0.5, z = ((i * 41 + 3) % 100) / 100 - 0.5; b.add(cyl(0.0012, 0.0012, 0.0002, 12), mat('#d8c058', 0.3, 0.9), x * w * 0.8, y0 + h + 0.0001, z * d * 0.8, 'pad'); }
        for (const sx of [-1, 1]) for (const sz of [-1, 1]) b.add(cyl(0.0018, 0.0018, 0.0003, 14), mat('#15171a'), sx * (w / 2 - 0.004), y0 + h, sz * (d / 2 - 0.004), 'mount_hole');
    }
    return b.group;
}

function paste_tools(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('stencil frame')) { b.add(extrude([[-w / 2, 0], [w / 2, 0], [w / 2, d], [-w / 2, d], [-w / 2, 0.012], [-w / 2 + 0.012, 0.012], [-w / 2 + 0.012, d - 0.012], [w / 2 - 0.012, d - 0.012], [w / 2 - 0.012, 0.012], [-w / 2, 0.012]] as P2[], 0.006, 0.001).rotateX(-PI / 2), mat('aluminium', 0.4, 0.85), 0, y0, -d / 2, 'frame'); b.add(box(w * 0.9, 0.0005, d * 0.9), mat('steel', 0.2, 0.95), 0, y0 + 0.003, 0, 'mesh'); return b.group; }
    if (n.includes('stencil')) { b.add(box(w * 0.9, 0.0008, d * 0.9), mat('steel', 0.2, 0.95), 0, y0 + 0.0004, 0, 'foil'); for (let i = 0; i < 30; i++) b.add(box(0.006, 0.001, 0.003), mat('#15171a'), -w * 0.35 + (i % 10) * 0.016, y0 + 0.0009, (Math.floor(i / 10) - 1) * 0.02, 'aperture'); return b.group; }
    if (n.includes('squeegee')) { b.add(box(w * 0.55, 0.003, 0.006), mat('steel', 0.25, 0.95), 0, y0 + 0.012, 0, 'blade'); b.add(rbox(w * 0.55, 0.016, 0.012, 0.004), mat('#2c2e33'), 0, y0 + 0.022, 0, 'handle'); return b.group; }
    if (n.includes('jar')) { b.add(cyl(0.03, 0.03, 0.025, 28), mat('#c0c4c8', 0.3, 0.9), 0, y0 + 0.0125, 0, 'jar'); const lid = b.pivot('lid', 0, y0 + 0.025, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.9 }); b.add(cyl(0.031, 0.031, 0.006, 28), mat('#c8201a'), 0, 0.003, 0, 'lid_disc', lid); return b.group; }
    if (n.includes('syringe')) { b.add(cyl(0.007, 0.007, 0.06, 18), mat('glass', 0.1, 0), 0, y0 + 0.04, 0, 'barrel').rotation.z = PI / 2; b.add(cyl(0.005, 0.005, 0.05, 14), mat('#b8b8b0', 0.4, 0.6), 0, y0 + 0.04, 0, 'paste').rotation.z = PI / 2; const pl = b.pivot('plunger', -0.03, y0 + 0.04, 0, { kind: 'slide', axis: 'x', travel: 0.03 }); b.add(cyl(0.004, 0.004, 0.04, 10), mat('white_plastic'), -0.02, 0, 0, 'rod', pl).rotation.z = PI / 2; b.add(cyl(0.01, 0.01, 0.003, 18), mat('white_plastic'), -0.04, 0, 0, 'thumb_pad', pl).rotation.z = PI / 2; b.add(lathe([[0.003, 0], [0.0005, 0.02]], 10), mat('steel'), 0.045, y0 + 0.04, 0, 'tip').rotation.z = -PI / 2; return b.group; }
    if (n.includes('camera')) { b.add(rbox(0.05, 0.03, 0.05, 0.004), mat('#2c2e33'), 0, y0 + 0.015, 0, 'housing'); b.add(cyl(0.014, 0.014, 0.012, 22), mat('glass', 0.05, 0.3), 0, y0 + 0.036, 0, 'lens'); b.add(tube([[0.025, y0 + 0.015, 0], [0.05, y0 + 0.01, 0.03], [0.08, y0 + 0.003, 0.05]], 0.0025, 24), mat('#101214'), 0, 0, 0, 'usb_cable'); return b.group; }
    if (n.includes('calibration')) { b.add(rbox(w * 0.6, 0.004, d * 0.7, 0.001), mat('#f2f2ee', 0.8), 0, y0 + 0.002, 0, 'plate'); for (let i = 0; i < 25; i++) b.add(cyl(0.003, 0.003, 0.0003, 14), mat('#15171a'), (i % 5 - 2) * 0.02, y0 + 0.0042, (Math.floor(i / 5) - 2) * 0.02, 'dot'); return b.group; }
    for (let i = 0; i < 4; i++) { b.add(box(0.05, 0.001, 0.035), mat('#f2f2ee', 0.8), (i % 2 - 0.5) * 0.06, y0 + 0.0005 + i * 0.001, (Math.floor(i / 2) - 0.5) * 0.045, 'card'); b.add(cyl(0.004, 0.004, 0.0003, 14), mat('#15171a'), (i % 2 - 0.5) * 0.06, y0 + 0.0012 + i * 0.001, (Math.floor(i / 2) - 0.5) * 0.045, 'fiducial'); }
    return b.group;
}

function solder_gear(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    if (n.includes('reflow')) { b.add(rbox(w * 0.9, h * 0.8, d * 0.85, 0.008), mat('#2c2e33', 0.5), 0, y0 + h * 0.4, 0, 'oven'); const door = b.pivot('door', 0, y0 + h * 0.2, d * 0.43, { kind: 'hinge', axis: 'x', open_rad: -1.4, closed_rad: 0 }); b.add(rbox(w * 0.7, h * 0.4, 0.008, 0.004), mat('#8a5a3a', 0.2, 0), 0, h * 0.2, 0, 'door_glass', door); b.add(box(w * 0.2, 0.001, 0.003), mat('#2a3a2a'), w * 0.3, y0 + h * 0.65, d * 0.43, 'display'); return b.group; }
    if (n.includes('hot plate')) { b.add(rbox(w * 0.8, h * 0.4, d * 0.8, 0.006), mat('#2c2e33', 0.5), 0, y0 + h * 0.2, 0, 'base'); b.add(box(w * 0.6, 0.004, d * 0.6), mat('aluminium', 0.3, 0.9), 0, y0 + h * 0.42, 0, 'plate'); const k = b.pivot('temperature_knob', w * 0.3, y0 + h * 0.2, d * 0.41, { kind: 'detent', axis: 'z', steps: 8, step_rad: 0.6 }); b.add(cyl(0.012, 0.012, 0.008, 20), mat('black_oxide'), 0, 0, 0, 'knob', k).rotation.x = PI / 2; return b.group; }
    if (n.includes('iron')) { b.add(rbox(w * 0.5, h * 0.4, d * 0.7, 0.006), mat('#2c2e33', 0.5), -w * 0.15, y0 + h * 0.2, 0, 'station'); const k = b.pivot('temperature_dial', -w * 0.15, y0 + h * 0.4, d * 0.15, { kind: 'spin', axis: 'y', per_click_rad: 0.4 }); b.add(cyl(0.016, 0.016, 0.008, 24), mat('black_oxide'), 0, 0.004, 0, 'dial', k); b.add(extrude([[0, 0], [0.004, 0], [0.004, 0.06], [0, 0.06]] as P2[], 0.008, 0.001).rotateZ(-0.0), steel, w * 0.2, y0 + h * 0.35, 0, 'stand'); b.add(cyl(0.007, 0.007, w * 0.35, 14), mat('rubber'), w * 0.25, y0 + h * 0.3, 0, 'iron_handle').rotation.z = PI / 2; b.add(lathe([[0.003, 0], [0.0004, 0.014]], 10), mat('copper'), w * 0.43, y0 + h * 0.3, 0, 'tip').rotation.z = -PI / 2; return b.group; }
    if (n.includes('hot-air')) { b.add(rbox(w * 0.5, h * 0.5, d * 0.7, 0.006), mat('#2c2e33'), -w * 0.1, y0 + h * 0.25, 0, 'station'); b.add(cyl(0.012, 0.012, 0.1, 16), mat('#c8501a'), w * 0.2, y0 + h * 0.4, 0, 'wand').rotation.z = PI / 2; b.add(cyl(0.008, 0.008, 0.03, 16), steel, w * 0.3, y0 + h * 0.4, 0, 'nozzle').rotation.z = PI / 2; b.add(tube([[-w * 0.1, y0 + h * 0.4, d * 0.3], [w * 0.0, y0 + h * 0.2, d * 0.4], [w * 0.15, y0 + h * 0.4, 0]], 0.005, 40), mat('#101214'), 0, 0, 0, 'hose'); return b.group; }
    if (n.includes('solder') && !n.includes('desolder')) { const spool = b.pivot('solder_spool', 0, y0 + h * 0.5, 0, { kind: 'spin', axis: 'z', per_click_rad: 0.6 }); b.add(cyl(0.035, 0.035, 0.03, 28), mat('#c0c4c8', 0.3, 0.9), 0, 0, 0, 'wire_wound', spool).rotation.x = PI / 2; b.add(cyl(0.012, 0.012, 0.034, 18), mat('#2c2e33'), 0, 0, 0, 'core', spool).rotation.x = PI / 2; for (const s of [-1, 1]) b.add(cyl(0.04, 0.04, 0.002, 28), mat('#c8201a'), 0, 0, s * 0.016, 'flange', spool); return b.group; }
    if (n.includes('flux')) { b.add(cyl(0.012, 0.012, 0.07, 18), mat('#e8d8a0', 0.4, 0.1), 0, y0 + 0.035, 0, 'syringe'); b.add(cyl(0.003, 0.003, 0.015, 10), mat('#c8a02a'), 0, y0 + 0.077, 0, 'tip'); return b.group; }
    if (n.includes('wick')) { const r = b.pivot('wick_roll', 0, y0 + 0.02, 0, { kind: 'spin', axis: 'z', per_click_rad: 0.6 }); b.add(cyl(0.018, 0.018, 0.01, 24), mat('#c87a3a', 0.8, 0.5), 0, 0, 0, 'braid_roll', r).rotation.x = PI / 2; b.add(box(0.06, 0.0012, 0.0025), mat('#c87a3a', 0.8, 0.5), 0.045, -0.018, 0, 'braid_tail'); return b.group; }
    if (n.includes('magnifier')) { b.add(rbox(w * 0.3, 0.012, d * 0.4, 0.004), mat('#2c2e33'), 0, y0 + 0.006, 0, 'base'); b.add(cyl(0.005, 0.005, h * 0.7, 12), mat('chrome'), 0, y0 + h * 0.4, 0, 'arm'); const lens = b.pivot('lens_head', 0, y0 + h * 0.78, 0, { kind: 'hinge', axis: 'x', open_rad: 0.7, closed_rad: 0 }); b.add(new THREE.TorusGeometry(0.05, 0.006, 8, 36), mat('#2c2e33'), 0, 0, 0.0, 'ring', lens); b.add(cyl(0.05, 0.05, 0.003, 36), mat('glass', 0.02, 0), 0, 0, 0, 'lens', lens).rotation.x = PI / 2; return b.group; }
    if (n.includes('esd')) { b.add(rbox(w * 0.9, 0.003, d * 0.9, 0.0008), mat('#2a2d33', 0.7), 0, y0 + 0.0015, 0, 'mat'); b.add(cyl(0.005, 0.005, 0.004, 14), mat('chrome'), -w * 0.4, y0 + 0.005, d * 0.4, 'snap'); return b.group; }
    if (n.includes('wrist')) { b.add(new THREE.TorusGeometry(0.03, 0.007, 8, 32), mat('#2a2d33', 0.7), 0, y0 + 0.007, 0, 'band').rotation.x = PI / 2; b.add(tube([[0.03, y0 + 0.007, 0], [0.08, y0 + 0.004, 0.03], [0.12, y0 + 0.003, 0.0]], 0.0015, 30), mat('#c8201a'), 0, 0, 0, 'cord'); b.add(cyl(0.004, 0.004, 0.006, 10), mat('chrome'), 0.12, y0 + 0.003, 0, 'plug'); return b.group; }
    if (n.includes('third hand')) { b.add(rbox(w * 0.5, 0.01, d * 0.4, 0.003), mat('#2c2e33'), 0, y0 + 0.005, 0, 'base'); for (const s of [-1, 1]) { const arm = b.pivot(s < 0 ? 'arm_a' : 'arm_b', s * w * 0.12, y0 + 0.012, 0, { kind: 'hinge', axis: 'z', open_rad: s * 0.5, closed_rad: 0 }); b.add(cyl(0.004, 0.004, h * 0.6, 10), mat('chrome'), 0, h * 0.3, 0, 'rod', arm); b.add(cyl(0.007, 0.007, 0.014, 14), mat('#c8201a'), 0, h * 0.62, 0, 'alligator_clip', arm).rotation.z = PI / 2; } b.add(new THREE.SphereGeometry(0.03, 20, 16), mat('glass', 0.05, 0), 0, y0 + 0.08, 0, 'magnifier'); return b.group; }
    // microscope
    b.add(rbox(w * 0.5, 0.014, d * 0.7, 0.004), mat('#e8e9ea', 0.4), 0, y0 + 0.007, 0, 'base');
    b.add(box(0.02, h * 0.75, 0.02), mat('#e8e9ea', 0.4), -w * 0.15, y0 + h * 0.4, 0, 'column');
    const head = b.pivot('focus_head', 0, y0 + h * 0.55, 0, { kind: 'slide', axis: 'y', travel: 0.02 });
    b.add(cyl(0.017, 0.017, 0.09, 22), mat('#2c2e33'), -w * 0.04, 0.0, 0.0, 'tube', head).rotation.z = 0.0;
    b.add(cyl(0.006, 0.006, 0.02, 12), mat('chrome'), -w * 0.04, -0.05, 0, 'objective', head);
    b.add(cyl(0.01, 0.01, 0.02, 14), mat('rubber'), -w * 0.04, 0.056, 0, 'eyepiece', head);
    return b.group;
}

export const ELECTRONICS_RULES: ModelRule[] = [
    { name: 'pnp_nozzle', match: re(/^pnp_nozzle/), build: pnp_nozzle, pose: { az: -30, el: 20, zoom: 2.2 } },
    { name: 'pnp_feeder', match: re(/^pnp_feeder/), build: pnp_feeder, pose: { az: -30, el: 30, zoom: 1.1 } },
    { name: 'reel', match: re(/^pnp_reel/), build: reel, pose: { az: -25, el: 38, zoom: 1.1 } },
    { name: 'pcb', match: re(/^(pcb_board|pnp_board)/), build: pcb, pose: { az: -30, el: 46 } },
    { name: 'paste_tools', match: re(/^pnp_tool/), build: paste_tools, pose: { az: -30, el: 36, zoom: 1.2 } },
    { name: 'solder_gear', match: re(/^solder_gear/), build: solder_gear, pose: { az: -30, el: 28, zoom: 1.1 } },
];
