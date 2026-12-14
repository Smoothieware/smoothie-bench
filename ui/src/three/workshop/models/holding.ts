// External
import * as THREE from 'three';

// Ours
import { Builder, box, cached, cyl, extrude, lathe, mat, rbox, tube, works } from './kit';
import type { Drive } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const idx = (n: number, count: number): number => (count <= 1 ? 0 : n / (count - 1));

/** A machine vise: base casting with ways, fixed jaw, a moving jaw driven by a lead screw and a handle that turns it. */
function vise(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const centring = n.includes('self-centring');
    const sine = n.includes('sine');
    const low = n.includes('low-profile');
    const jaw_h = h * (low ? 0.32 : 0.45);
    const base_h = h * (low ? 0.3 : 0.4);
    const casting = mat('#2f6fa8', 0.45, 0.5);
    const body_len = w * 0.82;
    b.add(rbox(body_len, base_h, d, 0.004), casting, -w * 0.06, y0 + base_h / 2, 0, 'base');
    // the two keyways / bolt lugs
    for (const s of [-1, 1]) b.add(rbox(0.02, base_h * 0.5, d * 0.35, 0.003), casting, -w * 0.06 + s * body_len * 0.55 * 0.9, y0 + base_h * 0.25, 0, 'mount_lug');
    b.add(box(body_len * 0.8, 0.002, d * 0.5), mat('black_oxide', 0.3, 0.7), -w * 0.04, y0 + base_h + 0.001, 0, 'way');
    const jaw_len = d;
    const jaw_x = centring ? -w * 0.2 : -w * 0.3;
    const fixed = b.pivot('fixed_jaw', jaw_x, y0 + base_h, 0);
    b.add(rbox(w * 0.07, jaw_h, jaw_len, 0.002), casting, 0, jaw_h / 2, 0, 'fixed_body', fixed);
    b.add(box(0.006, jaw_h * 0.6, jaw_len * 0.9), mat('steel', 0.3, 0.9), w * 0.04, jaw_h * 0.4, 0, 'fixed_face', fixed);
    const jaw = b.pivot('moving_jaw', w * 0.02, y0 + base_h, 0);
    b.add(rbox(w * 0.11, jaw_h, jaw_len, 0.002), casting, w * 0.03, jaw_h / 2, 0, 'jaw_body', jaw);
    b.add(box(0.006, jaw_h * 0.6, jaw_len * 0.9), mat('steel', 0.3, 0.9), -w * 0.025, jaw_h * 0.4, 0, 'jaw_face', jaw);
    let drives: Drive[] = [{ node: 'moving_jaw', axis: 'x', per_rad: -0.003, min: -w * 0.28, max: 0 }];
    if (centring) {
        const jaw2 = b.pivot('moving_jaw_b', -w * 0.1, y0 + base_h, 0);
        b.add(rbox(w * 0.11, jaw_h, jaw_len, 0.002), casting, -w * 0.03, jaw_h / 2, 0, 'jaw_b_body', jaw2);
        drives = [{ node: 'moving_jaw', axis: 'x', per_rad: -0.003, min: -w * 0.18, max: 0 }, { node: 'moving_jaw_b', axis: 'x', per_rad: 0.003, min: 0, max: w * 0.18 }];
    }
    if (sine) {
        b.add(rbox(w * 0.5, h * 0.08, d * 0.9, 0.002), mat('steel', 0.3, 0.9), -w * 0.05, y0 + h * 0.04, 0, 'sine_plate');
        for (const s of [-1, 1]) b.add(cyl(h * 0.06, h * 0.06, d * 0.9, 20), mat('chrome'), -w * 0.05 + s * w * 0.18, y0 + h * 0.02, 0, 'sine_roller').rotation.x = PI / 2;
    }
    // lead screw out of the base towards the handle
    b.add(cyl(0.009, 0.009, w * 0.5, 16), mat('steel', 0.25, 0.9), w * 0.2, y0 + base_h + jaw_h * 0.25, 0, 'screw').rotation.z = PI / 2;
    const handle = b.pivot('handle', w * 0.46, y0 + base_h + jaw_h * 0.25, 0, { kind: 'spin', axis: 'x', per_click_rad: PI / 10, drives });
    b.add(cyl(0.011, 0.011, 0.02, 16), mat('black_oxide', 0.3, 0.8), 0, 0, 0, 'hub', handle).rotation.z = PI / 2;
    b.add(cyl(0.004, 0.004, d * 1.2, 10), mat('steel', 0.2, 0.9), 0, 0, 0, 'bar', handle).rotation.x = PI / 2;
    for (const s of [-1, 1]) b.add(new THREE.SphereGeometry(0.008, 12, 8), mat('black_oxide', 0.4, 0.6), 0, 0, s * d * 0.6, 'knob', handle);
    return b.group;
}

function jaws(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const finish = n.includes('printed') ? mat('#e0a030', 0.75) : mat('aluminium', 0.4, 0.85);
    for (const s of [-1, 1]) {
        const g = new THREE.Group();
        b.group.add(g);
        g.position.set(0, 0, s * d * 0.28);
        b.add(rbox(w, h, d * 0.45, 0.002), finish, 0, y0 + h / 2, 0, 'jaw', g);
        if (n.includes('step')) b.add(box(w * 0.95, h * 0.35, d * 0.2), finish, 0, y0 + h * 0.85, -s * d * 0.1, 'step', g);
        for (let i = 0; i < 2; i++) b.add(cyl(0.0035, 0.0035, 0.002, 10), mat('chrome'), -w * 0.3 + i * w * 0.6, y0 + h + 0.0006, s * 0.0, 'cap_screw', g);
        if (n.includes('aluminium')) for (let i = 0; i < 6; i++) b.add(box(w * 0.8, 0.0006, 0.0006), mat('#9fa4a9'), 0, y0 + h * 0.9, -s * d * 0.1 + i * 0.002, 'machining_line', g);
    }
    return b.group;
}

