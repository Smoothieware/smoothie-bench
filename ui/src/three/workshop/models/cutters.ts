// External
import * as THREE from 'three';

// Ours
import { Builder, MM, box, cached, cyl, lathe, mat, rbox, works } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;

/** The first number in the name followed by "mm" (a diameter), else a fallback. */
function mm_of(name: string, fallback: number): number {
    const m = /(\d+(?:\.\d+)?)\s*mm/i.exec(name);
    return m === null ? fallback : parseFloat(m[1]!);
}

/** `n` helical grooves wound round a cylinder of radius `r` and length `len` (centred on y = 0): flutes of a cutter or drill. */
function flutes(b: Builder, parent: THREE.Object3D, r: number, len: number, n: number, turns: number, _wire: number, y: number, name = 'flute'): void {
    // one ground body with `n` helical grooves cut into it: radius dips along each helix, so the flutes shade like real ones
    const geo = cached(`fl${r.toFixed(5)}:${len.toFixed(5)}:${turns.toFixed(2)}:${n}`, () => {
        const around = Math.max(36, n * 16), rings = Math.max(16, Math.round(turns * 16));
        const positions: number[] = [], index: number[] = [];
        for (let j = 0; j <= rings; j++) {
            const t = j / rings;
            for (let i = 0; i <= around; i++) {
                const theta = (i / around) * PI * 2;
                const c = Math.cos(n * (theta - t * turns * PI * 2 / Math.max(n, 1) * Math.max(n, 1) / n));
                const k = Math.min(1, Math.max(0, (c - 0.15) / 0.85));
                const rad = r * (1 - 0.62 * k * k * (3 - 2 * k));
                positions.push(rad * Math.cos(theta), (t - 0.5) * len, rad * Math.sin(theta));
            }
        }
        for (let j = 0; j < rings; j++) for (let i = 0; i < around; i++) {
            const p = j * (around + 1) + i, q = p + around + 1;
            index.push(p, p + 1, q, p + 1, q + 1, q);
        }
        const g = new THREE.BufferGeometry();
        g.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
        g.setIndex(index);
        g.computeVertexNormals();
        return g;
    });
    b.add(geo, mat('#c3c8ce', 0.22, 0.95), 0, y, 0, name, parent);
}

interface ToolSpec { h: number; D: number; shank: number; flute_len: number; flutes: number; helix: number }

/** The ground shank every cutter shares: a polished cylinder with chamfered ends and a short neck up to the cutting diameter. */
function shank_and_neck(b: Builder, y0: number, s: ToolSpec, neck: number): number {
    const sl = s.h - s.flute_len - neck;
    b.add(lathe([[0.0001, 0], [s.shank / 2 - 0.0004, 0], [s.shank / 2, 0.0005], [s.shank / 2, sl], [s.D / 2, sl + neck]]), mat('steel', 0.2), 0, y0, 0, 'shank');
    return y0 + sl + neck;
}

/** One cutter: a rotated tool stood shank down, cutting end up. `tip` picks the end geometry. */
function cutter(b: Builder, s: ToolSpec, tip: string, cutter_mat: THREE.Material = mat('carbide', 0.28)): void {
    const y0 = -s.h / 2;
    const yc = shank_and_neck(b, y0, s, Math.max(s.D * 0.6, 0.002));
    const R = s.D / 2;
    const body_len = tip === 'ball' ? s.flute_len - R : s.flute_len;
    if (tip === 'vee' || tip === 'cone') return;
    b.add(cyl(R, R, body_len, 28), cutter_mat, 0, yc + body_len / 2, 0, 'cutting_body');
    if (tip === 'ball') {
        b.add(new THREE.SphereGeometry(R, 24, 14, 0, PI * 2, 0, PI / 2), cutter_mat, 0, yc + body_len, 0, 'ball_tip');
    } else if (tip === 'bull') {
        b.add(lathe([[0.0001, 0], [R * 0.6, 0], [R * 0.9, R * 0.1], [R, R * 0.4], [R, R * 0.6]], 28), cutter_mat, 0, yc + body_len - R * 0.6 + R * 0.6, 0, 'bull_tip');
    }
    if (s.flutes > 0) flutes(b, b.group, R * 1.001, body_len * 0.96, s.flutes, s.helix, Math.max(R * 0.16, 0.0002), yc + body_len / 2);
    // the end face: a lighter ring reads as the ground cutting edge
    if (tip === 'flat' || tip === 'bull') b.add(cyl(R * 0.98, R * 0.98, 0.0003, 28), mat('chrome', 0.2), 0, yc + body_len + 0.00015, 0, 'end_face');
}

