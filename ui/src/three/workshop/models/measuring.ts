// External
import * as THREE from 'three';

// Ours
import { Builder, box, cyl, extrude, lathe, mat, rbox, tube } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const re = (r: RegExp) => (s: ModelSource): boolean => r.test(s.id);
type P2 = [number, number];

function ticks(b: Builder, x0: number, len: number, y: number, z: number, count: number, tall: number, parent?: THREE.Object3D): void {
    for (let i = 0; i <= count; i++) b.add(box(0.0003, 0.0003, i % 5 === 0 ? tall : tall * 0.5), mat('#15171a'), x0 + (i / count) * len, y, z, 'tick', parent);
}

function calipers(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.25, 0.95);
    b.add(box(w * 0.95, 0.0035, d * 0.45), steel, 0, y0 + 0.003, -d * 0.2, 'beam');
    ticks(b, -w * 0.45, w * 0.8, y0 + 0.0052, -d * 0.35, 80, 0.006);
    b.add(box(0.004, h * 0.9, d * 0.3), steel, -w * 0.47, y0 + h * 0.45 + 0.003, -d * 0.02, 'fixed_jaw');
    const slide = b.pivot('slider', -w * 0.3, y0 + 0.003, -d * 0.2, { kind: 'slide', axis: 'x', travel: w * 0.4 });
    b.add(rbox(w * 0.2, 0.012, d * 0.55, 0.002), mat('#2c2e33', 0.4, 0.6), w * 0.1, 0.003, 0, 'slider_body', slide);
    b.add(box(0.004, h * 0.9, d * 0.3), steel, 0.0, h * 0.45 - 0.003, d * 0.18, 'moving_jaw', slide);
    if (n.includes('digital')) { b.add(box(w * 0.12, 0.002, d * 0.3), mat('#9fb0a0', 0.2), w * 0.1, 0.0105, 0, 'lcd', slide); b.add(box(w * 0.07, 0.0004, d * 0.18), mat('#2a3a2a'), w * 0.1, 0.0116, 0, 'digits', slide); }
    else if (n.includes('dial')) { b.add(cyl(d * 0.2, d * 0.2, 0.01, 30), mat('chrome'), w * 0.1, 0.012, 0, 'dial_bezel', slide); const needle = b.pivot('needle', w * 0.1, 0.018, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.5 }); b.add(box(d * 0.17, 0.0003, 0.0008), mat('#c8201a'), d * 0.08, 0, 0, 'hand', needle); }
    else b.add(box(w * 0.14, 0.0004, d * 0.12), mat('chrome'), w * 0.1, 0.0102, 0, 'vernier');
    const thumb = b.pivot('thumb_wheel', -w * 0.04, y0 + 0.0115, -d * 0.2, { kind: 'spin', axis: 'z', per_click_rad: 0.6, drives: [{ node: 'slider', axis: 'x', per_rad: 0.003, min: 0, max: w * 0.4 }] });
    b.add(cyl(0.0075, 0.0075, 0.007, 24), mat('chrome', 0.3), 0, 0, 0, 'knurl', thumb).rotation.x = Math.PI / 2;
    for (let k = 0; k < 12; k++) { const a = (k / 12) * Math.PI * 2; b.add(box(0.0012, 0.0012, 0.0074), mat('#2c2e33'), Math.cos(a) * 0.0075, Math.sin(a) * 0.0075, 0, `knurl_rib_${k}`, thumb); }
    return b.group;
}

function micrometer(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    const frame = extrude([[0, 0], [w * 0.34, 0], [w * 0.34, 0.006], [0.01, 0.006], [0.01, h * 0.8], [0, h * 0.8]] as P2[], d * 0.2, 0.002).rotateX(0);
    const c = b.add(extrude([[-0.03, 0], [0.01, 0], [0.01, 0.004], [-0.026, 0.004], [-0.026, 0.034], [0.012, 0.034], [0.012, 0.04], [-0.03, 0.04]] as P2[], 0.01, 0.0008), mat('#2c2e33', 0.4, 0.6), 0, y0, -0.005, 'frame');
    void frame; void c;
    b.add(cyl(0.004, 0.004, 0.03, 14), mat('steel', 0.25, 0.95), -w * 0.15, y0 + h * 0.22, 0, 'anvil').rotation.z = PI / 2;
    b.add(cyl(0.012, 0.012, w * 0.4, 20), mat('chrome'), w * 0.14, y0 + h * 0.22, 0, 'sleeve').rotation.z = PI / 2;
    const th = b.pivot('thimble', w * 0.14, y0 + h * 0.22, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.8 });
    b.add(cyl(0.014, 0.014, w * 0.25, 28), mat('#d8d8d4', 0.35, 0.6), w * 0.1, 0, 0, 'thimble_body', th).rotation.z = PI / 2;
    b.add(cyl(0.008, 0.008, 0.02, 14), mat('black_oxide'), w * 0.3, 0, 0, 'ratchet', th).rotation.z = PI / 2;
    for (let i = 0; i < 25; i++) { const a = (i / 25) * PI * 2; b.add(box(0.012, 0.0003, 0.0003), mat('#15171a'), -w * 0.0, Math.cos(a) * 0.0141, Math.sin(a) * 0.0141, 'graduation', th); }
    return b.group;
}