function clamp_step(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('black_oxide', 0.4, 0.7);
    if (n.includes('cam') || n.includes('toggle')) {
        b.add(rbox(w * 0.7, h * 0.3, d, 0.003), steel, 0, y0 + h * 0.15, 0, 'base');
        const lever = b.pivot('lever', -w * 0.15, y0 + h * 0.45, 0, { kind: 'hinge', axis: 'z', open_rad: 1.2, closed_rad: 0 });
        b.add(rbox(w * 0.55, h * 0.18, d * 0.5, 0.003), mat('#c8201a', 0.45), w * 0.27, 0, 0, 'lever_arm', lever);
        b.add(rbox(w * 0.12, h * 0.18, d * 0.5, 0.003), mat('rubber'), w * 0.56, 0, 0, 'grip', lever);
        b.add(cyl(0.004, 0.004, d * 0.7, 10), mat('chrome'), 0, 0, 0, 'pivot_pin', lever).rotation.x = PI / 2;
        b.add(rbox(w * 0.25, 0.006, d * 0.6, 0.002), steel, w * 0.35, y0 + h * 0.3 + 0.003, 0, 'foot');
        return b.group;
    }
    const step = n.includes('step') || n.includes('bridge');
    const clamp_h = h * 0.4;
    b.add(rbox(w, clamp_h, d * 0.7, 0.003), steel, 0, y0 + h * 0.5, 0, 'strap');
    if (n.includes('toe')) b.add(rbox(w * 0.15, h * 0.4, d * 0.7, 0.002), steel, -w * 0.4, y0 + h * 0.2, 0, 'toe');
    if (n.includes('side')) b.add(rbox(w * 0.15, h * 0.5, d * 0.7, 0.002), steel, w * 0.35, y0 + h * 0.2, 0, 'side_pad');
    if (n.includes('finger')) b.add(rbox(w * 0.3, h * 0.15, d * 0.4, 0.002), steel, w * 0.5, y0 + h * 0.42, 0, 'finger');
    b.add(cyl(0.005, 0.005, h * 0.9, 12), mat('steel', 0.3, 0.9), 0, y0 + h * 0.45, 0, 'stud');
    const nut = b.pivot('nut', 0, y0 + h * 0.74, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.5 });
    b.add(lathe([[0.0035, 0], [0.0085, 0], [0.0085, 0.0075], [0.0035, 0.0075]], 6), mat('steel', 0.3, 0.9), 0, 0, 0, 'hex_nut', nut);
    if (step) for (let i = 0; i < 3; i++) b.add(box(w * 0.22, h * 0.1, d * 0.7), steel, -w * 0.4 + i * w * 0.1, y0 + h * 0.1 + i * h * 0.1, 0, 'step_block');
    else b.add(rbox(w * 0.22, h * 0.4, d * 0.7, 0.002), steel, -w * 0.38, y0 + h * 0.2, 0, 'heel');
    return b.group;
}

function clamp_hardware(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.35, 0.9);
    if (n.includes('t-nut')) {
        const M = parseFloat(/m(\d+)/.exec(n)?.[1] ?? '6');
        const tw = Math.min(M * 0.0028, w * 0.6);
        b.add(extrude([[-tw / 2, 0], [tw / 2, 0], [tw / 2, h * 0.35], [tw * 0.3, h * 0.35], [tw * 0.3, h * 0.6], [-tw * 0.3, h * 0.6], [-tw * 0.3, h * 0.35], [-tw / 2, h * 0.35]], d * 0.5, 0.0004).rotateY(PI / 2), steel, 0, y0, 0, 't_nut');
        b.add(cyl(M * 0.0004, M * 0.0004, h * 0.3, 12), mat('abs_black'), 0, y0 + h * 0.62, 0, 'thread');
        return b.group;
    }
    if (n.includes('kit')) {
        b.add(rbox(w, h * 0.35, d, 0.004), mat('#c8501a', 0.5), 0, y0 + h * 0.175, 0, 'case');
        for (let i = 0; i < 4; i++) b.add(box(0.014, 0.008, 0.02), steel, -w * 0.3 + i * 0.016, y0 + h * 0.4, -d * 0.25, 'nut');
        for (let i = 0; i < 3; i++) b.add(cyl(0.0025, 0.0025, w * 0.6, 8), steel, 0, y0 + h * 0.4 + i * 0.006, d * 0.1 + i * 0.008, 'stud').rotation.z = PI / 2;
        b.add(rbox(w * 0.25, h * 0.4, d * 0.3, 0.002), mat('black_oxide'), w * 0.3, y0 + h * 0.55, -d * 0.1, 'block');
        return b.group;
    }
    if (n.includes('washer')) {
        for (let i = 0; i < 7; i++) b.add(lathe([[0.003, 0], [0.007, 0], [0.007, 0.0016], [0.003, 0.0016]], 24), steel, -w * 0.25 + (i % 4) * 0.018, y0 + Math.floor(i / 4) * 0.0018 + (i < 4 ? 0 : 0), (i < 4 ? -1 : 1) * d * 0.12, 'washer');
        for (let i = 0; i < 6; i++) b.add(lathe([[0.003, 0], [0.007, 0], [0.007, 0.0016], [0.003, 0.0016]], 24), steel, w * 0.1 + (i % 3) * 0.016, y0 + 0.0016 + (i % 3) * 0.0016, 0, 'washer_stack');
        return b.group;
    }
    if (n.includes('inserts')) {
        for (let i = 0; i < 10; i++) {
            const m = b.add(lathe([[0.0021, 0], [0.0032, 0], [0.0032, 0.008], [0.0021, 0.008]], 14), mat('brass', 0.3, 0.9), -w * 0.4 + (i % 5) * 0.015, y0, (i < 5 ? -1 : 1) * d * 0.2, 'insert');
            m.rotation.z = PI / 2;
            m.position.y = y0 + 0.0032;
        }
        return b.group;
    }
    // bolts assortment: a tray of hex-head bolts
    b.add(rbox(w, 0.004, d, 0.002), mat('#2a6ac8', 0.5), 0, y0 + 0.002, 0, 'tray');
    for (let i = 0; i < 8; i++) {
        const bolt = new THREE.Group();
        bolt.position.set(-w * 0.35 + (i % 4) * 0.02, y0 + 0.007, (i < 4 ? -1 : 1) * d * 0.22);
        bolt.rotation.z = PI / 2;
        b.add(cyl(0.003, 0.003, 0.03, 10), steel, 0, 0, 0, 'bolt_shank', bolt);
        b.add(lathe([[0.0001, 0], [0.005, 0], [0.005, 0.004], [0.0001, 0.004]], 6), steel, 0, 0.015, 0, 'bolt_head', bolt);
        b.group.add(bolt);
    }
    return b.group;
}

