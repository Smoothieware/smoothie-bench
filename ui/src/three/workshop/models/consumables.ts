// External
import * as THREE from 'three';

// Ours
import { Builder, box, cyl, extrude, lathe, mat, rbox, tube } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const re = (r: RegExp) => (s: ModelSource): boolean => r.test(s.id);
type P2 = [number, number];

const LABELS: Record<string, string> = { acetone: '#d8d8d4', isopropyl: '#2a6ac8', release: '#c8a02a', cutting: '#c8a02a', tapping: '#2c9a52', mist: '#2a6ac8', coolant: '#2c9a52', lubricant: '#e8c02a', way: '#8a5a3a', paint: '#c8201a', primer: '#8a8a88', stain: '#8a5a3a', varnish: '#d8b258' };

function colour_of(name: string, table: Record<string, string>, fallback: string): string {
    const n = name.toLowerCase();
    for (const k of Object.keys(table)) if (n.includes(k)) return table[k];
    return fallback;
}

/** Bottle, tin, tube or spray can; the cap unscrews (spin) on bottles and tins. */
function liquid(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const R = Math.min(w, d) / 2;
    const col = colour_of(n, LABELS, '#2a6ac8');
    if (n.includes('spray') || n.includes('mist')) {
        b.add(lathe([[0.0001, 0], [R * 0.95, 0], [R, h * 0.04], [R, h * 0.78], [R * 0.6, h * 0.9], [R * 0.3, h * 0.92]], 28), mat(col, 0.35, 0.6), 0, y0, 0, 'can');
        const nz = b.pivot('spray_cap', 0, y0 + h * 0.92, 0, { kind: 'press', axis: 'y', depth: 0.004 });
        b.add(cyl(R * 0.3, R * 0.3, h * 0.08, 16), mat('white_plastic'), 0, h * 0.04, 0, 'actuator', nz);
        b.add(cyl(R * 0.04, R * 0.04, R * 0.3, 8), mat('#15171a'), R * 0.2, h * 0.06, 0, 'orifice', nz).rotation.z = PI / 2;
        b.add(box(0.001, h * 0.3, R * 1.4), mat('#f2f2ee', 0.8), R + 0.0003, y0 + h * 0.45, 0, 'label');
        return b.group;
    }
    if (n.includes('glue stick')) {
        b.add(cyl(R * 0.9, R * 0.9, h * 0.8, 22), mat('#2a6ac8', 0.5), 0, y0 + h * 0.4, 0, 'tube');
        const stick = b.pivot('glue', 0, y0 + h * 0.8, 0, { kind: 'slide', axis: 'y', travel: h * 0.12 });
        b.add(cyl(R * 0.75, R * 0.75, h * 0.12, 22), mat('#d8e0f0', 0.4), 0, h * 0.06, 0, 'stick', stick);
        const cap = b.pivot('cap', 0, y0 + h * 0.8, 0, { kind: 'slide', axis: 'y', travel: h * 0.18 });
        b.add(lathe([[R * 0.9, 0], [R * 0.9, h * 0.2], [R * 0.7, h * 0.22], [0.0001, h * 0.22]], 22), mat('#f2f2ee', 0.5), 0, h * 0.002, 0, 'cap_body', cap);
        return b.group;
    }
    if (n.includes('hot-glue') || n.includes('glue sheets') || n.includes('wipes') || n.includes('vinyl')) {
        if (n.includes('hot-glue')) { for (let i = 0; i < 8; i++) b.add(cyl(0.0055, 0.0055, h * 0.9, 12), mat('#f2f2ee', 0.3, 0), (i % 4 - 1.5) * 0.012, y0 + h * 0.45, (Math.floor(i / 4) - 0.5) * 0.012, 'glue_stick'); return b.group; }
        if (n.includes('vinyl')) { const r = b.pivot('roll', 0, y0 + R, 0, { kind: 'spin', axis: 'z', per_click_rad: 0.6 }); b.add(cyl(R * 0.95, R * 0.95, w * 0.9, 32), mat('#e8c02a', 0.3), 0, 0, 0, 'vinyl', r).rotation.z = PI / 2; b.add(cyl(R * 0.3, R * 0.3, w * 0.95, 16), mat('cardboard'), 0, 0, 0, 'core', r).rotation.z = PI / 2; return b.group; }
        b.add(rbox(w * 0.9, h * 0.6, d * 0.9, 0.006), mat(n.includes('wipes') ? '#2a6ac8' : '#f2f2ee', 0.5), 0, y0 + h * 0.3, 0, 'pack');
        const flap = b.pivot('flap', 0, y0 + h * 0.6, -d * 0.2, { kind: 'hinge', axis: 'x', open_rad: -1.0, closed_rad: 0 });
        b.add(rbox(w * 0.6, 0.003, d * 0.4, 0.001), mat('#cfe3ef', 0.3), 0, 0, d * 0.2, 'flap_panel', flap);
        return b.group;
    }
    if (n.includes('epoxy') || n.includes('ca ') || n.includes('activator') || n.includes('pva') || n.includes('polishing')) {
        const small = n.includes('ca ') || n.includes('activator');
        const bh = h * (small ? 0.55 : 0.8);
        b.add(lathe([[0.0001, 0], [R * 0.55, 0], [R * 0.6, 0.003], [R * 0.6, bh], [R * 0.2, bh + h * 0.08], [R * 0.2, bh + h * 0.1]], 22), mat(n.includes('epoxy') ? '#e8e0c0' : n.includes('pva') ? '#f2f2ee' : '#2a6ac8', 0.35), 0, y0, 0, 'bottle');
        const cap = b.pivot('cap', 0, y0 + bh + h * 0.1, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.8 });
        b.add(cyl(R * 0.24, R * 0.24, h * 0.06, 16), mat(n.includes('pva') ? '#e8a02a' : '#c8201a'), 0, h * 0.03, 0, 'cap_body', cap);
        return b.group;
    }
    // generic bottle with screw cap and label
    const sq = n.includes('oil') || n.includes('fluid') || n.includes('concentrate') || n.includes('lubricant');
    const bh = h * 0.78;
    b.add(sq ? rbox(R * 1.6, bh, R * 1.1, 0.008) : lathe([[0.0001, 0], [R * 0.9, 0], [R, 0.004], [R, bh], [R * 0.4, bh + h * 0.1], [R * 0.4, bh + h * 0.12]], 26), mat(sq ? col : '#e8e9ea', 0.35, 0.1), 0, sq ? y0 + bh / 2 : y0, 0, 'bottle');
    if (sq) b.add(cyl(R * 0.35, R * 0.45, h * 0.1, 18), mat(col, 0.35), 0, y0 + bh + h * 0.04, 0, 'shoulder');
    const cap = b.pivot('cap', 0, y0 + bh + (sq ? h * 0.09 : h * 0.12), 0, { kind: 'spin', axis: 'y', per_click_rad: 0.8 });
    b.add(cyl(R * 0.42, R * 0.42, h * 0.07, 18), mat(sq ? '#15171a' : col), 0, h * 0.035, 0, 'cap_body', cap);
    b.add(box(R * 1.2, bh * 0.45, 0.0008), mat('#f2f2ee', 0.85), 0, y0 + bh * 0.5, (sq ? R * 0.55 : R) + 0.0004, 'label');
    b.add(box(R * 0.8, bh * 0.1, 0.001), mat(col, 0.6), 0, y0 + bh * 0.62, (sq ? R * 0.55 : R) + 0.0009, 'label_band');
    return b.group;
}

