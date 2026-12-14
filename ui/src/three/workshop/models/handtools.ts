// External
import * as THREE from 'three';

// Ours
import { Builder, box, cyl, extrude, lathe, mat, rbox, tube } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const has = (...subs: string[]) => (s: ModelSource): boolean => subs.some(p => s.id.startsWith(p));
type P2 = [number, number];

/** Along-x tools: length w, laid flat, handle at -x. Returns the builder group centred on the box. */
function hammer(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const L = w;
    const ball = n.includes('ball');
    const mallet = n.includes('mallet');
    const head = n.includes('rubber') ? mat('rubber') : n.includes('brass') ? mat('brass', 0.35, 0.9) : mallet ? mat('wood') : mat('steel', 0.35, 0.9);
    const hl = mallet ? L * 0.3 : L * 0.2;
    const pivot = b.pivot('hammer', 0, y0 + h * 0.5, 0, { kind: 'hinge', axis: 'z', open_rad: 0.5, closed_rad: 0 });
    b.add(cyl(h * 0.18, h * 0.22, L * 0.8, 16), mat('wood', 0.7), -L * 0.1, 0, 0, 'handle', pivot).rotation.z = PI / 2;
    if (!mallet) b.add(cyl(h * 0.22, h * 0.22, L * 0.3, 16), mat('rubber'), -L * 0.32, 0, 0, 'grip', pivot).rotation.z = PI / 2;
    const hx = L * 0.32;
    if (mallet) { b.add(rbox(hl, h * 0.9, d * 0.9, 0.004), head, hx, 0, 0, 'head', pivot); return b.group; }
    b.add(rbox(hl, h * 0.7, h * 0.7, 0.003), head, hx, 0, 0, 'head', pivot);
    b.add(cyl(h * 0.42, h * 0.42, 0.002, 20), mat('chrome'), hx + hl / 2 + 0.001, 0, 0, 'face', pivot).rotation.z = PI / 2;
    if (ball) b.add(new THREE.SphereGeometry(h * 0.33, 20, 14), head, hx - hl / 2 - h * 0.18, 0, 0, 'ball_peen', pivot);
    else b.add(box(hl * 0.8, h * 0.6, h * 0.6), head, hx - hl / 2 - hl * 0.3, 0, 0, 'rubber_end', pivot);
    return b.group;
}

function saw(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    const handle = mat('#c8501a', 0.5);
    const teeth = (x0: number, len: number, y: number, size: number) => { for (let i = 0; i < Math.floor(len / size); i++) b.add(box(size * 0.5, size * 0.6, 0.0008), steel, x0 + i * size, y, 0, 'tooth'); };
    if (n.includes('hacksaw') || n.includes('coping')) {
        const fh = h * 0.7;
        const frame = extrude([[0, 0], [w * 0.8, 0], [w * 0.8, fh], [w * 0.8 - 0.004, fh], [w * 0.8 - 0.004, 0.004], [0.004, 0.004], [0.004, fh], [0, fh]], 0.005, 0.0004);
        b.add(frame, mat('#2a2d33', 0.4, 0.6), -w * 0.4, y0 + h * 0.3, 0, 'frame');
        b.add(box(w * 0.7, 0.008, 0.0012), steel, -w * 0.05, y0 + h * 0.3 + 0.004, 0, 'blade');
        teeth(-w * 0.4, w * 0.7, y0 + h * 0.3, 0.003);
        b.add(rbox(w * 0.15, h * 0.35, d * 0.5, 0.004), handle, -w * 0.46, y0 + h * 0.2, 0, 'handle');
        const tension = b.pivot('tension_wing', w * 0.4, y0 + h * 0.55, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.6 });
        b.add(box(0.004, 0.02, 0.012), steel, 0, 0, 0, 'wing_nut', tension);
        return b.group;
    }
    // hand saw: tapered blade with teeth and a handle
    const blade = extrude([[0, 0], [w * 0.75, 0], [w * 0.75, h * 0.35], [0, h * 0.5]], 0.0012, 0.0002);
    b.add(blade, steel, -w * 0.1, y0 + h * 0.4, 0, 'blade');
    for (let i = 0; i < 60; i++) b.add(box(0.0014, 0.003, 0.0012), steel, -w * 0.1 + i * (w * 0.75 / 59), y0 + h * 0.4 - 0.0015, 0, 'tooth').rotation.z = 0.4;
    b.add(extrude([[0, 0], [w * 0.22, 0], [w * 0.22, h * 0.9], [w * 0.15, h], [w * 0.06, h], [0, h * 0.6]], d * 0.45, 0.003), mat('wood', 0.7), -w * 0.5, y0, 0, 'handle').position.z = -d * 0.22;
    b.add(cyl(0.004, 0.004, 0.012, 10), mat('brass'), -w * 0.4, y0 + h * 0.5, 0, 'rivet').rotation.x = PI / 2;
    return b.group;
}