function fixture(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const alu = mat('aluminium', 0.45, 0.85);
    if (n.includes('plate')) {
        b.add(rbox(w, h, d, 0.003), alu, 0, y0 + h / 2, 0, 'plate');
        const pitch = n.includes('m8') ? 0.025 : 0.02;
        const hole = cached(`pl${pitch}`, () => new THREE.CylinderGeometry(pitch * 0.18, pitch * 0.18, 0.0008, 12));
        const nx = Math.floor((w * 0.94) / pitch), nz = Math.floor((d * 0.94) / pitch);
        for (let i = 0; i < nx; i++) for (let j = 0; j < nz; j++) b.add(hole, mat('#15171a'), (i - (nx - 1) / 2) * pitch, y0 + h + 0.0002, (j - (nz - 1) / 2) * pitch, 'hole');
        return b.group;
    }
    b.add(rbox(w * 0.9, 0.006, d * 0.9, 0.002), alu, 0, y0 + 0.003, 0, 'base_plate');
    if (n.includes('dowel')) {
        for (let i = 0; i < 8; i++) b.add(cyl(0.003, 0.003, 0.016, 14), mat('steel', 0.2, 0.95), -w * 0.3 + (i % 4) * 0.025, y0 + 0.014, (i < 4 ? -1 : 1) * 0.04, 'dowel_pin');
    } else if (n.includes('corner')) {
        b.add(box(w * 0.5, h * 3, 0.012), mat('black_oxide', 0.4, 0.7), -w * 0.1, y0 + h * 1.6, -d * 0.35, 'rail_a');
        b.add(box(0.012, h * 3, d * 0.6), mat('black_oxide', 0.4, 0.7), -w * 0.34, y0 + h * 1.6, -d * 0.05, 'rail_b');
    } else if (n.includes('l-stop')) {
        b.add(box(w * 0.4, h * 2.5, 0.01), mat('black_oxide', 0.4, 0.7), 0, y0 + h * 1.3, 0, 'stop_a');
        b.add(box(0.01, h * 2.5, d * 0.4), mat('black_oxide', 0.4, 0.7), w * 0.2, y0 + h * 1.3, d * 0.2, 'stop_b');
    } else {
        for (let i = 0; i < 4; i++) b.add(rbox(0.02, h * 2, 0.012, 0.002), mat('black_oxide', 0.4, 0.7), -w * 0.3 + i * 0.06, y0 + h * 1.1, 0, 'locating_stop');
    }
    return b.group;
}

function raise_block(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    if (n.includes('parallels')) {
        for (let i = 0; i < 3; i++) b.add(rbox(w * 0.85, h * 0.35 + i * h * 0.12, d * 0.5, 0.0008), steel, 0, y0 + (h * 0.35 + i * h * 0.12) / 2, -d * 0.3 + i * d * 0.3, 'parallel');
    } else if (n.includes('1-2-3')) {
        const blk = rbox(w * 0.5, h * 0.7, d * 0.9, 0.001);
        b.add(blk, steel, 0, y0 + h * 0.35, 0, 'block');
        for (let i = 0; i < 6; i++) b.add(cyl(0.004, 0.004, h * 0.72, 14), mat('#15171a'), -w * 0.18 + (i % 3) * w * 0.18, y0 + h * 0.35, (i < 3 ? -1 : 1) * d * 0.25, 'hole');
    } else if (n.includes('v-blocks')) {
        const prof = [[-w * 0.2, 0], [w * 0.2, 0], [w * 0.2, h * 0.8], [0.004, h * 0.8], [0, h * 0.5], [-0.004, h * 0.8], [-w * 0.2, h * 0.8]] as Array<[number, number]>;
        const vb = extrude(prof, d * 0.85, 0.0006);
        b.add(vb, steel, 0, y0, 0, 'v_block');
        b.add(box(0.004, h * 0.5, d * 0.85), mat('black_oxide'), 0, y0 + h * 0.55, 0, 'groove');
    } else {
        b.add(box(w * 0.5, 0.012, d * 0.9), steel, 0, y0 + 0.006, 0, 'base');
        b.add(box(0.012, h * 0.95, d * 0.9), steel, -w * 0.2, y0 + h * 0.48, 0, 'upright');
        for (let i = 0; i < 3; i++) b.add(cyl(0.004, 0.004, 0.014, 12), mat('#15171a'), -w * 0.2, y0 + h * 0.3 + i * h * 0.22, (i - 1) * d * 0.3, 'slot');
    }
    return b.group;
}