function tape(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const col = n.includes('painter') ? '#7ab8e0' : n.includes('polyimide') ? '#d8a040' : n.includes('aluminium') ? '#c0c4c8' : n.includes('pei') ? '#d8b258' : n.includes('transfer') ? '#e8e0c0' : '#e8e0c0';
    const R = Math.min(w, d) / 2;
    const roll = b.pivot('roll', 0, 0, 0, { kind: 'spin', axis: 'z', per_click_rad: 0.7 });
    b.add(lathe([[R * 0.45, 0], [R * 0.95, 0], [R * 0.95, h * 0.9], [R * 0.45, h * 0.9]], 44), mat(col, 0.35, n.includes('alum') ? 0.8 : 0.1), 0, 0, -h * 0.45, 'tape_wind', roll).rotation.x = PI / 2;
    b.add(cyl(R * 0.47, R * 0.47, h * 0.92, 26), mat('cardboard'), 0, 0, 0, 'core', roll).rotation.x = PI / 2;
    b.add(box(R * 0.35, 0.0009, h * 0.9), mat(col, 0.35), R * 1.1, -R * 0.95, 0, 'loose_end', roll);
    return b.group;
}

function sandpaper(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('files')) { for (let i = 0; i < 4; i++) { const f = b.pivot(`file_${i}`, -w * 0.4, y0 + 0.004, 0, { kind: 'hinge', axis: 'y', open_rad: (i - 1.5) * 0.17, closed_rad: 0 }); b.add(box(w * 0.55, 0.004, 0.012 + i * 0.002), mat('#6a6a68', 0.5, 0.8), w * 0.35, 0, 0, 'file_body', f); b.add(cyl(0.007, 0.008, w * 0.18, 12), mat('#c8501a'), -w * 0.0, 0, 0, 'file_handle', f).rotation.z = PI / 2; } return b.group; }
    if (n.includes('deburring')) { b.add(cyl(0.008, 0.008, w * 0.35, 14), mat('#2c2e33'), -w * 0.2, y0 + h * 0.4, 0, 'handle').rotation.z = PI / 2; b.add(cyl(0.002, 0.002, w * 0.2, 8), mat('chrome'), w * 0.1, y0 + h * 0.4, 0, 'shaft').rotation.z = PI / 2; b.add(extrude([[0, 0], [0.012, 0], [0.012, 0.002], [0, 0.0035]] as P2[], 0.004, 0.0002), mat('steel'), w * 0.2, y0 + h * 0.4, 0, 'blade'); return b.group; }
    if (n.includes('polishing')) { b.add(cyl(0.03, 0.03, 0.025, 28), mat('#c8201a', 0.3), 0, y0 + 0.0125, 0, 'compound_bar'); b.add(cyl(0.025, 0.025, 0.004, 24), mat('#e8e0c0', 0.5), 0, y0 + 0.027, 0, 'label_top'); return b.group; }
    const grit = parseInt(/(\d+)\s*grit/.exec(n)?.[1] ?? '240');
    const t = grit < 120 ? '#a8683a' : grit < 400 ? '#8a6a52' : grit < 1000 ? '#4a4a48' : '#2a2a2c';
    for (let i = 0; i < 4; i++) b.add(box(w * 0.9, 0.0004, d * 0.9), mat(i === 3 ? t : '#c8b898', 0.95), (i - 1.5) * 0.002, y0 + 0.0004 + i * 0.0006, (i - 1.5) * 0.002, i === 3 ? 'abrasive_face' : 'sheet');
    return b.group;
}