function rule(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('tape')) {
        b.add(rbox(w * 0.3, h * 0.9, d * 0.45, 0.008), mat('#e8c02a', 0.5), -w * 0.3, y0 + h * 0.45, 0, 'case');
        const blade = b.pivot('tape_blade', -w * 0.15, y0 + h * 0.5, 0, { kind: 'slide', axis: 'x', travel: w * 0.5 });
        b.add(box(w * 0.55, 0.0006, d * 0.3), mat('#f2f2ee', 0.4), w * 0.27, 0, 0, 'tape', blade);
        b.add(box(0.004, 0.012, d * 0.3), mat('steel'), w * 0.55, 0, 0, 'hook', blade);
        return b.group;
    }
    b.add(box(w * 0.95, 0.0012, d * 0.6), mat('steel', 0.3, 0.95), 0, y0 + 0.0006, 0, 'rule');
    ticks(b, -w * 0.45, w * 0.9, y0 + 0.0013, -d * 0.2, 150, 0.008);
    return b.group;
}

function gauge_stand(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    b.add(rbox(w * 0.7, h * 0.12, d * 0.9, 0.003), mat('black_oxide', 0.4, 0.7), 0, y0 + h * 0.06, 0, 'base');
    b.add(cyl(0.005, 0.005, h * 0.85, 12), steel, -w * 0.25, y0 + h * 0.5, 0, 'column');
    b.add(box(w * 0.4, 0.006, 0.01), steel, 0, y0 + h * 0.75, 0, 'arm');
    if (n.includes('height')) { const s = b.pivot('scriber', w * 0.15, y0 + h * 0.4, 0, { kind: 'slide', axis: 'y', travel: h * 0.4 }); b.add(box(0.03, 0.006, 0.012), steel, 0, 0, 0, 'carriage', s); b.add(box(0.03, 0.0008, 0.005), mat('carbide'), 0.02, -0.003, 0, 'scribe', s); return b.group; }
    b.add(cyl(0.022, 0.022, 0.012, 28), mat('chrome'), w * 0.1, y0 + h * 0.75 + 0.01, 0, 'dial_face');
    const needle = b.pivot('needle', w * 0.1, y0 + h * 0.75 + 0.017, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.5 });
    b.add(box(0.018, 0.0003, 0.001), mat('#c8201a'), 0.009, 0, 0, 'hand', needle);
    b.add(cyl(0.002, 0.002, 0.03, 8), steel, w * 0.1, y0 + h * 0.55, 0, 'plunger');
    if (n.includes('depth')) b.add(box(w * 0.6, 0.004, d * 0.7), steel, 0, y0 + h * 0.15, 0, 'bridge');
    return b.group;
}