function spoilboard(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('pods')) {
        b.add(rbox(w * 0.8, h * 0.5, d * 0.8, 0.003), mat('black_oxide', 0.4, 0.6), 0, y0 + h * 0.25, 0, 'manifold');
        for (let i = 0; i < 6; i++) b.add(cyl(0.032, 0.036, h * 0.5, 24), mat('#c8501a', 0.5), -w * 0.25 + (i % 3) * w * 0.25, y0 + h * 0.75, (i < 3 ? -1 : 1) * d * 0.22, 'pod');
        b.add(tube([[w * 0.4, y0 + h * 0.3, 0], [w * 0.48, y0 + h * 0.3, d * 0.1], [w * 0.5, y0 + 0.01, d * 0.3]], 0.008, 24), mat('abs_black'), 0, 0, 0, 'hose');
        return b.group;
    }
    if (n.includes('gasket')) {
        b.add(tube(Array.from({ length: 24 }, (_, i) => [Math.cos(i / 4) * (0.05 + i * 0.0028), y0 + 0.004 + i * 0.0004, Math.sin(i / 4) * (0.05 + i * 0.0028)] as [number, number, number]), 0.0026, 120), mat('#1a1c20', 0.8), 0, 0, 0, 'cord');
        return b.group;
    }
    if (n.includes('tape')) {
        b.add(rbox(w * 0.95, h * 0.5, d * 0.95, 0.002), mat('#c9a06a', 0.9), 0, y0 + h * 0.25, 0, 'sheet');
        const roll = b.pivot('tape_roll', -w * 0.3, y0 + h * 0.7, 0, { kind: 'spin', axis: 'z', per_click_rad: 0.5 });
        b.add(lathe([[0.016, 0], [0.04, 0], [0.04, 0.03], [0.016, 0.03]], 28), mat('#f0d450', 0.5), 0, 0, 0, 'roll', roll).rotation.x = PI / 2;
        b.add(lathe([[0.007, 0], [0.014, 0], [0.014, 0.1], [0.007, 0.1]], 20), mat('white_plastic'), w * 0.3, y0 + h * 0.5, 0, 'glue_bottle');
        return b.group;
    }
    b.add(rbox(w, h, d, 0.002), mat('#b88c58', 0.9), 0, y0 + h / 2, 0, 'board');
    const pitch = 0.05;
    for (let i = 0; i < Math.floor(w / pitch) - 1; i++) b.add(box(0.0012, 0.0012, d * 0.96), mat('#8a6a42', 0.95), -w / 2 + (i + 1) * pitch, y0 + h + 0.0002, 0, 'groove');
    for (let i = 0; i < Math.floor(d / pitch) - 1; i++) b.add(box(w * 0.96, 0.0012, 0.0012), mat('#8a6a42', 0.95), 0, y0 + h + 0.0002, -d / 2 + (i + 1) * pitch, 'groove');
    for (const sx of [-1, 1]) for (const sz of [-1, 1]) b.add(cyl(0.004, 0.004, 0.001, 12), mat('chrome'), sx * (w / 2 - 0.02), y0 + h + 0.0004, sz * (d / 2 - 0.02), 'screw');
    return b.group;
}

function magnetic(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    if (source.name.toLowerCase().includes('parallels')) {
        for (let i = 0; i < 2; i++) { b.add(rbox(w * 0.85, h * 0.8, d * 0.3, 0.002), mat('steel', 0.3, 0.9), 0, y0 + h * 0.4, (i - 0.5) * d * 0.5, 'parallel'); for (let k = 0; k < 8; k++) b.add(box(w * 0.05, 0.0008, d * 0.3), mat('black_oxide'), -w * 0.35 + k * w * 0.1, y0 + h * 0.8 + 0.0004, (i - 0.5) * d * 0.5, 'pole'); }
        return b.group;
    }
    b.add(rbox(w, h * 0.85, d, 0.003), mat('#4a4f56', 0.4, 0.7), 0, y0 + h * 0.425, 0, 'body');
    for (let i = 0; i < 12; i++) b.add(box(w * 0.04, 0.0008, d * 0.9), mat(i % 2 === 0 ? 'steel' : 'brass', 0.3, 0.9), -w * 0.43 + i * w * 0.078, y0 + h * 0.85 + 0.0004, 0, 'pole');
    const lever = b.pivot('lever', w * 0.5, y0 + h * 0.4, 0, { kind: 'hinge', axis: 'z', open_rad: 0.9, closed_rad: 0 });
    b.add(cyl(0.005, 0.005, w * 0.2, 10), mat('black_oxide'), w * 0.1, 0, 0, 'lever_arm', lever).rotation.z = PI / 2;
    b.add(new THREE.SphereGeometry(0.008, 12, 8), mat('led_red'), w * 0.2, 0, 0, 'lever_knob', lever);
    return b.group;
}