function lathe_tooling(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    const insertCol = mat('#c8a02a', 0.2, 0.8);
    const shank = (len = w * 0.8) => b.add(rbox(len, h * 0.85, d * 0.85, 0.001), steel, -w * 0.05, y0 + h * 0.43, 0, 'shank');
    if (n.includes('insert')) { const pts: P2[] = n.includes('ccmt') ? [[0, 0.007], [0.0065, 0], [0, -0.007], [-0.0065, 0]] : n.includes('dcmt') ? [[0, 0.0075], [0.0045, 0], [0, -0.0075], [-0.0045, 0]] : [[0, 0.007], [0.005, -0.001], [0, -0.005], [-0.005, -0.001]]; b.add(extrude(pts, 0.004, 0.0004).rotateX(-PI / 2), insertCol, 0, y0, 0, 'insert').position.y = y0; b.add(cyl(0.0018, 0.0018, 0.0042, 12), mat('#15171a'), 0, y0 + 0.002, 0, 'screw_hole'); return b.group; }
    if (n.includes('turning tool holder') || n.includes('left-hand') || n.includes('right-hand') || n.includes('neutral') || n.includes('hss')) { shank(); const hss = n.includes('hss'); if (!hss) b.add(extrude([[0, 0.006], [0.005, 0], [0, -0.006], [-0.005, 0]] as P2[], 0.004, 0.0004).rotateX(-PI / 2), insertCol, w * 0.33, y0 + h * 0.86, 0, 'insert'); else b.add(lathe([[0.0001, 0], [d * 0.4, 0], [d * 0.4, h * 0.2], [0.0001, h * 0.4]], 4), mat('#6a6a68', 0.3, 0.9), w * 0.38, y0 + h * 0.4, 0, 'ground_bit'); if (n.includes('left')) b.group.scale.z = -1; return b.group; }
    if (n.includes('boring')) { b.add(cyl(h * 0.4, h * 0.4, w * 0.5, 20), steel, -w * 0.15, y0 + h * 0.5, 0, 'bar').rotation.z = PI / 2; b.add(cyl(h * 0.15, h * 0.15, w * 0.3, 14), steel, w * 0.2, y0 + h * 0.5, 0, 'neck').rotation.z = PI / 2; b.add(box(0.006, 0.006, 0.006), insertCol, w * 0.35, y0 + h * 0.62, 0, 'insert'); return b.group; }
    if (n.includes('grooving') || n.includes('parting')) { b.add(extrude([[0, 0], [w * 0.8, 0], [w * 0.8, h * 0.6], [w * 0.3, h * 0.55], [0, h * 0.3]] as P2[], 0.0025, 0.0004).rotateX(0), steel, -w * 0.4, y0, -0.0012, 'blade'); b.add(box(0.005, 0.005, 0.003), insertCol, w * 0.37, y0 + h * 0.6, 0, 'insert_tip'); return b.group; }
    if (n.includes('threading')) { b.add(extrude([[0, 0.005], [0.004, -0.0025], [-0.004, -0.0025]] as P2[], 0.003, 0.0003).rotateX(-PI / 2), insertCol, 0, y0, 0, 'threading_insert'); return b.group; }
    if (n.includes('knurling')) { shank(w * 0.55); b.add(box(0.014, h * 0.3, d * 0.5), steel, w * 0.2, y0 + h * 0.5, 0, 'fork'); for (const s of [-1, 1]) { const wl = b.pivot(s < 0 ? 'wheel_a' : 'wheel_b', w * 0.3, y0 + h * 0.4, s * d * 0.18, { kind: 'spin', axis: 'z', per_click_rad: 0.8 }); b.add(cyl(h * 0.28, h * 0.28, 0.006, 24), mat('black_oxide', 0.4, 0.7), 0, 0, 0, 'knurl_wheel', wl).rotation.x = PI / 2; } return b.group; }
    if (n.includes('quick-change')) { b.add(rbox(w * 0.6, h * 0.5, d * 0.9, 0.003), mat('#2c2e33', 0.4, 0.7), 0, y0 + h * 0.25, 0, 'post_body'); b.add(cyl(0.01, 0.01, h * 0.5, 20), steel, 0, y0 + h * 0.7, 0, 'stud'); const lever = b.pivot('clamp_lever', w * 0.25, y0 + h * 0.5, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.8 }); b.add(cyl(0.003, 0.003, 0.04, 8), mat('black_oxide'), 0.02, 0, 0, 'handle', lever).rotation.z = PI / 2; b.add(new THREE.SphereGeometry(0.006, 10, 8), mat('black_oxide'), 0.04, 0, 0, 'knob', lever); return b.group; }
    if (n.includes('height gauge')) { b.add(rbox(w * 0.7, 0.003, d * 0.9, 0.001), steel, 0, y0 + 0.0015, 0, 'blade'); b.add(box(0.001, h * 0.9, d * 0.8), steel, -w * 0.1, y0 + h * 0.45, 0, 'gauge_edge'); return b.group; }
    if (n.includes('centre drill')) { b.add(lathe([[0.0001, 0], [0.0012, 0.003], [0.0012, 0.008], [0.004, 0.0105], [0.004, w * 0.4]], 16), steel, 0, y0, 0, 'body').rotation.z = 0; return b.group; }
    if (n.includes('drill chuck')) { b.add(lathe([[0.0001, 0], [0.004, 0.0], [0.007, 0.035]], 18), steel, -w * 0.3, y0 + h * 0.5, 0, 'taper').rotation.z = -PI / 2; const sl = b.pivot('chuck_sleeve', w * 0.1, y0 + h * 0.5, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.8 }); b.add(cyl(h * 0.38, h * 0.38, w * 0.3, 22), mat('black_oxide', 0.4, 0.7), 0, 0, 0, 'sleeve', sl).rotation.z = PI / 2; return b.group; }
    if (n.includes('die holder')) { b.add(cyl(h * 0.4, h * 0.4, 0.012, 32), steel, 0, y0 + 0.006, 0, 'ring'); for (const s of [-1, 1]) b.add(cyl(0.004, 0.004, w * 0.4, 10), mat('black_oxide'), s * w * 0.25, y0 + 0.006, 0, 'handle').rotation.z = PI / 2; return b.group; }
    if (n.includes('tap guide')) { b.add(cyl(0.012, 0.012, 0.05, 20), mat('black_oxide'), 0, y0 + 0.025, 0, 'body'); b.add(cyl(0.004, 0.004, 0.06, 12), steel, 0, y0 + 0.04, 0, 'tap_rod'); return b.group; }
    if (n.includes('chuck key')) { b.add(cyl(0.004, 0.004, w * 0.4, 10), mat('chrome'), 0, y0 + h * 0.5, w * 0.25, 'tommy').rotation.z = PI / 2; b.add(cyl(0.004, 0.004, w * 0.5, 10), mat('chrome'), 0, y0 + h * 0.5, 0, 'shank').rotation.x = PI / 2; b.add(cyl(0.007, 0.007, 0.012, 12), mat('chrome'), 0, y0 + h * 0.5, -w * 0.26, 'pinion'); return b.group; }
    if (n.includes('jaw set')) { for (let i = 0; i < 3; i++) b.add(extrude([[0, 0], [0.025, 0], [0.025, 0.014], [0.012, 0.014], [0.012, 0.028], [0, 0.028]] as P2[], 0.018, 0.001), mat('black_oxide', 0.4, 0.7), -w * 0.3 + i * 0.03, y0, -0.009, 'jaw'); return b.group; }
    if (n.includes('change gears')) { for (let i = 0; i < 3; i++) { const g = b.pivot(`gear_${i}`, (i - 1) * 0.04, y0 + 0.01, (i % 2) * 0.03 - 0.015, { kind: 'spin', axis: 'y', per_click_rad: i % 2 ? -0.5 : 0.5 }); const R = 0.014 + i * 0.004; b.add(cyl(R, R, 0.01, 30), mat('steel', 0.4, 0.8), 0, 0, 0, 'gear_disc', g); for (let k = 0; k < 18 + i * 4; k++) { const a = (k / (18 + i * 4)) * PI * 2; b.add(box(0.003, 0.01, 0.002), mat('steel', 0.4, 0.8), Math.cos(a) * (R + 0.001), 0, Math.sin(a) * (R + 0.001), 'tooth', g).rotation.y = -a; } } return b.group; }
    if (n.includes('belt')) { const pts = Array.from({ length: 40 }, (_, i) => { const a = (i / 40) * PI * 2; return [Math.cos(a) * 0.045, y0 + 0.006, Math.sin(a) * 0.022] as [number, number, number]; }); b.add(tube([...pts, pts[0]], 0.005, 120), mat('#15171a', 0.8), 0, 0, 0, 'belt'); return b.group; }
    if (n.includes('carriage stop')) { b.add(rbox(w * 0.4, h * 0.5, d * 0.7, 0.003), mat('#2c2e33'), 0, y0 + h * 0.25, 0, 'clamp'); const rod = b.pivot('stop_screw', w * 0.2, y0 + h * 0.5, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.8 }); b.add(cyl(0.004, 0.004, w * 0.3, 10), steel, w * 0.1, 0, 0, 'screw', rod).rotation.z = PI / 2; return b.group; }
    // chip guard
    b.add(extrude([[0, 0], [w * 0.8, 0], [w * 0.8, h * 0.9], [0, h * 0.9]] as P2[], 0.003, 0.001), mat('#cfe3ef', 0.1, 0), -w * 0.4, y0, 0, 'shield');
    const hinge = b.pivot('guard_hinge', -w * 0.4, y0, 0, { kind: 'hinge', axis: 'z', open_rad: 1.0, closed_rad: 0 });
    b.add(box(w * 0.3, 0.003, d * 0.6), mat('#2c2e33'), w * 0.15, 0, 0, 'mount', hinge);
    return b.group;
}