function pliers_like(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    const grip = mat(n.includes('cutters') || n.includes('strip') ? '#1f56c8' : '#c8201a', 0.5);
    const long = n.includes('needle') ? 1.35 : 1;
    const jawlen = w * 0.28 * long;
    const hinge_x = w * 0.08;
    for (const s of [-1, 1]) {
        const arm = b.pivot(s < 0 ? 'handle_a' : 'handle_b', hinge_x, y0 + h * 0.5, 0, { kind: 'hinge', axis: 'z', open_rad: s * 0.25, closed_rad: 0 });
        b.add(rbox(w * 0.45, h * 0.28, d * 0.4, 0.004), grip, -w * 0.28, s * h * 0.12, 0, 'grip', arm);
        const jawshape: P2[] = n.includes('needle') ? [[0, 0], [jawlen, s * h * 0.02], [jawlen, s * h * 0.05], [0, s * h * 0.2]] : [[0, 0], [jawlen, s * h * 0.05], [jawlen, s * h * 0.12], [0, s * h * 0.2]];
        b.add(extrude(jawshape, d * 0.35, 0.002).translate(0, 0, -d * 0.175), steel, hinge_x * 0 + 0.0, 0, 0, 'jaw', arm);
    }
    b.add(cyl(0.005, 0.005, d * 0.6, 12), mat('chrome'), hinge_x, y0 + h * 0.5, 0, 'pivot_pin').rotation.x = PI / 2;
    return b.group;
}

function wrench(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    if (n.includes('adjustable')) {
        b.add(rbox(w * 0.7, h * 0.3, d * 0.5, 0.004), steel, -w * 0.1, y0 + h * 0.35, 0, 'shaft');
        b.add(rbox(w * 0.14, h * 0.8, d * 0.5, 0.004), steel, w * 0.35, y0 + h * 0.4, 0, 'fixed_jaw');
        const jaw = b.pivot('movable_jaw', w * 0.24, y0 + h * 0.5, 0, { kind: 'slide', axis: 'x', travel: -w * 0.07 });
        b.add(rbox(w * 0.1, h * 0.5, d * 0.5, 0.004), steel, 0, 0.0, 0, 'jaw_body', jaw);
        const worm = b.pivot('worm_wheel', w * 0.27, y0 + h * 0.3, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.7, drives: [{ node: 'movable_jaw', axis: 'x', per_rad: -0.0012, min: -w * 0.07, max: 0 }] });
        b.add(cyl(h * 0.2, h * 0.2, d * 0.5, 20), mat('black_oxide'), 0, 0, 0, 'knurled_wheel', worm);
        return b.group;
    }
    if (n.includes('torque')) {
        b.add(cyl(h * 0.18, h * 0.18, w * 0.9, 16), steel, -w * 0.05, y0 + h * 0.5, 0, 'tube').rotation.z = PI / 2;
        b.add(cyl(h * 0.24, h * 0.24, w * 0.35, 16), mat('rubber'), -w * 0.32, y0 + h * 0.5, 0, 'grip').rotation.z = PI / 2;
        const dial = b.pivot('setting_dial', -w * 0.12, y0 + h * 0.5, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.4 });
        b.add(cyl(h * 0.22, h * 0.22, w * 0.05, 20), mat('#c8a02a', 0.4, 0.8), 0, 0, 0, 'dial', dial).rotation.z = PI / 2;
        b.add(cyl(h * 0.3, h * 0.3, d * 0.5, 6), steel, w * 0.42, y0 + h * 0.5, 0, 'head');
        return b.group;
    }
    if (n.includes('socket')) {
        b.add(rbox(w * 0.95, h * 0.25, d * 0.95, 0.004), mat('#c8201a', 0.5), 0, y0 + h * 0.12, 0, 'case');
        for (let i = 0; i < 8; i++) b.add(cyl(0.006 + i * 0.0006, 0.006 + i * 0.0006, 0.018, 12), mat('chrome'), -w * 0.4 + i * w * 0.095, y0 + h * 0.34, -d * 0.2, 'socket');
        const rat = b.pivot('ratchet', 0, y0 + h * 0.3, d * 0.2, { kind: 'spin', axis: 'y', per_click_rad: 0.3 });
        b.add(cyl(0.004, 0.004, w * 0.5, 10), mat('chrome'), -w * 0.18, 0, 0, 'handle', rat).rotation.z = PI / 2;
        b.add(cyl(0.011, 0.011, 0.012, 20), mat('chrome'), w * 0.1, 0, 0, 'ratchet_head', rat);
        return b.group;
    }
    // spanner set: a fan of open-end spanners
    const sizes = [0.7, 0.78, 0.86, 0.94, 1];
    sizes.forEach((sz, i) => {
        const sp = b.pivot(`spanner_${i}`, -w * 0.45, y0 + h * 0.3, 0, { kind: 'hinge', axis: 'y', open_rad: (i - 2.5) * 0.18, closed_rad: 0 });
        b.add(rbox(w * 0.7 * sz, 0.003, d * 0.18, 0.001), steel, w * 0.35 * sz, i * 0.0035, 0, 'shaft', sp);
        b.add(extrude([[0, -0.012], [0.02, -0.012], [0.02, 0.012], [0, 0.012], [0, 0.005], [0.01, 0.005], [0.01, -0.005], [0, -0.005]], 0.003, 0.0003).rotateX(PI / 2), steel, w * 0.7 * sz, i * 0.0035 + 0.0015, 0, 'jaw', sp);
    });
    return b.group;
}