function lathe_hold(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    const dark = mat('black_oxide', 0.4, 0.7);
    const R = Math.min(w, d) * 0.45;
    if (n.includes('3-jaw') || n.includes('4-jaw') || n.includes('collet chuck')) {
        const jawn = n.includes('4-jaw') ? 4 : n.includes('3-jaw') ? 3 : 0;
        b.add(lathe([[0.0001, 0], [R * 0.6, 0], [R * 0.6, h * 0.25], [R, h * 0.3], [R, h * 0.85], [R * 0.9, h]], 48), dark, 0, y0, 0, 'body');
        b.add(cyl(R * 0.3, R * 0.3, 0.001, 24), mat('#101214'), 0, y0 + h + 0.0004, 0, 'bore').rotation.x = 0;
        const spin = b.pivot('scroll', 0, y0 + h, 0, { kind: 'spin', axis: 'y', per_click_rad: PI / 18 });
        if (jawn > 0) for (let i = 0; i < jawn; i++) { const a = (i / jawn) * PI * 2; b.add(box(R * 0.22, h * 0.3, R * 0.3), steel, Math.cos(a) * R * 0.45, h * 0.1, Math.sin(a) * R * 0.45, 'jaw', spin).rotation.y = -a; b.add(cyl(0.004, 0.004, 0.003, 8), mat('chrome'), Math.cos(a) * R * 0.8, -h * 0.05, Math.sin(a) * R * 0.8, 'key_socket', spin); }
        else b.add(lathe([[R * 0.2, 0], [R * 0.7, 0], [R * 0.6, h * 0.12], [R * 0.3, h * 0.12]], 24), steel, 0, 0, 0, 'collet_nose', spin);
        return b.group;
    }
    if (n.includes('faceplate')) {
        b.add(cyl(R * 1.05, R * 1.05, h * 0.18, 56), dark, 0, y0 + h * 0.09, 0, 'plate');
        for (let i = 0; i < 4; i++) { const a = (i * PI) / 2 + PI / 4; b.add(box(R * 0.8, 0.002, 0.008), mat('#101214'), Math.cos(a) * R * 0.5, y0 + h * 0.19, Math.sin(a) * R * 0.5, 'slot').rotation.y = -a; }
        b.add(cyl(R * 0.2, R * 0.2, h * 0.5, 24), steel, 0, y0 + h * 0.35, 0, 'hub');
        return b.group;
    }
    if (n.includes('tailstock')) {
        b.add(rbox(w * 0.8, h * 0.3, d * 0.8, 0.004), mat('#3a6e5a', 0.45, 0.5), 0, y0 + h * 0.15, 0, 'base');
        b.add(rbox(w * 0.55, h * 0.45, d * 0.6, 0.004), mat('#3a6e5a', 0.45, 0.5), 0, y0 + h * 0.5, 0, 'body');
        const quill = b.pivot('quill', 0, y0 + h * 0.55, d * 0.3, { kind: 'slide', axis: 'z', travel: d * 0.2 });
        b.add(cyl(R * 0.3, R * 0.3, d * 0.35, 24), steel, 0, 0, d * 0.07, 'quill_body', quill).rotation.x = PI / 2;
        b.add(lathe([[0.0001, 0], [R * 0.25, 0], [R * 0.25, d * 0.04], [0.0001, d * 0.12]]), steel, 0, 0, d * 0.25, 'centre_cone', quill).rotation.x = PI / 2;
        const wheel = b.pivot('handwheel', 0, y0 + h * 0.55, -d * 0.32, { kind: 'spin', axis: 'z', per_click_rad: 0.4 });
        b.add(cyl(R * 0.5, R * 0.5, 0.012, 32), dark, 0, 0, 0, 'wheel', wheel).rotation.x = PI / 2;
        b.add(cyl(0.004, 0.004, 0.03, 8), mat('black_oxide'), R * 0.4, 0, 0.012, 'wheel_handle', wheel);
        return b.group;
    }
    if (n.includes('centre')) {
        const live = n.includes('live');
        b.add(lathe([[0.0001, 0], [R * 0.3, 0], [R * 0.3, h * 0.35], [R * 0.45, h * 0.4]], 28), steel, 0, y0, 0, 'morse_taper');
        if (live) b.add(lathe([[R * 0.45, 0], [R * 0.55, 0], [R * 0.55, h * 0.3], [R * 0.4, h * 0.38]], 28), dark, 0, y0 + h * 0.4, 0, 'bearing_housing');
        b.add(lathe([[R * 0.4, 0], [R * 0.2, h * 0.2], [0.0001, h * 0.3]], 28), steel, 0, y0 + h * (live ? 0.7 : 0.4), 0, 'point');
        return b.group;
    }
    if (n.includes('rest')) {
        b.add(rbox(w * 0.9, h * 0.15, d * 0.7, 0.004), mat('#3a6e5a', 0.45, 0.5), 0, y0 + h * 0.075, 0, 'base');
        b.add(extrude([[-w * 0.4, 0], [w * 0.4, 0], [w * 0.4, h * 0.5], [w * 0.25, h * 0.9], [-w * 0.25, h * 0.9], [-w * 0.4, h * 0.5]], d * 0.15, 0.002), mat('#3a6e5a', 0.45, 0.5), 0, y0 + h * 0.1, 0, 'frame');
        for (let i = 0; i < (n.includes('follow') ? 2 : 3); i++) { const a = -PI / 2 + i * (PI / 1.6) - PI / 3.2; const fing = b.pivot(`finger_${i}`, Math.cos(a) * w * 0.2, y0 + h * 0.55 + Math.sin(a) * h * 0.3, d * 0.08, { kind: 'slide', axis: 'x', travel: -0.01 * Math.sign(Math.cos(a) || 1) }); b.add(cyl(0.004, 0.004, w * 0.2, 10), steel, 0, 0, 0, 'finger_rod', fing).rotation.z = a; b.add(cyl(0.007, 0.007, 0.01, 14), mat('brass', 0.4, 0.8), Math.cos(a) * -w * 0.1, Math.sin(a) * -w * 0.1, 0, 'roller', fing).rotation.x = PI / 2; }
        return b.group;
    }
    if (n.includes('rotary table') || n.includes('indexer')) {
        const idxr = n.includes('indexer');
        b.add(cylinder_base(R, h * 0.55), mat('#3a4a6a', 0.45, 0.5), 0, y0 + h * 0.275, 0, 'base');
        const table = b.pivot('table', 0, y0 + h * 0.55, 0, { kind: 'spin', axis: 'y', per_click_rad: PI / 36 });
        b.add(lathe([[0.0001, 0], [R, 0], [R, h * 0.08], [0.0001, h * 0.08]], 56), mat('steel', 0.35, 0.9), 0, 0, 0, 'table_plate', table);
        for (let i = 0; i < 4; i++) { const a = (i * PI) / 2; b.add(box(R * 1.7, 0.0015, 0.008), mat('#101214'), 0, h * 0.082, 0, 't_slot', table).rotation.y = a + (i % 2 ? 0 : 0); if (i > 1) break; }
        const hw = b.pivot('handwheel', R * 1.1, y0 + h * 0.3, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.4 });
        b.add(cyl(0.022, 0.022, 0.01, 28), mat('black_oxide', 0.4, 0.7), 0, 0, 0, 'wheel', hw).rotation.z = PI / 2;
        b.add(cyl(0.004, 0.004, 0.02, 8), mat('brass'), 0, 0.016, 0.008, 'crank', hw);
        if (idxr) b.add(cyl(R * 0.3, R * 0.3, h * 0.2, 6), steel, -R * 0.9, y0 + h * 0.3, 0, 'dividing_plate');
        return b.group;
    }
    return lathe_hold({ ...source, name: '3-jaw chuck' }, { w, h, d });
}