function endmill(source: ModelSource, { h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const D = mm_of(source.name, n.includes('1/8') ? 3.175 : 3) * MM;
    const m = /(\d) flute/.exec(n);
    const flute_count = m === null ? (n.includes('o-flute') || n.includes('1 flute') ? 1 : n.includes('roughing') ? 4 : 2) : parseInt(m[1]!, 10);
    const shank = D <= 0.0032 ? 0.003175 : D <= 0.006 ? 0.006 : D;
    const long = n.includes('long-reach') || n.includes('tapered');
    const stub = n.includes('stub');
    const flute_len = Math.min(h * (stub ? 0.22 : long ? 0.5 : 0.36), Math.max(D * (stub ? 1.5 : long ? 6 : 3), 0.004));
    const tip = n.includes('ball') || n.includes('tapered') ? 'ball' : n.includes('bull') ? 'bull' : 'flat';
    cutter(b, { h, D, shank, flute_len, flutes: flute_count, helix: n.includes('roughing') ? 3 : 2 }, tip, n.includes('compression') ? mat('#c9a24a', 0.25, 0.8) : n.includes('finishing') ? mat('#2a4d8a', 0.3, 0.8) : mat('carbide', 0.28));
    return b.group;
}

function vbit(source: ModelSource, { h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const angle = (parseFloat(/(\d+) degree/.exec(n)?.[1] ?? '60') * PI) / 180;
    const chamfer = n.includes('chamfer');
    const R = 0.0032;
    const cone_len = Math.min(h * 0.4, R / Math.tan(angle / 2));
    const engrave = n.includes('engraving cone');
    const tip_r = engrave ? mm_of(source.name, 0.1) * MM / 2 : 0.0001;
    const sl = h - cone_len - 0.004;
    b.add(lathe([[0.0001, 0], [0.003, 0], [0.003175, 0.0005], [0.003175, sl], [R, sl + 0.004]]), mat('steel', 0.2), 0, y0, 0, 'shank');
    b.add(lathe([[R, 0], [tip_r, cone_len * (chamfer ? 0.85 : 1)]], 32), mat('carbide', 0.28), 0, y0 + sl + 0.004, 0, 'cone');
    if (chamfer) b.add(cyl(R * 0.3, R * 0.3, cone_len * 0.2, 12), mat('chrome'), 0, y0 + sl + 0.004 + cone_len * 0.9, 0, 'pilot');
    return b.group;
}

function facemill(source: ModelSource, { w, h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const R = Math.min(w, 0.06) / 2;
    if (n.includes('fly')) {
        b.add(cyl(0.008, 0.008, h * 0.6, 24), mat('steel', 0.2), 0, y0 + h * 0.3, 0, 'shank');
        b.add(rbox(R * 2, h * 0.12, 0.012, 0.002), mat('black_oxide', 0.4, 0.6), 0, y0 + h * 0.65, 0, 'bar');
        b.add(rbox(0.006, 0.01, 0.012, 0.001), mat('brass', 0.25), R * 0.92, y0 + h * 0.62, 0, 'insert');
        b.add(cyl(0.003, 0.003, 0.012, 10), mat('chrome'), -R * 0.6, y0 + h * 0.72, 0, 'set_screw');
        return b.group;
    }
    const surf = n.includes('surfacing');
    b.add(cyl(0.008, 0.008, h * 0.45, 24), mat('steel', 0.2), 0, y0 + h * 0.225, 0, 'arbor');
    b.add(lathe([[0.0001, 0], [R, 0], [R, h * 0.12], [R * 0.7, h * 0.2], [0.012, h * 0.22]], 40), mat('#4a4f56', 0.4, 0.7), 0, y0 + h * 0.4, 0, 'body');
    const inserts = surf ? 2 : 6;
    for (let i = 0; i < inserts; i++) {
        const a = (i / inserts) * PI * 2;
        const ins = b.add(box(R * 0.2, h * 0.02, R * 0.2), mat('#c9a24a', 0.25, 0.8), Math.cos(a) * R * 0.9, y0 + h * 0.4 + 0.0005, Math.sin(a) * R * 0.9, 'insert');
        ins.rotation.y = -a + 0.3;
        b.add(cyl(0.0012, 0.0012, 0.0015, 8), mat('chrome'), Math.cos(a) * R * 0.9, y0 + h * 0.4 + 0.0016, Math.sin(a) * R * 0.9, 'screw');
    }
    return b.group;
}

function drill(source: ModelSource, { h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const D = mm_of(source.name, 3) * MM;
    const y0 = -h / 2;
    if (n.includes('step drill')) {
        const steps = 4;
        b.add(cyl(0.005, 0.005, h * 0.4, 24), mat('steel', 0.2), 0, y0 + h * 0.2, 0, 'shank');
        let y = y0 + h * 0.4;
        const gold = mat('#c9a24a', 0.25, 0.8);
        for (let k = 0; k < steps; k++) {
            const r = 0.0062 - k * 0.0011; const len = h * 0.13;
            b.add(lathe([[r + 0.0012, 0], [r, 0.0012], [r, len]], 28), gold, 0, y, 0, 'step');
            y += len;
        }
        b.add(lathe([[0.0016, 0], [0.0001, 0.003]], 20), gold, 0, y, 0, 'point');
        for (const a of [0, PI]) b.add(box(0.0012, y - (y0 + h * 0.4), 0.0014), mat('black_oxide'), Math.cos(a) * 0.0042, (y + y0 + h * 0.4) / 2, Math.sin(a) * 0.0042, 'flute_groove');
        return b.group;
    }
    if (n.includes('countersink') || n.includes('counterbore')) {
        const sink = n.includes('countersink');
        b.add(cyl(0.005, 0.005, h * 0.45, 24), mat('steel', 0.2), 0, y0 + h * 0.225, 0, 'shank');
        if (sink) {
            b.add(lathe([[0.0001, 0], [0.005, 0], [0.0095, h * 0.1], [0.0095, h * 0.16], [0.0015, h * 0.3], [0.0001, h * 0.31]], 32), mat('#c9a24a', 0.25, 0.8), 0, y0 + h * 0.45, 0, 'cone');
            for (let i = 0; i < 3; i++) { const a = (i / 3) * PI * 2; b.add(box(0.0016, h * 0.2, 0.004), mat('black_oxide'), Math.cos(a) * 0.0055, y0 + h * 0.58, Math.sin(a) * 0.0055, 'port').rotation.y = -a; }
        } else {
            b.add(cyl(0.005, 0.005, h * 0.3, 24), mat('steel', 0.25), 0, y0 + h * 0.6, 0, 'cutter');
            b.add(cyl(0.0022, 0.0022, h * 0.25, 16), mat('chrome'), 0, y0 + h * 0.88, 0, 'pilot');
            flutes(b, b.group, 0.0051, h * 0.28, 3, 0.5, 0.0007, y0 + h * 0.6);
        }
        return b.group;
    }
    const centre = n.includes('centre') || n.includes('spot');
    const R = D / 2;
    const shank = n.includes('brad') ? R : Math.min(R, 0.004);
    const fl = h * (centre ? 0.25 : 0.55);
    b.add(lathe([[0.0001, 0], [shank - 0.0003, 0], [shank, 0.0005], [shank, h - fl], [R, h - fl + 0.002]]), mat('steel', 0.2), 0, y0, 0, 'shank');
    const yc = y0 + h - fl + 0.002;
    const point = n.includes('brad') ? [[R, fl - 0.003], [R * 0.2, fl - 0.003], [0.0001, fl]] : centre ? [[R, fl - R * 0.9], [0.0001, fl]] : [[R, fl - R * 0.6 - 0.002], [0.0001, fl - 0.002]];
    b.add(lathe([[R, 0], ...point.map(p => [p[0]!, p[1]!] as [number, number])], 28), mat(n.includes('twist') || n.includes('brad') ? '#2a4d8a' : 'steel', 0.3, 0.85), 0, yc, 0, 'drill_body');
    if (!centre) flutes(b, b.group, R * 1.001, (fl - R * 0.8) * 0.98, 2, 3.5, Math.max(R * 0.18, 0.0002), yc + (fl - R * 0.8) / 2);
    return b.group;
}

function tap_ream(source: ModelSource, { h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('boring')) {
        b.add(cyl(0.007, 0.007, h * 0.4, 24), mat('steel', 0.2), 0, y0 + h * 0.2, 0, 'shank');
        b.add(cyl(0.012, 0.012, h * 0.35, 32), mat('black_oxide', 0.4, 0.7), 0, y0 + h * 0.55, 0, 'head');
        const dial = b.pivot('adjust_dial', 0, y0 + h * 0.72, 0, { kind: 'spin', axis: 'y', per_click_rad: PI / 18 });
        b.add(cyl(0.0105, 0.0105, 0.008, 32), mat('brass', 0.3), 0, 0.004, 0, 'dial', dial);
        for (let i = 0; i < 24; i++) b.add(box(0.0004, 0.002, 0.0006), mat('abs_black'), Math.cos((i / 24) * PI * 2) * 0.0105, 0.006, Math.sin((i / 24) * PI * 2) * 0.0105, 'graduation', dial);
        b.add(cyl(0.0022, 0.0022, h * 0.24, 12), mat('steel', 0.25), 0.007, y0 + h * 0.62, 0, 'boring_bar');
        b.add(box(0.003, 0.003, 0.003), mat('#c9a24a', 0.25, 0.8), 0.007, y0 + h * 0.74, 0, 'insert');
        return b.group;
    }
    const M = /M(\d+)/.exec(source.name)?.[1];
    const D = (M !== undefined ? parseFloat(M) : mm_of(source.name, 6)) * MM;
    const R = D / 2;
    const thread = n.includes('tap') || n.includes('thread');
    b.add(lathe([[0.0001, 0], [R * 0.9, 0], [R * 0.9, h * 0.35], [R, h * 0.36]]), mat('steel', 0.2), 0, y0, 0, 'shank');
    b.add(box(R * 1.2, h * 0.07, R * 1.2), mat('chrome', 0.25), 0, y0 + h * 0.07, 0, 'drive_square').rotation.y = PI / 4;
    const fl = h * 0.55;
    b.add(cyl(R, R, fl, 28), mat(thread ? 'steel' : 'steel', 0.25, 0.9), 0, y0 + h * 0.36 + fl / 2, 0, 'cutting_body');
    if (thread) for (let i = 0; i < Math.round(fl / (R * 0.5)); i++) b.add(new THREE.TorusGeometry(R * 1.0, R * 0.07, 6, 20), mat('steel', 0.25, 0.9), 0, y0 + h * 0.36 + i * R * 0.5 + 0.002, 0, 'thread').rotation.x = PI / 2;
    flutes(b, b.group, R * 1.001, fl * 0.95, n.includes('reamer') ? 6 : 3, n.includes('reamer') ? 0.4 : 0.08, R * 0.1, y0 + h * 0.36 + fl / 2);
    return b.group;
}

function undercut(source: ModelSource, { h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const D = mm_of(source.name, 8) * MM;
    const R = Math.max(D / 2, 0.003);
    const sh = Math.min(0.006, R * 1.0 + 0.002);
    b.add(lathe([[0.0001, 0], [sh / 2, 0], [sh / 2, h * 0.62]]), mat('steel', 0.2), 0, y0, 0, 'shank');
    const yh = y0 + h * 0.62;
    const carb = mat('carbide', 0.28);
    if (n.includes('dovetail')) b.add(lathe([[0.0001, 0], [R * 0.7, 0], [R, h * 0.22], [0.0001, h * 0.22]], 32), carb, 0, yh, 0, 'dovetail');
    else if (n.includes('t-slot')) { b.add(cyl(sh / 2, sh / 2, h * 0.14, 14), mat('steel', 0.2), 0, yh + h * 0.07, 0, 'neck'); b.add(cyl(R, R, h * 0.1, 32), carb, 0, yh + h * 0.19, 0, 'disc'); for (let i = 0; i < 6; i++) b.add(box(0.0016, h * 0.1, 0.0016), mat('#c9a24a', 0.25, 0.8), Math.cos((i / 6) * PI * 2) * R, yh + h * 0.19, Math.sin((i / 6) * PI * 2) * R, 'tooth'); }
    else if (n.includes('keyseat')) { b.add(cyl(sh / 2, sh / 2, h * 0.1, 14), mat('steel', 0.2), 0, yh + h * 0.05, 0, 'neck'); b.add(cyl(R, R, h * 0.06, 32), carb, 0, yh + h * 0.14, 0, 'disc'); }
    else { b.add(cyl(0.0012, 0.0012, h * 0.18, 10), mat('steel', 0.2), 0, yh + h * 0.09, 0, 'neck'); b.add(new THREE.SphereGeometry(R, 24, 16), carb, 0, yh + h * 0.18 + R * 0.4, 0, 'ball'); }
    return b.group;
}

function router_bit(source: ModelSource, { h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const D = mm_of(source.name, 8) * MM;
    const R = Math.max(D, 0.008) / 2 + 0.003;
    b.add(lathe([[0.0001, 0], [0.003, 0], [0.003, h * 0.5]]), mat('steel', 0.2), 0, y0, 0, 'shank');
    const yh = y0 + h * 0.5;
    const body = mat('black_oxide', 0.4, 0.7);
    const bit = mat('#c9a24a', 0.25, 0.8);
    if (n.includes('flush')) { b.add(cyl(0.005, 0.005, h * 0.35, 20), body, 0, yh + h * 0.175, 0, 'cutter'); b.add(cyl(0.006, 0.006, 0.004, 20), mat('chrome'), 0, yh + h * 0.37, 0, 'bearing'); }
    else if (n.includes('roundover')) { b.add(lathe([[0.0001, 0], [R, 0], [R, h * 0.08], [R * 0.7, h * 0.18], [R * 0.3, h * 0.24], [0.0001, h * 0.26]]), body, 0, yh, 0, 'cutter'); b.add(cyl(0.004, 0.004, 0.004, 16), mat('chrome'), 0, yh + h * 0.27, 0, 'bearing'); }
    else if (n.includes('cove')) b.add(lathe([[0.0001, 0], [R * 0.4, 0], [R * 0.9, h * 0.06], [R, h * 0.16], [R, h * 0.22], [0.0001, h * 0.22]]), body, 0, yh, 0, 'cutter');
    else b.add(lathe([[0.0001, 0], [R * 0.3, 0], [R * 0.7, h * 0.07], [R, h * 0.16], [R, h * 0.24], [R * 0.2, h * 0.24]]), body, 0, yh, 0, 'cutter');
    for (const s of [-1, 1]) b.add(box(0.0015, h * 0.15, R * 0.5), bit, s * R * 0.92, yh + h * 0.12, 0, 'carbide_tip');
    return b.group;
}

function pcb_tool(source: ModelSource, dims: Dims): THREE.Group {
    const n = source.name.toLowerCase();
    if (n.includes('isolation')) return vbit({ ...source, name: '30 degree V-bit' }, dims);
    const b = new Builder();
    const { h } = dims;
    const y0 = -h / 2;
    const D = n.includes('drill') ? 0.0008 : 0.001;
    b.add(lathe([[0.0001, 0], [0.0015, 0], [0.0015875, 0.0005], [0.0015875, h * 0.55], [D / 2, h * 0.6]]), mat('steel', 0.2), 0, y0, 0, 'shank');
    b.add(cyl(D / 2, D / 2, h * 0.3, 12), mat(n.includes('diamond') ? 'chrome' : 'carbide', 0.2), 0, y0 + h * 0.75, 0, 'bit');
    return b.group;
}

function knife(source: ModelSource, { h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    b.add(cyl(0.0095, 0.0095, h * 0.5, 28), mat('black_oxide', 0.35, 0.8), 0, y0 + h * 0.25, 0, 'holder');
    for (let i = 0; i < 5; i++) b.add(new THREE.TorusGeometry(0.0096, 0.0005, 6, 24), mat('chrome'), 0, y0 + h * (0.08 + i * 0.07), 0, 'knurl').rotation.x = PI / 2;
    b.add(cyl(0.006, 0.0095, h * 0.12, 24), mat('black_oxide', 0.35, 0.8), 0, y0 + h * 0.56, 0, 'nose');
    if (n.includes('diamond')) {
        b.add(cyl(0.0015, 0.0015, h * 0.2, 12), mat('steel', 0.2), 0, y0 + h * 0.72, 0, 'stylus');
        b.add(cyl(0.0006, 0.0015, 0.0025, 12), mat('chrome', 0.02), 0, y0 + h * 0.84, 0, 'diamond');
    } else if (n.includes('crease')) {
        const wheel = b.pivot('creasing_wheel', 0, y0 + h * 0.7, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.6 });
        b.add(cyl(0.006, 0.006, 0.0014, 28), mat('steel', 0.25), 0, 0, 0, 'wheel', wheel).rotation.z = PI / 2;
        b.add(box(0.0016, 0.012, 0.004), mat('steel'), 0.003, 0, 0, 'fork', wheel.parent!);
        b.add(box(0.0016, 0.012, 0.004), mat('steel'), -0.003, 0, 0, 'fork', wheel.parent!);
    } else {
        const swivel = b.pivot('blade_swivel', 0, y0 + h * 0.62, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.5 });
        b.add(cyl(0.0035, 0.0035, h * 0.12, 16), mat('steel', 0.25), 0, h * 0.06, 0, 'pin', swivel);
        const blade = new THREE.Shape([new THREE.Vector2(0, 0), new THREE.Vector2(0.0095, -0.0006), new THREE.Vector2(0.0092, 0.0016), new THREE.Vector2(0.0, 0.0026)]);
        const geo = new THREE.ExtrudeGeometry(blade, { depth: 0.0004, bevelEnabled: false });
        geo.rotateX(-PI / 2);
        b.add(geo, mat('chrome', 0.15), 0.0012, h * 0.1, -0.001, 'blade', swivel);
    }
    return b.group;
}

function abrasive(source: ModelSource, { h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    b.add(lathe([[0.0001, 0], [0.003, 0], [0.003, h * 0.5]]), mat('steel', 0.2), 0, y0, 0, 'shank');
    const yh = y0 + h * 0.5;
    if (n.includes('brush')) {
        b.add(cyl(0.005, 0.005, 0.01, 16), mat('steel'), 0, yh + 0.005, 0, 'ferrule');
        for (let i = 0; i < 70; i++) { const a = i * 2.4; const r = 0.0042 * Math.sqrt(i / 70); const t = b.add(cyl(0.0001, 0.0001, h * 0.28, 4), mat('brass', 0.4, 0.8), Math.cos(a) * r, yh + 0.01 + h * 0.14, Math.sin(a) * r, 'bristle'); t.rotation.set(Math.sin(a) * 0.12, 0, -Math.cos(a) * 0.12); }
    } else if (n.includes('drum')) {
        b.add(cyl(0.0075, 0.0075, h * 0.26, 32), mat('#b89862', 0.95), 0, yh + h * 0.13, 0, 'sleeve');
        b.add(cyl(0.0022, 0.0022, h * 0.3, 12), mat('steel'), 0, yh + h * 0.15, 0, 'mandrel');
        b.add(cyl(0.0045, 0.0045, 0.002, 16), mat('chrome'), 0, yh + h * 0.27, 0, 'nut');
    } else {
        b.add(new THREE.SphereGeometry(0.005, 20, 14), mat('#6d7a82', 0.9, 0.3), 0, yh + 0.006, 0, 'grit_head');
        b.add(cyl(0.0035, 0.0035, 0.008, 16), mat('#6d7a82', 0.9, 0.3), 0, yh + 0.002, 0, 'grit_neck');
    }
    return b.group;
}

/** A hinged case of tools standing in foam: end mill, engraving or drill sets. */
function bit_set(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const base_h = h * 0.55;
    b.add(rbox(w, base_h, d, 0.004), mat('#2a2d33', 0.5, 0.2), 0, y0 + base_h / 2, 0, 'case');
    b.add(box(w * 0.94, 0.002, d * 0.9), mat('foam'), 0, y0 + base_h + 0.0005, 0, 'foam');
    const count = n.includes('10') ? 10 : 6;
    const cols = n.includes('10') ? 5 : 3;
    const rows = Math.ceil(count / cols);
    for (let i = 0; i < count; i++) {
        const c = i % cols, r = Math.floor(i / cols);
        const x = (c + 0.5) * (w * 0.9 / cols) - w * 0.45, z = (r + 0.5) * (d * 0.8 / rows) - d * 0.4;
        const L = Math.min(d * 0.7 / rows, 0.05);
        const t = n.includes('drill')
            ? drill({ ...source, name: `Twist drill ${2 + i} mm` }, { w: 0.01, h: L, d: 0.01 })
            : n.includes('engraving') ? vbit({ ...source, name: `${15 + i * 15} degree V-bit` }, { w: 0.01, h: L, d: 0.01 })
            : endmill({ ...source, name: `${[1, 2, 3, 4, 6, 8][i % 6]} mm flat end mill` }, { w: 0.01, h: L, d: 0.01 });
        t.position.set(x, y0 + base_h + 0.001 + L / 2, z);
        t.rotation.z = PI / 2;
        t.position.y = y0 + base_h + 0.003;
        t.position.z = z;
        t.position.x = x;
        b.group.add(t);
    }
    const lid = b.pivot('lid', 0, y0 + base_h, -d / 2, { kind: 'hinge', axis: 'x', open_rad: -1.9, closed_rad: 0 });
    lid.rotation.x = -1.9;
    b.add(rbox(w, 0.01, d, 0.004), mat('#2a2d33', 0.5, 0.2), 0, 0.005, d / 2, 'lid_shell', lid);
    b.add(rbox(0.012, 0.004, 0.018, 0.001), mat('chrome'), 0, 0.002, d + 0.0, 'latch', lid);
    return b.group;
}

function collet(source: ModelSource, { h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const er = parseInt(/er(\d+)/i.exec(source.name)?.[1] ?? '16', 10);
    const R = (er * 1.0 + 1) / 2 * MM * 0.95;
    const Rs = Math.min(R, h * 0.5);
    const bore = Math.min(mm_of(source.name, 6) * MM / 2, Rs * 0.8);
    void n;
    b.add(lathe([[bore, 0], [Rs * 0.8, 0], [Rs * 0.9, h * 0.1], [Rs, h * 0.35], [Rs, h * 0.7], [Rs * 0.82, h * 0.78], [Rs * 0.82, h * 0.9], [Rs * 0.9, h], [bore, h]], 48), mat('steel', 0.25, 0.9), 0, y0, 0, 'collet');
    b.add(cyl(Rs * 1.001, Rs * 1.001, h * 0.05, 48), mat('abs_black'), 0, y0 + h * 0.84, 0, 'groove');
    for (let i = 0; i < 8; i++) { const a = (i / 8) * PI * 2; b.add(box(0.0006, h * 0.9, Rs * 0.9), mat('abs_black'), Math.cos(a) * Rs * 0.5, y0 + h * (i % 2 === 0 ? 0.55 : 0.45), Math.sin(a) * Rs * 0.5, 'slot').rotation.y = -a; }
    return b.group;
}

function collet_nut(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('wrench')) {
        for (const s of [-1, 1]) {
            const wr = b.add(cyl(0.004, 0.004, d * 0.9, 10), mat('steel', 0.3, 0.9), s * w * 0.15, y0 + 0.004, 0, 'handle');
            wr.rotation.x = PI / 2;
            b.add(lathe([[0.0073, 0], [0.0095, 0], [0.0095, 0.006], [0.0073, 0.006]], 6), mat('steel', 0.3, 0.9), s * w * 0.15, y0 + 0.001, d * 0.45, 'jaw');
        }
        return b.group;
    }
    if (n.includes('rack')) {
        b.add(rbox(w, h * 0.5, d, 0.004), mat('wood'), 0, y0 + h * 0.25, 0, 'rack');
        for (let i = 0; i < 5; i++) b.add(cyl(0.0065, 0.0065, h * 0.45, 20), mat('steel', 0.25, 0.9), -w * 0.35 + i * w * 0.175, y0 + h * 0.6, 0, 'collet');
        return b.group;
    }
    const R = Math.min(w, d) * 0.48;
    b.add(lathe([[R * 0.6, 0], [R, 0], [R, h * 0.7], [R * 0.9, h * 0.9], [R * 0.7, h], [R * 0.55, h * 0.6], [R * 0.6, h * 0.3]], 6), mat('steel', 0.3, 0.9), 0, y0, 0, 'nut');
    b.add(lathe([[R * 0.62, 0], [R * 1.0, 0.0]], 6), mat('black_oxide'), 0, y0, 0, 'bottom');
    for (let i = 0; i < 12; i++) b.add(cyl(R * 0.04, R * 0.04, h * 0.7, 6), mat('abs_black'), Math.cos((i / 12) * PI * 2) * R * 1.0, y0 + h * 0.35, Math.sin((i / 12) * PI * 2) * R * 1.0, 'knurl');
    return b.group;
}

function collet_set(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    b.add(rbox(w, h * 0.6, d, 0.004), mat('wood'), 0, y0 + h * 0.3, 0, 'block');
    const n = 8;
    const er = parseInt(/er(\d+)/i.exec(source.name)?.[1] ?? '16', 10);
    for (let i = 0; i < n; i++) {
        const x = -w * 0.4 + i * (w * 0.8 / (n - 1));
        for (const z of [-1, 1]) {
            if (z === 1 && i > 3) continue;
            b.add(cyl(er * 0.00055, er * 0.00055, h * 0.55, 24), mat('steel', 0.25, 0.9), x, y0 + h * 0.62, z * d * 0.22, 'collet');
            b.add(cyl(er * 0.0003, er * 0.0003, 0.001, 16), mat('abs_black'), x, y0 + h * 0.9, z * d * 0.22, 'bore');
        }
    }
    return b.group;
}

/** BT30 / ISO30 style holders: the 7:24 taper, a flange with V-groove and drive slots, a collet nut, a pull stud. */
function tool_holder(source: ModelSource, { w, h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const iso = /iso(\d+)/.exec(n);
    const size = iso !== null ? parseInt(iso[1]!, 10) : 30;
    const taper_r = Math.min(size * 0.0003 + 0.002, w * 0.38);
    if (n.includes('stand')) {
        b.add(rbox(w, h * 0.1, w, 0.004), mat('black_oxide', 0.4, 0.6), 0, y0 + h * 0.05, 0, 'base');
        b.add(cyl(0.006, 0.006, h * 0.55, 16), mat('steel'), 0, y0 + h * 0.37, 0, 'post');
        b.add(lathe([[0.012, 0], [0.026, 0], [0.026, h * 0.08], [0.012, h * 0.22]], 24), mat('black_oxide', 0.4, 0.6), 0, y0 + h * 0.65, 0, 'cradle');
        return b.group;
    }
    if (n.includes('pull stud')) {
        b.add(lathe([[0.0001, 0], [0.005, 0], [0.005, h * 0.12], [0.0035, h * 0.16], [0.0035, h * 0.35], [0.007, h * 0.4], [0.0075, h * 0.55], [0.0055, h * 0.65], [0.0055, h * 0.7]]), mat('black_oxide', 0.35, 0.8), 0, y0 + h * 0.15, 0, 'stud');
        return b.group;
    }
    const nut_h = h * 0.22;
    const fl_y = y0 + h * 0.46;
    const taper = lathe([[0.0001, 0], [taper_r * 0.62, 0], [taper_r, h * 0.3]], 40);
    b.add(taper, mat('black_oxide', 0.3, 0.85), 0, fl_y, 0, 'taper');
    b.add(cyl(0.0042, 0.0042, h * 0.12, 12), mat('steel'), 0, fl_y - h * 0.05, 0, 'pull_stud');
    b.add(new THREE.SphereGeometry(0.006, 12, 8), mat('steel'), 0, fl_y - h * 0.11, 0, 'stud_head');
    const fl_r = taper_r * 1.4;
    b.add(lathe([[0.0001, 0], [fl_r, 0], [fl_r, h * 0.05], [fl_r * 0.88, h * 0.07], [fl_r, h * 0.09], [fl_r, h * 0.12]], 40), mat('black_oxide', 0.3, 0.85), 0, fl_y + h * 0.3, 0, 'flange');
    for (const s of [-1, 1]) b.add(box(fl_r * 0.5, h * 0.06, 0.007), mat('#101214', 0.4), 0, fl_y + h * 0.35, s * fl_r * 1.02, 'drive_slot');
    b.add(lathe([[0.0001, 0], [fl_r * 0.7, 0], [fl_r * 0.7, h * 0.18], [fl_r * 0.55, h * 0.24]], 40), mat('black_oxide', 0.3, 0.85), 0, fl_y + h * 0.42, 0, 'body');
    b.add(lathe([[fl_r * 0.4, 0], [fl_r * 0.8, 0], [fl_r * 0.8, nut_h * 0.8], [fl_r * 0.5, nut_h]], 6), mat('steel', 0.3, 0.9), 0, y0 + h - nut_h, 0, 'nut');
    return b.group;
}

function chuck(source: ModelSource, { w, h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const R = Math.min(w, h) * 0.42;
    if (n.includes('drill chuck')) {
        b.add(lathe([[0.0001, 0], [R * 0.4, 0], [R * 0.5, h * 0.3]], 32), mat('steel', 0.3, 0.9), 0, y0, 0, 'arbor');
        const sleeve = b.pivot('sleeve', 0, y0 + h * 0.28, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.4 });
        b.add(lathe([[0.0001, 0], [R, 0], [R, h * 0.28], [R * 0.7, h * 0.34], [R * 0.4, h * 0.38]], 40), mat('abs_black', 0.4), 0, 0, 0, 'sleeve_body', sleeve);
        for (let i = 0; i < 24; i++) b.add(box(0.0012, h * 0.22, 0.002), mat('steel'), Math.cos((i / 24) * PI * 2) * R, h * 0.14, Math.sin((i / 24) * PI * 2) * R, 'grip', sleeve);
        b.add(cyl(R * 0.1, R * 0.1, h * 0.12, 8), mat('steel'), 0, h * 0.42, 0, 'jaw', sleeve);
        return b.group;
    }
    if (n.includes('extension')) {
        b.add(cyl(R * 0.6, R * 0.6, h, 32), mat('steel', 0.25, 0.9), 0, y0 + h / 2, 0, 'rod');
        b.add(cyl(R * 0.85, R * 0.85, h * 0.16, 32), mat('black_oxide', 0.4, 0.7), 0, y0 + h * 0.08, 0, 'collar');
        b.add(cyl(R * 0.85, R * 0.85, h * 0.16, 6), mat('steel', 0.3, 0.9), 0, y0 + h * 0.92, 0, 'nut');
        return b.group;
    }
    const steel = mat('steel', 0.3, 0.9);
    const dark = mat('black_oxide', 0.4, 0.7);
    // shank, knurled body, bore
    b.add(cyl(R * 0.55, R * 0.55, h * 0.3, 28), steel, 0, y0 + h * 0.15, 0, 'shank');
    b.add(lathe([[0.0001, 0], [R, 0], [R, h * 0.5], [R * 0.9, h * 0.54], [R * 0.9, h * 0.58]], 36), dark, 0, y0 + h * 0.3, 0, 'body');
    for (let i = 0; i < 36; i++) { const a = (i / 36) * PI * 2; b.add(box(0.0012, h * 0.36, 0.0022), steel, Math.cos(a) * R, y0 + h * 0.52, Math.sin(a) * R, 'knurl').rotation.y = -a; }
    b.add(cyl(R * 0.98, R * 0.98, h * 0.03, 36), steel, 0, y0 + h * 0.34, 0, 'collar_ring');
    b.add(cyl(R * 0.5, R * 0.5, 0.0015, 24), mat('#0c0d0f', 0.8), 0, y0 + h * 0.885, 0, 'bore');
    if (n.includes('tap')) { b.add(box(R * 0.55, 0.003, R * 0.55), steel, 0, y0 + h * 0.89, 0, 'square_drive'); for (const s_ of [-1, 1]) b.add(cyl(R * 0.12, R * 0.12, h * 0.22, 10), steel, s_ * R * 0.78, y0 + h * 0.62, 0, 'spring_pin'); }
    if (n.includes('shell')) { b.add(cyl(R * 1.45, R * 1.45, h * 0.1, 40), steel, 0, y0 + h * 0.86, 0, 'face_flange'); for (const s_ of [-1, 1]) b.add(box(R * 0.35, h * 0.04, R * 0.5), dark, s_ * R * 1.2, y0 + h * 0.915, 0, 'drive_key'); b.add(cyl(R * 0.35, R * 0.35, h * 0.1, 16), steel, 0, y0 + h * 0.96, 0, 'pilot'); }
    if (n.includes('side-lock')) {
        const screw = b.add(cyl(0.004, 0.004, 0.01, 10), mat('chrome'), R * 1.0, y0 + h * 0.78, 0, 'set_screw');
        screw.rotation.z = PI / 2;
        works(screw, { kind: 'spin', axis: 'x', per_click_rad: 0.8 });
    }
    if (n.includes('tap')) b.add(cyl(R * 1.01, R * 1.01, h * 0.1, 8), mat('steel', 0.3, 0.9), 0, y0 + h * 0.8, 0, 'collar');

    return b.group;
}

function tool_marks(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    if (source.name.toLowerCase().includes('ring')) {
        b.add(lathe([[0.006, 0], [0.012, 0], [0.012, h * 0.9], [0.006, h * 0.9]], 32), mat('black_oxide', 0.4, 0.7), 0, y0, 0, 'ring');
        const screw = b.add(cyl(0.0025, 0.0025, 0.008, 10), mat('chrome'), 0.014, y0 + h * 0.45, 0, 'set_screw');
        screw.rotation.z = PI / 2;
        works(screw, { kind: 'spin', axis: 'x', per_click_rad: 0.8 });
    } else {
        for (let i = 0; i < 4; i++) b.add(box(w * 0.8, 0.0006, d * 0.18), mat(['#e0b030', '#c8201a', '#2a6ac8', '#3a9a4a'][i]!, 0.7), 0, y0 + 0.0004 + i * 0.0003, -d * 0.35 + i * d * 0.22, 'label');
    }
    return b.group;
}

function tool_storage(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('presetter')) {
        b.add(rbox(w, h * 0.1, d, 0.004), mat('black_oxide', 0.4, 0.6), 0, y0 + h * 0.05, 0, 'base');
        b.add(cyl(0.016, 0.016, h * 0.35, 24), mat('steel', 0.3, 0.9), 0, y0 + h * 0.275, 0, 'spindle_seat');
        b.add(cyl(0.011, 0.011, h * 0.25, 24), mat('chrome'), 0, y0 + h * 0.55, 0, 'tool_stub');
        b.add(rbox(0.012, h * 0.7, 0.012, 0.002), mat('aluminium'), -w * 0.35, y0 + h * 0.45, 0, 'column');
        const gauge = b.pivot('gauge', -w * 0.35, y0 + h * 0.75, 0, { kind: 'slide', axis: 'y', travel: -h * 0.4 });
        b.add(rbox(w * 0.5, 0.01, 0.016, 0.002), mat('#2a6ac8'), w * 0.22, 0, 0, 'arm', gauge);
        b.add(cyl(0.006, 0.006, 0.012, 16), mat('abs_black'), w * 0.4, -0.01, 0, 'probe_tip', gauge);
        b.add(rbox(0.03, 0.02, 0.003, 0.001), mat('screen'), -w * 0.1, y0 + h * 0.05, d * 0.5, 'readout');
    } else if (n.includes('foam')) {
        b.add(rbox(w, h * 0.5, d, 0.002), mat('foam'), 0, y0 + h * 0.25, 0, 'foam');
        for (let i = 0; i < 6; i++) b.add(cyl(0.0045 + (i % 3) * 0.002, 0.0045 + (i % 3) * 0.002, h * 0.52, 16), mat('#1a1c20'), -w * 0.35 + (i % 3) * w * 0.35, y0 + h * 0.26, i < 3 ? -d * 0.22 : d * 0.22, 'cavity');
    } else {
        b.add(rbox(w, h * 0.6, d, 0.004), mat('wood'), 0, y0 + h * 0.3, 0, 'rack');
        for (let i = 0; i < 10; i++) {
            const x = -w * 0.38 + (i % 5) * w * 0.19, z = i < 5 ? -d * 0.2 : d * 0.2;
            b.add(cyl(0.0028, 0.0028, h * 0.45, 12), mat('steel', 0.2), x, y0 + h * 0.6 + (i % 3) * 0.003, z, 'bit');
        }
    }
    return b.group;
}

const has = (...subs: string[]) => (s: ModelSource): boolean => subs.some(p => s.id.startsWith(p));

/** A rotating tool: the player spins it in the fingers (or the spindle), about its own long axis. */
const spun = (build: ModelRule['build']): ModelRule['build'] => (source, dims) => {
    const inner = build(source, dims);
    const wrap = new THREE.Group();
    wrap.name = 'spinning_tool';
    wrap.add(inner);
    works(wrap, { kind: 'spin', axis: 'y', per_click_rad: Math.PI / 2 });
    return wrap;
};

const RULES_PLAIN: ModelRule[] = [
    { name: 'endmill', match: has('endmill_3mm', 'endmill_flat', 'endmill_flutes', 'endmill_special', 'endmill_ball', 'endmill_tapered'), build: endmill, pose: { az: -30, el: 12, zoom: 1.5 } },
    { name: 'vbit', match: has('vbit', 'engraver_cone'), build: vbit, pose: { az: -30, el: 12, zoom: 1.5 } },
    { name: 'facemill', match: has('facemill'), build: facemill, pose: { az: -30, el: 28, zoom: 1.2 } },
    { name: 'drill', match: has('drill_twist', 'drill_special'), build: drill, pose: { az: -30, el: 12, zoom: 1.5 } },
    { name: 'tap_ream', match: has('tap_ream'), build: tap_ream, pose: { az: -30, el: 12, zoom: 1.5 } },
    { name: 'undercut', match: has('cutter_undercut'), build: undercut, pose: { az: -30, el: 12, zoom: 1.5 } },
    { name: 'router_bit', match: has('cutter_router'), build: router_bit, pose: { az: -30, el: 12, zoom: 1.5 } },
    { name: 'pcb_tool', match: has('pcb_tool'), build: pcb_tool, pose: { az: -30, el: 12, zoom: 1.5 } },
    { name: 'knife_tool', match: has('knife_tool'), build: knife, pose: { az: -30, el: 14, zoom: 1.4 } },
    { name: 'abrasive', match: has('abrasive_tool'), build: abrasive, pose: { az: -30, el: 12, zoom: 1.5 } },
    { name: 'bit_set', match: has('bit_set'), build: bit_set, pose: { az: -30, el: 40, zoom: 1.2 } },
    { name: 'collet', match: has('collet_er'), build: collet, pose: { az: -30, el: 30, zoom: 1.4 } },
    { name: 'collet_nut', match: has('collet_nut'), build: collet_nut, pose: { az: -30, el: 30, zoom: 1.2 } },
    { name: 'collet_set', match: has('collet_set'), build: collet_set, pose: { az: -30, el: 40, zoom: 1.2 } },
    { name: 'tool_holder', match: has('tool_holder_taper'), build: tool_holder, pose: { az: -30, el: 16, zoom: 1.2 } },
    { name: 'chuck', match: has('chuck_misc'), build: chuck, pose: { az: -30, el: 18, zoom: 1.2 } },
    { name: 'tool_marks', match: has('tool_marks'), build: tool_marks, pose: { az: -30, el: 36, zoom: 1.8 } },
    { name: 'tool_storage', match: has('tool_storage'), build: tool_storage, pose: { az: -30, el: 30, zoom: 1.2 } },
];

const SPINNING = new Set(['endmill', 'vbit', 'facemill', 'drill', 'tap_ream', 'undercut', 'router_bit', 'pcb_tool', 'abrasive']);
export const CUTTER_RULES: ModelRule[] = RULES_PLAIN.map(rule => (SPINNING.has(rule.name) ? { ...rule, build: spun(rule.build) } : rule));