function lathe_bar(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const sides = n.includes('hex') ? 6 : n.includes('square') ? 4 : 40;
    const R = Math.min(w, d) / 2;
    const geo = new THREE.CylinderGeometry(R, R, h, sides);
    if (sides === 4) geo.rotateY(PI / 4);
    b.add(geo, mat('steel', 0.35, 0.85), 0, 0, 0, 'bar');
    b.add(new THREE.CircleGeometry(R * 0.98, sides), mat('#b8bcc0', 0.3, 0.9), 0, h / 2 + 0.0002, 0, 'cut_end').rotation.x = -PI / 2;
    return b.group;
}

export const CONSUMABLE_RULES: ModelRule[] = [
    { name: 'liquid', match: re(/^(adhesive_|solvent_|fluids_|paint_)/), build: liquid, pose: { az: -30, el: 20, zoom: 1.1 } },
    { name: 'tape', match: re(/^tape_/), build: tape, pose: { az: -30, el: 30, zoom: 1.2 } },
    { name: 'finishing', match: re(/^finishing_/), build: sandpaper, pose: { az: -30, el: 42, zoom: 1.2 } },
    { name: 'lathe_tooling', match: re(/^lathe_tooling_/), build: lathe_tooling, pose: { az: -30, el: 34, zoom: 1.3 } },
    { name: 'lathe_bar', match: re(/^lathe_bar_/), build: lathe_bar, pose: { az: -30, el: 28, zoom: 1.1 } },
];