function cylinder_base(r: number, h: number): THREE.BufferGeometry { return new THREE.CylinderGeometry(r * 1.1, r * 1.2, h, 48); }

function laser_hold(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.35, 0.9);
    if (n.includes('honeycomb')) {
        for (let i = 0; i < 12; i++) b.add(cyl(0.004, 0.004, h * 1.2, 12), steel, -w * 0.15 + (i % 4) * 0.02, y0 + h * 0.6, (Math.floor(i / 4) - 1) * 0.02, 'pin');
        for (let i = 0; i < 4; i++) b.add(cyl(0.007, 0.007, 0.003, 14), mat('black_oxide'), -w * 0.15 + i * 0.02, y0 + h * 1.18, -0.02, 'pin_head');
        return b.group;
    }
    if (n.includes('magnets')) {
        for (let i = 0; i < 6; i++) { b.add(cyl(0.01, 0.01, h * 0.6, 20), mat('black_oxide', 0.4, 0.7), -w * 0.2 + (i % 3) * 0.035, y0 + h * 0.3, (i < 3 ? -1 : 1) * 0.025, 'magnet'); b.add(cyl(0.007, 0.007, h * 0.15, 16), mat('#c8201a'), -w * 0.2 + (i % 3) * 0.035, y0 + h * 0.65, (i < 3 ? -1 : 1) * 0.025, 'cap'); }
        return b.group;
    }
    if (n.includes('rotary roller')) {
        b.add(rbox(w * 0.9, h * 0.4, d * 0.6, 0.004), mat('#3a4a6a', 0.45, 0.5), 0, y0 + h * 0.2, 0, 'base');
        for (const s of [-1, 1]) { const r = b.pivot(s < 0 ? 'roller_a' : 'roller_b', 0, y0 + h * 0.6, s * d * 0.18, { kind: 'spin', axis: 'x', per_click_rad: 0.4 }); b.add(cyl(0.012, 0.012, w * 0.7, 24), mat('rubber'), 0, 0, 0, 'roller', r).rotation.z = PI / 2; }
        return b.group;
    }
    if (n.includes('rotary chuck')) {
        b.add(rbox(w * 0.9, h * 0.4, d * 0.5, 0.004), mat('#3a4a6a', 0.45, 0.5), 0, y0 + h * 0.2, 0, 'base');
        const c = b.pivot('chuck', -w * 0.25, y0 + h * 0.6, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.4 });
        b.add(cyl(0.032, 0.032, 0.04, 28), steel, 0, 0, 0, 'chuck_body', c).rotation.z = PI / 2;
        for (let i = 0; i < 3; i++) { const a = (i * PI * 2) / 3; b.add(box(0.012, 0.018, 0.012), mat('black_oxide'), -0.022, Math.cos(a) * 0.02, Math.sin(a) * 0.02, 'jaw', c); }
        return b.group;
    }
    if (n.includes('lifting')) {
        for (let i = 0; i < 4; i++) b.add(rbox(0.04, h * 0.9, 0.04, 0.002), mat('#c9a06a', 0.6), -w * 0.2 + i * 0.06, y0 + h * 0.45, 0, 'block');
        return b.group;
    }
    b.add(rbox(w * 0.95, 0.004, d * 0.95, 0.002), mat('black_oxide', 0.5, 0.6), 0, y0 + 0.002, 0, 'frame');
    for (let i = 0; i < 14; i++) b.add(box(w * 0.92, h * 0.9, 0.004), steel, 0, y0 + h * 0.5, -d * 0.45 + i * (d * 0.9 / 13), 'slat');
    return b.group;
}