function indicator(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    if (n.includes('edge finder')) { b.add(cyl(0.005, 0.005, w * 0.5, 16), steel, 0, y0 + h * 0.3, 0, 'shank').rotation.z = PI / 2; const t = b.pivot('tip', w * 0.2, y0 + h * 0.3, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.7 }); b.add(cyl(0.005, 0.005, 0.008, 16), steel, 0.006, 0, 0, 'upper', t).rotation.z = PI / 2; b.add(cyl(0.0025, 0.0025, 0.01, 12), mat('steel'), 0.017, 0, 0, 'lower', t).rotation.z = PI / 2; return b.group; }
    if (n.includes('3d taster')) { b.add(cyl(0.008, 0.008, 0.03, 18), mat('black_oxide'), 0, y0 + h * 0.35, 0, 'body'); b.add(cyl(0.001, 0.001, 0.034, 8), steel, 0, y0 + h * 0.5, 0, 'stylus'); b.add(new THREE.SphereGeometry(0.0035, 16, 12), mat('#c8201a', 0.1, 0.4), 0, y0 + h * 0.5 - 0.016, 0, 'ruby'); return b.group; }
    if (n.includes('wiggler')) { b.add(cyl(0.005, 0.005, w * 0.5, 14), steel, -w * 0.15, y0 + h * 0.3, 0, 'shank').rotation.z = PI / 2; b.add(cyl(0.0018, 0.0018, w * 0.2, 10), steel, w * 0.2, y0 + h * 0.3, 0.004, 'wiggle_wire').rotation.z = PI / 2; return b.group; }
    b.add(rbox(w * 0.7, h * 0.4, d * 0.7, 0.004), mat('#2c2e33', 0.4, 0.6), -w * 0.0, y0 + h * 0.2, 0, 'magnetic_base');
    const sw = b.pivot('base_switch', w * 0.35, y0 + h * 0.2, 0, { kind: 'hinge', axis: 'z', open_rad: 0.6, closed_rad: 0 });
    b.add(box(0.02, 0.004, 0.006), mat('#c8201a'), 0.01, 0, 0, 'lever', sw);
    b.add(cyl(0.004, 0.004, h * 0.7, 10), steel, -w * 0.15, y0 + h * 0.6, 0, 'post');
    b.add(cyl(0.004, 0.004, w * 0.35, 10), steel, 0, y0 + h * 0.9, 0, 'arm').rotation.z = PI / 2;
    b.add(cyl(0.02, 0.02, 0.012, 28), mat('chrome'), w * 0.2, y0 + h * 0.9, 0, 'dial_case').rotation.x = PI / 2;
    const needle = b.pivot('needle', w * 0.2, y0 + h * 0.9, 0.007, { kind: 'spin', axis: 'z', per_click_rad: 0.5 });
    b.add(box(0.016, 0.0009, 0.0003), mat('#c8201a'), 0.008, 0, 0, 'hand', needle);
    b.add(cyl(0.0015, 0.0015, h * 0.4, 8), steel, w * 0.2, y0 + h * 0.55, 0, 'plunger');
    return b.group;
}

function probe_gear(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('touch plate')) { b.add(rbox(w * 0.9, h * 0.5, d * 0.9, 0.003), mat('brass', 0.3, 0.9), 0, y0 + h * 0.25, 0, 'plate'); b.add(tube([[w * 0.4, y0 + h * 0.4, 0], [w * 0.5, y0 + h * 0.3, d * 0.2], [w * 0.6, y0 + 0.003, d * 0.4]], 0.0012, 24), mat('#c8201a'), 0, 0, 0, 'lead'); b.add(cyl(0.004, 0.004, 0.012, 10), mat('chrome'), w * 0.4, y0 + h * 0.55, 0, 'clip_post'); return b.group; }
    if (n.includes('xyz')) { b.add(rbox(w * 0.7, h * 0.4, d * 0.7, 0.003), mat('brass', 0.3, 0.9), 0, y0 + h * 0.2, 0, 'base'); b.add(rbox(w * 0.25, h * 0.6, d * 0.7, 0.003), mat('brass', 0.3, 0.9), -w * 0.18, y0 + h * 0.5, 0, 'step'); b.add(rbox(w * 0.45, h * 0.1, d * 0.7, 0.003), mat('#2c2e33'), 0, y0 + h * 0.43, 0, 'insulator'); return b.group; }
    if (n.includes('length setter')) { b.add(cyl(w * 0.3, w * 0.3, h * 0.5, 36), mat('black_oxide', 0.4, 0.7), 0, y0 + h * 0.25, 0, 'body'); const top = b.pivot('plunger', 0, y0 + h * 0.5, 0, { kind: 'press', axis: 'y', depth: 0.004 }); b.add(cyl(w * 0.22, w * 0.22, 0.004, 32), mat('steel', 0.3, 0.9), 0, 0.002, 0, 'contact_pad', top); b.add(cyl(0.003, 0.003, 0.003, 10), mat('led_green'), w * 0.25, y0 + h * 0.5, 0, 'status_led'); return b.group; }
    if (n.includes('3d touch')) { b.add(cyl(0.012, 0.012, h * 0.5, 22), mat('black_oxide', 0.4, 0.7), 0, y0 + h * 0.4, 0, 'body'); b.add(cyl(0.007, 0.007, 0.016, 16), mat('steel'), 0, y0 + h * 0.4 + h * 0.3, 0, 'shank'); const s = b.pivot('stylus', 0, y0 + h * 0.14, 0, { kind: 'hinge', axis: 'z', open_rad: 0.2, closed_rad: 0 }); b.add(cyl(0.0012, 0.0012, 0.02, 8), mat('steel'), 0, -0.01, 0, 'stylus_shaft', s); b.add(new THREE.SphereGeometry(0.0034, 16, 12), mat('#c8201a', 0.1, 0.4), 0, -0.021, 0, 'ruby_ball', s); return b.group; }
    for (let i = 0; i < 6; i++) { b.add(cyl(0.001, 0.001, 0.03, 8), mat('steel'), -w * 0.3 + i * 0.012, y0 + h * 0.4, 0, 'spare_shaft'); b.add(new THREE.SphereGeometry(0.0028, 14, 10), mat('#c8201a', 0.1, 0.4), -w * 0.3 + i * 0.012, y0 + h * 0.4 + 0.016, 0, 'spare_ball'); }
    b.add(rbox(w * 0.9, h * 0.25, d * 0.5, 0.003), mat('#2c2e33'), 0, y0 + h * 0.12, 0, 'holder');
    return b.group;
}