function screwdriver_set(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const hex = n.includes('hex');
    const count = hex ? 8 : 5;
    if (hex) {
        // L-shaped hex keys in a fan holder
        for (let i = 0; i < count; i++) {
            const k = b.pivot(`key_${i}`, -w * 0.4, y0 + h * 0.5, 0, { kind: 'hinge', axis: 'y', open_rad: (i - 3.5) * 0.14, closed_rad: 0 });
            const L = w * (0.5 + i * 0.05), t = 0.0015 + i * 0.0003;
            b.add(box(L, t, t), mat('black_oxide', 0.4, 0.8), L / 2, 0, 0, 'long_arm', k);
            b.add(box(t, t, L * 0.35), mat('black_oxide', 0.4, 0.8), L, 0, L * 0.17, 'short_arm', k);
        }
        b.add(cyl(0.006, 0.006, d * 0.35, 12), mat('#2c2e33'), -w * 0.4, y0 + h * 0.5, 0, 'pivot_bolt').rotation.x = PI / 2;
        return b.group;
    }
    const tips = ['flat', 'cross', 'torx', 'flat', 'cross'];
    for (let i = 0; i < count; i++) {
        const z = (i - (count - 1) / 2) * d * 0.17;
        const len = w * (0.8 + (i % 3) * 0.05);
        b.add(cyl(h * 0.2, h * 0.2, w * 0.28, 14), mat(['#c8201a', '#e8a02a', '#1f56c8', '#2c9a52', '#6a2aa8'][i], 0.5), -w * 0.34, y0 + h * 0.4, z, 'handle').rotation.z = PI / 2;
        b.add(cyl(0.002, 0.002, len * 0.55, 8), mat('chrome'), -w * 0.04 + len * 0.1, y0 + h * 0.4, z, 'shaft').rotation.z = PI / 2;
        b.add(box(0.006, tips[i] === 'flat' ? 0.0012 : 0.004, tips[i] === 'flat' ? 0.004 : 0.004), mat('steel'), w * 0.3 + len * 0.1, y0 + h * 0.4, z, 'tip_' + tips[i]);
    }
    return b.group;
}