function plotter_hold(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('magnets')) for (let i = 0; i < 4; i++) { b.add(cyl(0.012, 0.012, h * 0.8, 20), mat('#4a4f56', 0.4, 0.7), -0.03 + (i % 2) * 0.06, y0 + h * 0.4, (i < 2 ? -1 : 1) * 0.03, 'magnet'); }
    else if (n.includes('vacuum')) { b.add(rbox(w * 0.95, h, d * 0.95, 0.003), mat('#3a4a6a', 0.45, 0.5), 0, y0 + h / 2, 0, 'platen'); for (let i = 0; i < 5; i++) for (let j = 0; j < 5; j++) b.add(cyl(0.0016, 0.0016, 0.001, 8), mat('#101214'), (i - 2) * 0.016, y0 + h + 0.0004, (j - 2) * 0.016, 'vent'); }
    else if (n.includes('clips')) for (let i = 0; i < 3; i++) { b.add(extrude([[0, 0], [0.03, 0], [0.03, 0.0015], [0.002, 0.0015], [0.002, 0.012], [0, 0.012]], 0.012, 0.0003).rotateY(0), mat('chrome'), -0.03 + i * 0.03, y0, -0.01 + i * 0.01, 'clip'); }
    else for (let i = 0; i < 5; i++) b.add(cyl(0.012, 0.012, 0.0008, 20), mat('#e9e0c4', 0.9), -0.03 + (i % 3) * 0.03, y0 + 0.0004, (i < 3 ? -0.02 : 0.02), 'dot');
    return b.group;
}

function pcb_hold(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const alu = mat('aluminium', 0.4, 0.85);
    if (n.includes('rails')) { for (const s of [-1, 1]) b.add(extrude([[0, 0], [0.02, 0], [0.02, h * 0.3], [0.006, h * 0.3], [0.006, h], [0, h]], w * 0.9, 0.0008).rotateY(PI / 2), alu, s * d * 0.3 - 0.01, y0, 0, 'rail'); b.add(box(w * 0.5, 0.0016, d * 0.5), mat('#1f6b3a', 0.5), 0, y0 + h * 0.32, 0, 'pcb'); }
    else if (n.includes('support')) for (let i = 0; i < 9; i++) { b.add(cyl(0.003, 0.003, h * 0.8, 12), mat('brass', 0.3, 0.9), (i % 3 - 1) * 0.03, y0 + h * 0.4, (Math.floor(i / 3) - 1) * 0.03, 'support_pin'); }
    else if (n.includes('tooling')) for (let i = 0; i < 4; i++) { b.add(cyl(0.0015, 0.0015, h, 10), mat('steel', 0.2, 0.95), (i % 2 - 0.5) * 0.08, y0 + h / 2, (Math.floor(i / 2) - 0.5) * 0.06, 'tooling_pin'); b.add(cyl(0.004, 0.004, 0.002, 12), mat('steel'), (i % 2 - 0.5) * 0.08, y0 + 0.001, (Math.floor(i / 2) - 0.5) * 0.06, 'pin_base'); }
    else { b.add(rbox(w, h * 0.5, d, 0.003), alu, 0, y0 + h * 0.25, 0, 'frame'); b.add(box(w * 0.7, 0.0016, d * 0.7), mat('#1f6b3a', 0.5), 0, y0 + h * 0.52, 0, 'pcb'); for (const sx of [-1, 1]) { const c = b.pivot(sx < 0 ? 'clamp_a' : 'clamp_b', sx * w * 0.42, y0 + h * 0.5, 0, { kind: 'slide', axis: 'x', travel: -sx * 0.012 }); b.add(rbox(0.014, h * 0.5, d * 0.3, 0.002), mat('black_oxide'), 0, h * 0.1, 0, 'jaw', c); } }
    return b.group;
}

