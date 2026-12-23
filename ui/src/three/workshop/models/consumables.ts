// External
import * as THREE from 'three';

// Ours
import { lathe_accessory } from './lathe_accessories';
import { turning } from './turning';
import { liquid, tape } from './packaging';
import { Builder, box, cyl, extrude, mat } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const re = (r: RegExp) => (s: ModelSource): boolean => r.test(s.id);
type P2 = [number, number];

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

function lathe_bar(source: ModelSource, { w, h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const sides = n.includes('hex') ? 6 : n.includes('square') ? 4 : 40;
    const R = sides === 4 ? w / Math.SQRT2 : w / 2;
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
    { name: 'turning', match: re(/^lathe_tooling_(turning|indexable|hss|left|right|neutral|boring|grooving|parting|threading)/), build: turning, pose: { az: -18, el: 54 } },
    { name: 'lathe_tooling', match: re(/^lathe_tooling_/), build: lathe_accessory, pose: { az: -30, el: 34, zoom: 1.3 } },
    { name: 'lathe_bar', match: re(/^lathe_bar_/), build: lathe_bar, pose: { az: -30, el: 28, zoom: 1.1 } },
];