function blade_tool(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.25, 0.95);
    if (n.includes('scissors') || n.includes('shears') || n.includes('snips')) {
        const big = !n.includes('scissors');
        for (const s of [-1, 1]) {
            const arm = b.pivot(s < 0 ? 'blade_a' : 'blade_b', w * 0.05, y0 + h * 0.5, 0, { kind: 'hinge', axis: 'y', open_rad: s * 0.18, closed_rad: 0 });
            b.add(extrude([[0, 0], [w * 0.4, s * 0.001], [w * 0.4, s * 0.001 + 0.0014], [0, 0.0014]], d * 0.15, 0.0002).rotateX(PI / 2), steel, 0, 0, 0, 'blade', arm);
            b.add(extrude([[0, 0], [-w * 0.3, -s * 0.01], [-w * 0.3, -s * 0.01 + 0.004], [0, 0.004]], d * 0.2, 0.001).rotateX(PI / 2), mat(big ? '#2a8a4a' : '#e8a02a', 0.5), 0, 0, 0, 'handle', arm);
        }
        b.add(cyl(0.004, 0.004, h * 0.4, 10), mat('chrome'), w * 0.05, y0 + h * 0.5, 0, 'screw');
        return b.group;
    }
    if (n.includes('rotary')) {
        b.add(rbox(w * 0.45, h * 0.6, d * 0.4, 0.005), mat('#2a8a4a', 0.5), -w * 0.2, y0 + h * 0.5, 0, 'handle');
        const wheel = b.pivot('blade_wheel', w * 0.22, y0 + h * 0.45, d * 0.12, { kind: 'spin', axis: 'z', per_click_rad: 0.8 });
        b.add(cyl(h * 0.4, h * 0.4, 0.0012, 40), steel, 0, 0, 0, 'blade', wheel).rotation.x = PI / 2;
        return b.group;
    }
    // utility knife / box cutter / scalpel: handle with a retractable blade
    const scalpel = n.includes('scalpel');
    b.add(rbox(w * (scalpel ? 0.4 : 0.55), h * 0.6, d * 0.4, 0.004), mat(scalpel ? '#c8c8c8' : '#e8a02a', scalpel ? 0.3 : 0.5, scalpel ? 0.7 : 0), -w * 0.18, y0 + h * 0.4, 0, 'handle');
    const blade = b.pivot('blade', w * 0.08, y0 + h * 0.4, 0, { kind: 'slide', axis: 'x', travel: w * (scalpel ? 0.08 : 0.12) });
    b.add(extrude([[0, -0.006], [0.03, -0.006], [0.036, 0.004], [0, 0.004]], 0.0006, 0.0001).translate(0, 0, -0.0003), steel, 0, 0, 0, 'blade_body', blade);
    const slider = b.pivot('slider', -w * 0.18, y0 + h * 0.75, 0, { kind: 'slide', axis: 'x', travel: w * 0.12 });
    b.add(box(0.012, 0.004, 0.012), mat('black_oxide'), 0, 0, 0, 'thumb_button', slider);
    return b.group;
}

function striking(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    if (n.includes('pry')) { b.add(extrude([[0, 0], [w * 0.9, 0], [w * 0.95, h * 0.2], [w * 0.7, h * 0.12], [0, h * 0.12]], d * 0.4, 0.001).translate(-w * 0.45, y0, -d * 0.2), steel, 0, 0, 0, 'bar'); b.add(box(w * 0.1, 0.002, d * 0.25), steel, w * 0.45, y0 + h * 0.2, 0, 'claw'); return b.group; }
    if (n.includes('punch')) { for (let i = 0; i < 5; i++) { const r = 0.0025 + i * 0.0007; b.add(lathe([[0.0001, 0], [r * 0.4, 0], [r, w * 0.06], [r, w * 0.4], [r * 1.2, w * 0.44], [0.0001, w * 0.44]], 14), steel, -w * 0.3 + i * 0.012, y0 + 0.003, (i - 2) * d * 0.15, 'punch').rotation.z = PI / 2; } return b.group; }
    if (n.includes('chisel') || n.includes('gouge')) { for (let i = 0; i < 4; i++) { const z = (i - 1.5) * d * 0.2; b.add(cyl(h * 0.2, h * 0.2, w * 0.3, 12), mat('wood', 0.7), -w * 0.33, y0 + h * 0.35, z, 'handle').rotation.z = PI / 2; b.add(cyl(0.003, 0.003, w * 0.3, 8), steel, -w * 0.05, y0 + h * 0.35, z, 'ferrule').rotation.z = PI / 2; b.add(extrude(n.includes('gouge') ? [[0, -0.003], [0, 0.003], [-0.002, 0.003]] as P2[] : [[0, 0], [w * 0.4, 0], [w * 0.4, 0.0018], [0, 0.0018]] as P2[], 0.006 + i * 0.002, 0.0002), steel, w * 0.05, y0 + h * 0.35, z - (0.006 + i * 0.002) / 2, 'blade'); } return b.group; }
    if (n.includes('plane')) { b.add(rbox(w * 0.9, h * 0.3, d * 0.5, 0.004), mat('#6a6a62', 0.4, 0.7), 0, y0 + h * 0.15, 0, 'sole'); b.add(extrude([[0, 0], [w * 0.12, h * 0.35], [w * 0.2, h * 0.35], [w * 0.12, 0]], 0.02, 0.003), mat('wood', 0.6), -w * 0.1, y0 + h * 0.3, 0, 'tote').position.z = -0.01; b.add(box(w * 0.14, 0.003, d * 0.4), steel, w * 0.1, y0 + h * 0.34, 0, 'iron'); const adj = b.pivot('depth_knob', w * 0.0, y0 + h * 0.45, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.6 }); b.add(cyl(0.01, 0.01, 0.008, 18), mat('brass'), 0, 0, 0, 'knob', adj); return b.group; }
    // rasp
    b.add(rbox(w * 0.7, h * 0.14, d * 0.5, 0.002), steel, w * 0.1, y0 + h * 0.3, 0, 'rasp_plate');
    for (let i = 0; i < 40; i++) b.add(box(0.001, 0.0012, d * 0.45), mat('#9fa4a9', 0.4, 0.9), -w * 0.2 + i * (w * 0.6 / 39), y0 + h * 0.4, 0, 'tooth');
    b.add(cyl(h * 0.2, h * 0.24, w * 0.22, 14), mat('wood', 0.7), -w * 0.38, y0 + h * 0.3, 0, 'handle').rotation.z = PI / 2;
    return b.group;
}