function small_gauges(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    if (n.includes('feeler') || n.includes('thread') || n.includes('radius')) {
        const count = n.includes('feeler') ? 8 : 7;
        b.add(cyl(0.004, 0.004, 0.012, 10), mat('black_oxide'), -w * 0.35, y0 + h * 0.5, 0, 'rivet').rotation.x = PI / 2;
        for (let i = 0; i < count; i++) { const leaf = b.pivot(`leaf_${i}`, -w * 0.35, y0 + h * 0.5, 0, { kind: 'hinge', axis: 'z', open_rad: (i - count / 2 + 0.3) * 0.12, closed_rad: 0 }); b.add(box(w * 0.7, 0.0006, d * 0.2), steel, w * 0.35, 0.0007 * i, 0, 'leaf', leaf); }
        return b.group;
    }
    if (n.includes('pins')) { for (let i = 0; i < 12; i++) b.add(cyl(0.0016 + i * 0.0002, 0.0016 + i * 0.0002, w * 0.4, 12), steel, 0, y0 + 0.003 + (i % 3) * 0.0036, (Math.floor(i / 3) - 1.5) * 0.008, 'gauge_pin').rotation.z = PI / 2; return b.group; }
    if (n.includes('square')) { b.add(box(w * 0.8, 0.003, d * 0.18), steel, 0, y0 + 0.0015, d * 0.4, 'blade'); b.add(box(w * 0.12, 0.008, d * 0.9), mat('black_oxide'), -w * 0.4, y0 + 0.004, 0, 'stock'); return b.group; }
    if (n.includes('protractor')) { b.add(extrude(Array.from({ length: 19 }, (_, i) => [Math.cos((i / 18) * PI) * w * 0.35, Math.sin((i / 18) * PI) * w * 0.35] as P2), 0.001, 0.0002).rotateX(-PI / 2), steel, 0, y0, w * 0.0, 'disc'); const arm = b.pivot('arm', 0, y0 + 0.002, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.3 }); b.add(box(w * 0.6, 0.002, 0.006), mat('chrome'), w * 0.25, 0, 0, 'blade', arm); return b.group; }
    if (n.includes('level')) { b.add(rbox(w * 0.95, h * 0.9, d * 0.5, 0.003), mat('#e8c02a', 0.5), 0, y0 + h * 0.45, 0, 'body'); b.add(cyl(0.005, 0.005, w * 0.2, 14), mat('#a8e0a0', 0.1, 0), 0, y0 + h * 0.5, d * 0.26, 'vial').rotation.z = PI / 2; b.add(new THREE.SphereGeometry(0.0035, 10, 8), mat('#f2f2ee'), 0, y0 + h * 0.5, d * 0.27, 'bubble'); return b.group; }
    if (n.includes('punch')) { b.add(lathe([[0.0001, 0], [0.0012, 0.0], [0.003, 0.02], [0.003, 0.09], [0.005, 0.1], [0.005, 0.115], [0.0001, 0.115]], 14), steel, 0, y0, 0, 'punch').rotation.z = 0; return b.group; }
    if (n.includes('scriber')) { b.add(cyl(0.005, 0.005, w * 0.5, 14), mat('rubber'), -w * 0.2, y0 + h * 0.5, 0, 'grip').rotation.z = PI / 2; b.add(lathe([[0.0001, 0], [0.0012, 0.0], [0.0013, w * 0.3]], 8), steel, w * 0.2, y0 + h * 0.5, 0, 'needle').rotation.z = -PI / 2; return b.group; }
    b.add(box(w * 0.9, 0.003, 0.02), steel, 0, y0 + 0.0015, -d * 0.1, 'beam');
    const slider = b.pivot('slider', 0, y0 + 0.0015, -d * 0.1, { kind: 'slide', axis: 'x', travel: w * 0.35 });
    b.add(rbox(0.02, 0.012, 0.03, 0.002), mat('black_oxide'), 0, 0.005, 0, 'block', slider);
    b.add(cyl(0.0008, 0.0008, 0.03, 8), steel, 0, -0.012, 0.0, 'scribe_pin', slider);
    return b.group;
}