function clamp_hand(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const iron = mat('#2a2d33', 0.5, 0.6);
    if (n.includes('c-clamp')) {
        const frame = extrude([[-w * 0.2, 0], [w * 0.2, 0], [w * 0.2, h * 0.3], [w * 0.14, h * 0.3], [w * 0.14, h * 0.12], [-w * 0.14, h * 0.12], [-w * 0.14, h * 0.9], [w * 0.2, h * 0.9], [w * 0.2, h], [-w * 0.2, h]], d * 0.45, 0.001);
        b.add(frame, iron, 0, y0, 0, 'frame');
        const screw = b.pivot('screw', 0, y0 + h * 0.8, 0, { kind: 'slide', axis: 'y', travel: -h * 0.25 });
        b.add(cyl(0.004, 0.004, h * 0.8, 10), mat('steel'), 0, -h * 0.1, 0, 'thread', screw);
        b.add(cyl(0.01, 0.01, 0.004, 16), mat('black_oxide'), 0, -h * 0.5, 0, 'swivel_pad', screw);
        b.add(cyl(0.003, 0.003, w * 0.35, 8), mat('steel'), 0, h * 0.28, 0, 'tommy_bar', screw).rotation.z = PI / 2;
        return b.group;
    }
    if (n.includes('spring')) {
        const jaw = extrude([[0, 0], [w * 0.5, h * 0.1], [w * 0.5, h * 0.35], [0, h * 0.3]], d * 0.18, 0.001);
        for (const s of [0, 1]) { const arm = b.pivot(s ? 'arm_b' : 'arm_a', 0, y0 + h * 0.3, 0, { kind: 'hinge', axis: 'z', open_rad: s ? 0.2 : -0.2, closed_rad: 0 }); b.add(jaw, mat('#e0b030', 0.5), 0, 0, 0, 'jaw', arm); arm.scale.y = s ? -1 : 1; b.add(rbox(w * 0.35, h * 0.22, d * 0.2, 0.002), mat('#c8201a', 0.5), -w * 0.18, h * (s ? -0.05 : 0.05), 0, 'grip', arm); }
        b.add(cyl(0.006, 0.006, d * 0.2, 12), mat('chrome'), 0, y0 + h * 0.3, 0, 'pivot').rotation.x = PI / 2;
        return b.group;
    }
    const bench = n.includes('bench');
    if (bench) {
        b.add(rbox(w * 0.5, h * 0.35, d * 0.9, 0.004), mat('#3a6e5a', 0.45, 0.5), -w * 0.2, y0 + h * 0.175, 0, 'body');
        const jaw = b.pivot('moving_jaw', w * 0.12, y0 + h * 0.35, 0);
        b.add(rbox(w * 0.14, h * 0.5, d * 0.9, 0.003), mat('#3a6e5a', 0.45, 0.5), 0, h * 0.25, 0, 'jaw', jaw);
        b.add(rbox(w * 0.12, h * 0.5, d * 0.9, 0.003), mat('#3a6e5a', 0.45, 0.5), -w * 0.4, y0 + h * 0.6, 0, 'fixed_jaw');
        b.add(cyl(0.01, 0.01, w * 0.4, 14), mat('steel'), w * 0.2, y0 + h * 0.3, 0, 'screw').rotation.z = PI / 2;
        const handle = b.pivot('handle', w * 0.45, y0 + h * 0.3, 0, { kind: 'spin', axis: 'x', per_click_rad: PI / 10, drives: [{ node: 'moving_jaw', axis: 'x', per_rad: -0.004, min: -w * 0.32, max: 0 }] });
        b.add(cyl(0.004, 0.004, d * 1.1, 8), mat('steel'), 0, 0, 0, 'bar', handle).rotation.x = PI / 2;
        return b.group;
    }
    // F-clamp: long bar, fixed head, sliding arm with screw
    b.add(rbox(w * 0.96, h * 0.12, d * 0.35, 0.002), mat('steel', 0.35, 0.9), 0, y0 + h * 0.4, 0, 'bar');
    b.add(rbox(w * 0.06, h * 0.9, d * 0.45, 0.004), mat('#c8201a', 0.5), -w * 0.46, y0 + h * 0.45, 0, 'fixed_head');
    const arm = b.pivot('sliding_arm', w * 0.2, y0 + h * 0.4, 0, { kind: 'slide', axis: 'x', travel: -w * 0.5 });
    b.add(rbox(w * 0.06, h * 0.8, d * 0.45, 0.004), mat('#c8201a', 0.5), 0, h * 0.05, 0, 'arm_body', arm);
    b.add(cyl(0.006, 0.006, w * 0.18, 10), mat('steel'), w * 0.1, h * 0.28, 0, 'screw', arm).rotation.z = PI / 2;
    b.add(rbox(0.02, h * 0.18, d * 0.3, 0.003), mat('black_oxide'), w * 0.2, h * 0.28, 0, 'handle_grip', arm);
    return b.group;
}

const has = (...subs: string[]) => (s: ModelSource): boolean => subs.some(p => s.id.startsWith(p));
void idx; void works;

export const HOLDING_RULES: ModelRule[] = [
    { name: 'vise', match: has('vise_machine'), build: vise, pose: { az: -32, el: 26 } },
    { name: 'vise_jaws', match: has('vise_jaws'), build: jaws, pose: { az: -30, el: 30, zoom: 1.3 } },
    { name: 'clamp_step', match: has('clamp_step'), build: clamp_step, pose: { az: -30, el: 30, zoom: 1.3 } },
    { name: 'clamp_hardware', match: has('clamp_hardware'), build: clamp_hardware, pose: { az: -30, el: 36, zoom: 1.4 } },
    { name: 'fixture', match: has('fixture_plate'), build: fixture, pose: { az: -30, el: 36, zoom: 1.2 } },
    { name: 'raise_block', match: has('raise_block'), build: raise_block, pose: { az: -30, el: 30, zoom: 1.2 } },
    { name: 'spoilboard', match: has('spoilboard'), build: spoilboard, pose: { az: -30, el: 40 } },
    { name: 'magnetic', match: has('magnetic_hold'), build: magnetic, pose: { az: -30, el: 34 } },
    { name: 'rotary_holding', match: has('rotary_holding'), build: lathe_hold, pose: { az: -32, el: 28, zoom: 1.1 } },
    { name: 'laser_hold', match: has('laser_hold'), build: laser_hold, pose: { az: -30, el: 36, zoom: 1.2 } },
    { name: 'plotter_hold', match: has('plotter_hold'), build: plotter_hold, pose: { az: -30, el: 40, zoom: 1.4 } },
    { name: 'pcb_hold', match: has('pcb_hold'), build: pcb_hold, pose: { az: -30, el: 40, zoom: 1.2 } },
    { name: 'clamp_hand', match: has('clamp_hand'), build: clamp_hand, pose: { az: -30, el: 24, zoom: 1.1 } },
];