function crimp_like(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const n = source.name.toLowerCase();
    if (n.includes('ferrule')) {
        const b = new Builder();
        b.add(rbox(w * 0.9, h * 0.4, d * 0.8, 0.003), mat('#2c2e33'), 0, -h / 2 + h * 0.2, 0, 'case');
        const cols = ['#1f56c8', '#c8201a', '#2c9a52', '#e8a02a', '#f2f2ee'];
        for (let i = 0; i < 25; i++) b.add(cyl(0.0022, 0.0022, 0.014, 10), mat(cols[i % 5], 0.4, 0.5), -w * 0.38 + (i % 5) * 0.03 + Math.floor(i / 5) * 0.004, -h / 2 + h * 0.46, (Math.floor(i / 5) - 2) * 0.012, 'ferrule').rotation.z = PI / 2;
        return b.group;
    }
    return pliers_like(source, { w, h, d });
}

export const HAND_TOOL_RULES: ModelRule[] = [
    { name: 'hammer', match: (s) => /^hand_tool_(ball_peen_hammer|rubber_hammer|brass_hammer|mallet)/.test(s.id), build: hammer, pose: { az: -28, el: 34, zoom: 1.1 } },
    { name: 'saw', match: (s) => /^hand_tool_(hand_saw|hacksaw|coping_saw)/.test(s.id), build: saw, pose: { az: -28, el: 30, zoom: 1.1 } },
    { name: 'pliers', match: (s) => /^hand_tool_(combination|needle_nose|circlip|locking|cutters|wire_stripper|crimper)/.test(s.id), build: pliers_like, pose: { az: -28, el: 50, zoom: 1.3 } },
    { name: 'wrench', match: (s) => /^hand_tool_(spanner|socket|adjustable|torque)/.test(s.id), build: wrench, pose: { az: -28, el: 40, zoom: 1.2 } },
    { name: 'driver_set', match: (s) => /^hand_tool_(screwdriver|hex_key)/.test(s.id), build: screwdriver_set, pose: { az: -28, el: 45, zoom: 1.3 } },
    { name: 'blade', match: (s) => /^hand_tool_(utility|scalpel|box_cutter|scissors|rotary|shears|tin_snips)/.test(s.id), build: blade_tool, pose: { az: -28, el: 45, zoom: 1.3 } },
    { name: 'striking', match: (s) => /^hand_tool_(pry|punch|chisel|gouge|hand_plane|rasp)/.test(s.id), build: striking, pose: { az: -28, el: 40, zoom: 1.2 } },
    { name: 'ferrule', match: (s) => s.id.startsWith('hand_tool_ferrule'), build: crimp_like, pose: { az: -28, el: 45, zoom: 1.2 } },
];
void has; void tube;