function meter(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const body = mat('#e8c02a', 0.5);
    if (n.includes('scales')) { b.add(rbox(w * 0.9, h * 0.25, d * 0.9, 0.004), mat('#2c2e33'), 0, y0 + h * 0.12, 0, 'base'); const pan = b.pivot('platter', 0, y0 + h * 0.3, 0, { kind: 'press', axis: 'y', depth: 0.0015 }); b.add(rbox(w * 0.7, h * 0.08, d * 0.7, 0.003), mat('steel', 0.3, 0.9), 0, 0, 0, 'plate', pan); b.add(box(w * 0.3, 0.0006, d * 0.15), mat('#9fb0a0', 0.2), 0, y0 + h * 0.26, d * 0.44, 'display'); return b.group; }
    b.add(rbox(w * 0.6, h * 0.8, d * 0.9, 0.008), n.includes('multimeter') ? body : mat('#3a6e5a', 0.5), 0, y0 + h * 0.4, 0, 'body');
    b.add(box(w * 0.4, 0.002, d * 0.35), mat('#9fb0a0', 0.2), 0, y0 + h * 0.8 + 0.001, -d * 0.2, 'lcd');
    if (n.includes('multimeter')) { const dial = b.pivot('range_dial', 0, y0 + h * 0.8 + 0.001, d * 0.18, { kind: 'detent', axis: 'y', steps: 8, step_rad: PI / 4 }); b.add(cyl(0.016, 0.016, 0.006, 24), mat('black_oxide'), 0, 0.003, 0, 'dial', dial); b.add(box(0.012, 0.002, 0.003), mat('#f2f2ee'), 0.008, 0.007, 0, 'pointer', dial); for (let i = 0; i < 3; i++) b.add(cyl(0.004, 0.004, 0.004, 12), mat(['#c8201a', '#101214', '#c8201a'][i]), (i - 1) * 0.014, y0 + h * 0.8, d * 0.4, 'jack'); }
    else if (n.includes('sound')) b.add(cyl(0.006, 0.006, 0.03, 14), mat('black_oxide'), 0, y0 + h * 0.8 + 0.015, d * 0.3, 'mic');
    else b.add(box(0.012, 0.01, 0.025), mat('black_oxide'), 0, y0 + h * 0.5, d * 0.5, 'sensor');
    for (let i = 0; i < 3; i++) b.add(cyl(0.004, 0.004, 0.002, 12), mat('#2c2e33'), (i - 1) * 0.014, y0 + h * 0.8 + 0.001, d * 0.2, 'button');
    return b.group;
}

export const MEASURING_RULES: ModelRule[] = [
    { name: 'calipers', match: re(/^(caliper_150|measure_tool_(digital|dial|vernier)_calipers)/), build: calipers, pose: { az: -22, el: 44, zoom: 1.2 } },
    { name: 'micrometer', match: re(/^measure_tool_micrometer/), build: micrometer, pose: { az: -28, el: 24, zoom: 1.1 } },
    { name: 'rule', match: re(/^measure_tool_(steel_rule|tape_measure)/), build: rule, pose: { az: -28, el: 46, zoom: 1.2 } },
    { name: 'gauge_stand', match: re(/^measure_tool_(depth|height)_gauge/), build: gauge_stand, pose: { az: -30, el: 26, zoom: 1.1 } },
    { name: 'indicator', match: re(/^indicator_/), build: indicator, pose: { az: -30, el: 26, zoom: 1.1 } },
    { name: 'probe_gear', match: re(/^probe_gear_/), build: probe_gear, pose: { az: -30, el: 30, zoom: 1.1 } },
    { name: 'small_gauges', match: re(/^gauge_misc_/), build: small_gauges, pose: { az: -30, el: 44, zoom: 1.3 } },
    { name: 'meter', match: re(/^meter_/), build: meter, pose: { az: -28, el: 34, zoom: 1.1 } },
];
