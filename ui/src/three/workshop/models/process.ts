// External
import * as THREE from 'three';

// Ours
import { legend } from './legend';
import { pen, pen_set, knife_part } from './plotter';
import { Builder, box, cyl, extrude, lathe, mat, rbox, tube } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const re = (r: RegExp) => (s: ModelSource): boolean => r.test(s.id);
type P2 = [number, number];

function laser_module(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const watts = Number(n.match(/(\d+)\s*w/)?.[1] ?? 10);
    if (n.includes('co2')) {
        const r=d*0.48;
        const len=w-1.6*r;
        b.add(cyl(r,r,len,48),mat('glass'),0,0,0,'tube').rotation.z=PI/2;
        b.add(cyl(r*0.46,r*0.46,len,32),mat('#b3d5d9'),0,0,0,'jacket').rotation.z=PI/2;
        for (const side of [-1,1]) {
            b.add(cyl(r*0.83,r*0.83,r*0.82,32),mat(side<0 ? 'brass':'black_oxide'),side*len/2,0,0,'collar').rotation.z=PI/2;
            b.add(cyl(r*0.56,r*0.56,r*0.4,32),mat('aluminium'),side*(len/2+r*0.6),0,0,'terminal').rotation.z=PI/2;
            b.add(cyl(0.006,0.008,r,16),mat('#749796'),side*w*0.4,r,0,'port');
            b.add(cyl(r*1.01,r*1.01,0.018,36),mat('rubber'),side*w*0.28,0,0,'band').rotation.z=PI/2;
        }
        b.add(cyl(r*1.01,r*1.01,r*4,32),mat('paper'),-w*0.15,0,0,'label').rotation.z=PI/2;
        const mark=b.add(legend(watts+'W'),mat('black_oxide'),-w*0.15,0,r*1.02,'power');
        mark.rotation.x=PI/2;
        mark.scale.setScalar(r*0.21);
        return b.group;
    }
    if (n.includes('fibre')) { b.add(rbox(w * 0.6, h * 0.6, d * 0.9, 0.006), mat('#2a6ac8', 0.4), 0, y0 + h * 0.3, 0, 'source'); b.add(tube([[w * 0.3, y0 + h * 0.4, 0], [w * 0.5, y0 + h * 0.5, d * 0.3], [w * 0.3, y0 + h * 0.2, d * 0.6]], 0.003, 40), mat('#e8a02a'), 0, 0, 0, 'fibre'); b.add(cyl(0.008, 0.008, 0.03, 16), mat('black_oxide'), -w * 0.3, y0 + h * 0.62, 0, 'collimator'); return b.group; }
    const fins = 5+Math.round(watts/4);
    const color=watts>=20 ? '#25394d':'#3b454f';
    b.add(rbox(w*0.85,h*0.74,d*0.74,0.003),mat(color,0.43,0.6),0,y0+h*0.59,-d*0.08,'chassis');
    for (let i=0;i<fins;i++) {
        b.add(box(w,h*0.012,d*0.82),mat('aluminium'),0,y0+h*(0.62+i*0.36/fins),-d*0.07,'fin');
    }
    const r=w*0.34;
    const y=y0+h*0.45;
    b.add(rbox(w*0.85,w*0.85,d*0.17,0.004),mat('abs_black'),0,y,d*0.36,'housing');
    const fan=b.pivot('fan',0,y,d*0.45,{kind:'spin',axis:'z',per_click_rad:0.37});
    b.add(cyl(r*0.34,r*0.34,0.003,28),mat('steel'),0,0,0,'hub',fan).rotation.x=PI/2;
    for (let i=0;i<7;i++) {
        const a=i*2*PI/7;
        b.add(rbox(r*0.4,r*0.7,0.0015,0.00055),mat('abs_grey'),Math.sin(a)*r*0.61,Math.cos(a)*r*0.61,0,'blade',fan).rotation.z=-a+0.37;
    }
    for (const x of [-1,1]) for (const sign of [-1,1]) {
        b.add(cyl(0.0018,0.0018,0.002,6),mat('steel'),x*r,y+sign*r,d*0.45,'bolt').rotation.x=PI/2;
    }
    b.add(rbox(w*0.78,0.015,0.002,0.0008),mat('#d1a42b'),0,y0+h*0.82,d*0.35,'plate');
    const mark=b.add(legend(watts+'W'),mat('abs_black'),0,y0+h*0.82,d*0.35+0.0011,'power');
    mark.rotation.x=PI/2;
    mark.scale.setScalar(0.002);
    b.add(cyl(0.011,0.014,h*0.24,32),mat('black_oxide'),0,y0+h*0.12,0,'barrel');
    b.add(cyl(0.0145,0.0145,0.004,32),mat('#d38d2a'),0,y0+0.004,0,'collar');
    return b.group;
}

function laser_optics(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('lens')) { b.add(lathe([[0.0001, 0], [0.018, 0], [0.019, 0.003], [0.018, 0.006], [0.0001, 0.008]].map(([x, y]) => [x, y] as P2), 28), mat('glass', 0.05, 0), 0, y0 + 0.01, 0, 'lens').scale.set(1, 1, 1); const ring = b.add(lathe([[0.018, 0], [0.022, 0], [0.022, 0.01], [0.018, 0.01]], 36), mat('brass', 0.3, 0.9), 0, y0 + 0.008, 0, 'mount'); void ring; return b.group; }
    if (n.includes('mirror')) { const m = b.pivot('mirror', 0, y0 + h * 0.5, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.4 }); b.add(cyl(0.02, 0.02, 0.003, 32), mat('chrome', 0.05, 1), 0, 0, 0, 'mirror_face', m).rotation.x = PI / 2 - 0.7; b.add(lathe([[0.019, 0], [0.024, 0], [0.024, 0.01], [0.019, 0.01]], 36), mat('black_oxide'), 0, -0.01, 0, 'mount', m).rotation.x = PI / 2 - 0.7; return b.group; }
    if (n.includes('cone')) { b.add(lathe([[0.012, 0], [0.012, 0.02], [0.004, 0.06], [0.0015, 0.06], [0.0015, 0.062], [0.005, 0.062], [0.014, 0.02], [0.014, 0]], 28), mat('brass', 0.3, 0.9), 0, y0, 0, 'cone'); return b.group; }
    if (n.includes('ramp')) { b.add(extrude([[0, 0], [w * 0.8, 0], [w * 0.8, h * 0.6], [0, 0.002]] as P2[], d * 0.3, 0.001), mat('#c9a06a', 0.7), -w * 0.4, y0, -d * 0.15, 'ramp'); for (let i = 0; i < 8; i++) b.add(box(0.0004, h * 0.3, d * 0.3), mat('#15171a'), -w * 0.35 + i * w * 0.1, y0 + 0.001 + i * h * 0.05, 0, 'mark'); return b.group; }
    b.add(rbox(w * 0.9, 0.006, d * 0.3, 0.002), mat('#c9a06a', 0.7), 0, y0 + 0.003, 0, 'gauge');
    b.add(cyl(0.002, 0.002, h * 0.8, 8), mat('steel'), -w * 0.3, y0 + h * 0.4, 0, 'post');
    return b.group;
}

function laser_peripheral(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('water bucket')) { b.add(lathe([[0.08, 0], [0.1, 0.22], [0.105, 0.22], [0.085, 0.004]], 36), mat('#2a6ac8', 0.5), 0, y0, 0, 'bucket'); b.add(cyl(0.095, 0.095, 0.002, 36), mat('#7ab8e0', 0.05, 0), 0, y0 + 0.17, 0, 'water'); b.add(tube([[0.05, y0 + 0.2, 0.0], [0.12, y0 + 0.25, 0.02], [0.16, y0 + 0.02, 0.08]], 0.007, 40), mat('#7ab8e0', 0.2), 0, 0, 0, 'hose'); const h2 = b.pivot('bail', 0, y0 + 0.22, 0, { kind: 'hinge', axis: 'x', open_rad: 1.3, closed_rad: 0 }); b.add(new THREE.TorusGeometry(0.1, 0.003, 6, 24, PI), mat('steel'), 0, 0, 0, 'handle', h2); return b.group; }
    if (n.includes('chiller')) { b.add(rbox(w * 0.7, h * 0.7, d * 0.7, 0.008), mat('#e8e9ea', 0.5), 0, y0 + h * 0.35, 0, 'case'); const fan = b.pivot('fan', 0, y0 + h * 0.35, d * 0.355, { kind: 'spin', axis: 'z', per_click_rad: 0.8 }); b.add(cyl(0.08, 0.08, 0.004, 32), mat('#2c2e33'), 0, 0, 0, 'grille', fan).rotation.x = PI / 2; for (let i = 0; i < 5; i++) b.add(box(0.07, 0.02, 0.002), mat('#4a4f56'), 0, 0, 0.004, 'blade', fan).rotation.z = (i / 5) * PI * 2; b.add(box(w * 0.2, 0.001, d * 0.08), mat('#2a3a2a'), -w * 0.2, y0 + h * 0.62, d * 0.355, 'display'); return b.group; }
    if (n.includes('exhaust')) { b.add(cyl(0.11, 0.11, 0.12, 32), mat('#2c2e33', 0.5), 0, y0 + 0.12, 0, 'housing').rotation.x = PI / 2; const fan = b.pivot('impeller', 0, y0 + 0.12, 0.062, { kind: 'spin', axis: 'z', per_click_rad: 0.9 }); for (let i = 0; i < 9; i++) b.add(box(0.1, 0.018, 0.002), mat('#9fa4a9', 0.4, 0.8), 0, 0, 0, 'blade', fan).rotation.z = (i / 9) * PI * 2; b.add(cyl(0.05, 0.05, 0.14, 24), mat('#2c2e33'), 0.12, y0 + 0.18, 0, 'outlet').rotation.z = PI / 2; return b.group; }
    if (n.includes('fume')) { b.add(rbox(w * 0.5, h * 0.7, d * 0.6, 0.008), mat('#d8d8d4', 0.5), 0, y0 + h * 0.35, 0, 'body'); b.add(tube([[w * 0.2, y0 + h * 0.6, d * 0.3], [w * 0.4, y0 + h * 0.5, d * 0.5], [w * 0.45, y0 + h * 0.2, d * 0.55]], 0.03, 40), mat('#4a4f56', 0.7), 0, 0, 0, 'hose'); b.add(box(0.05, 0.001, 0.02), mat('#2a3a2a'), 0, y0 + h * 0.62, d * 0.3, 'display'); return b.group; }
    b.add(rbox(w * 0.45, h * 0.5, d * 0.45, 0.008), mat('#1f56c8', 0.5), 0, y0 + h * 0.25, 0, 'pump_body');
    const piston = b.pivot('piston', 0, y0 + h * 0.5, 0, { kind: 'slide', axis: 'y', travel: 0.01 });
    b.add(cyl(0.01, 0.01, 0.06, 14), mat('chrome'), 0, 0.03, 0, 'rod', piston);
    b.add(tube([[w * 0.2, y0 + h * 0.35, 0], [w * 0.4, y0 + h * 0.4, d * 0.2], [w * 0.5, y0 + 0.02, d * 0.4]], 0.006, 40), mat('#101214', 0.6), 0, 0, 0, 'air_line');
    return b.group;
}

function laser_safety(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('goggles')) { const lens = n.includes('445') ? '#ff9a20' : '#7ab8e0'; for (const s of [-1, 1]) { b.add(rbox(w * 0.3, h * 0.4, 0.008, 0.003), mat(lens, 0.1, 0), s * w * 0.18, y0 + h * 0.5, 0, 'lens').material = mat(lens, 0.1, 0); b.add(box(w * 0.34, h * 0.45, 0.004), mat('#1c1c1e', 0.5), s * w * 0.18, y0 + h * 0.5, -0.004, 'frame'); b.add(box(0.004, h * 0.15, d * 0.5), mat('#1c1c1e'), s * w * 0.42, y0 + h * 0.5, -d * 0.25, 'temple'); } b.add(box(w * 0.08, 0.006, 0.006), mat('#1c1c1e'), 0, y0 + h * 0.6, 0, 'bridge'); return b.group; }
    if (n.includes('enclosure')) { for (const s of [-1, 1]) b.add(box(0.004, h * 0.9, d * 0.8), mat('#ff9a20', 0.1, 0), s * w * 0.45, y0 + h * 0.45, 0, 'side'); b.add(box(w * 0.9, h * 0.9, 0.004), mat('#ff9a20', 0.1, 0), 0, y0 + h * 0.45, -d * 0.4, 'back'); b.add(box(w * 0.9, 0.004, d * 0.8), mat('#ff9a20', 0.1, 0), 0, y0 + h * 0.9, 0, 'top'); const lid = b.pivot('door', -w * 0.45, y0 + h * 0.45, d * 0.4, { kind: 'hinge', axis: 'y', open_rad: -1.5, closed_rad: 0 }); b.add(box(w * 0.9, h * 0.9, 0.004), mat('#ff9a20', 0.1, 0), w * 0.45, 0, 0, 'door_panel', lid); return b.group; }
    if (n.includes('interlock')) { b.add(rbox(0.04, 0.05, 0.02, 0.003), mat('#e8c02a', 0.5), -0.025, y0 + 0.03, 0, 'switch_body'); const tongue = b.pivot('tongue', 0.015, y0 + 0.03, 0, { kind: 'slide', axis: 'x', travel: -0.012 }); b.add(rbox(0.03, 0.03, 0.01, 0.002), mat('#1c1c1e'), 0.015, 0, 0, 'actuator', tongue); return b.group; }
    if (n.includes('key switch')) { b.add(rbox(0.05, 0.05, 0.03, 0.004), mat('#2c2e33', 0.5), 0, y0 + 0.025, 0, 'housing'); const key = b.pivot('key', 0, y0 + 0.05, 0.0, { kind: 'detent', axis: 'y', steps: 2, step_rad: PI / 2 }); b.add(cyl(0.01, 0.01, 0.006, 20), mat('chrome'), 0, 0.003, 0, 'barrel', key); b.add(box(0.018, 0.012, 0.003), mat('brass', 0.3, 0.9), 0, 0.012, 0, 'key', key); return b.group; }
    if (n.includes('extinguisher')) { b.add(lathe([[0.0001, 0], [0.04, 0], [0.045, 0.02], [0.045, 0.25], [0.025, 0.3], [0.02, 0.32], [0.0001, 0.32]], 32), mat('#c8201a', 0.35, 0.3), 0, y0, 0, 'cylinder'); b.add(box(0.012, 0.012, 0.07), mat('black_oxide'), 0.03, y0 + 0.32, 0, 'valve'); const pin = b.pivot('safety_pin', 0.0, y0 + 0.33, 0.02, { kind: 'slide', axis: 'z', travel: 0.03 }); b.add(cyl(0.002, 0.002, 0.04, 8), mat('chrome'), 0, 0, 0, 'pin', pin).rotation.x = PI / 2; b.add(tube([[0.03, y0 + 0.28, 0], [0.06, y0 + 0.2, 0.01], [0.04, y0 + 0.1, 0]], 0.005, 24), mat('#101214'), 0, 0, 0, 'hose'); return b.group; }
    if (n.includes('blanket')) { b.add(rbox(w * 0.6, h * 0.6, d * 0.5, 0.006), mat('#c8201a', 0.5), 0, y0 + h * 0.3, 0, 'pouch'); const pull = b.pivot('pull_tab', 0, y0 + h * 0.3, d * 0.26, { kind: 'slide', axis: 'y', travel: -0.02 }); b.add(box(0.02, 0.04, 0.004), mat('#f2f2ee'), 0, 0, 0, 'tab', pull); return b.group; }
    return b.group;
}

function laser_consumable(source: ModelSource, { w, h }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    if (source.name.toLowerCase().includes('spray')) { b.add(lathe([[0.0001, 0], [0.016, 0], [0.016, 0.1], [0.01, 0.112], [0.0001, 0.112]], 24), mat('#2a6ac8', 0.4, 0.5), 0, y0, 0, 'can'); b.add(cyl(0.007, 0.007, 0.01, 14), mat('#f2f2ee'), 0, y0 + 0.117, 0, 'nozzle'); return b.group; }
    const roll = b.pivot('film_roll', 0, y0 + 0.03, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.6 });
    b.add(lathe([[0.01, 0], [0.03, 0], [0.03, w * 0.6], [0.01, w * 0.6]], 28), mat('#e8d8a0', 0.7), -w * 0.3, 0, 0, 'film', roll).rotation.z = -PI / 2;
    b.add(cyl(0.012, 0.012, w * 0.62, 16), mat('cardboard'), 0, 0, 0, 'core', roll).rotation.z = PI / 2;
    return b.group;
}

function pen_part(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('ink')) { b.add(lathe([[0.0001, 0], [0.016, 0], [0.018, 0.003], [0.018, 0.035], [0.008, 0.042], [0.008, 0.05], [0.0001, 0.05]], 24), mat('#101820', 0.1, 0.1), 0, y0, 0, 'bottle'); b.add(cyl(0.01, 0.01, 0.012, 16), mat('black_oxide'), 0, y0 + 0.056, 0, 'cap'); b.add(box(0.02, 0.02, 0.0005), mat('#f2f2ee'), 0, y0 + 0.02, 0.0182, 'label'); return b.group; }
    if (n.includes('adapter')) { b.add(cyl(0.012, 0.012, h * 0.7, 20), mat('black_oxide', 0.4, 0.7), 0, y0 + h * 0.35, 0, 'sleeve'); const s = b.pivot('set_screw', 0.012, y0 + h * 0.5, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.8 }); b.add(cyl(0.003, 0.003, 0.006, 8), mat('chrome'), 0.003, 0, 0, 'screw', s).rotation.z = PI / 2; return b.group; }
    if (n.includes('holder')) { b.add(rbox(w * 0.8, h * 0.3, d * 0.8, 0.004), mat('#2c2e33'), 0, y0 + h * 0.15, 0, 'base'); const cl = b.pivot('spring_clip', 0, y0 + h * 0.3, 0, { kind: 'slide', axis: 'y', travel: 0.006 }); b.add(cyl(0.011, 0.011, 0.02, 18), mat('chrome'), 0, 0.01, 0, 'clamp_ring', cl); return b.group; }
    if (n.includes('nib')) { for (let i = 0; i < 6; i++) b.add(extrude([[0, 0], [0.014, 0.004], [0.022, 0], [0.014, -0.004]] as P2[], 0.0006, 0.0001).rotateX(PI / 2), mat('brass', 0.3, 0.9), -w * 0.3 + (i % 3) * 0.022, y0 + 0.001, (i < 3 ? -1 : 1) * d * 0.2, 'nib'); return b.group; }
    for (let i = 0; i < 5; i++) b.add(cyl(0.002, 0.002, w * 0.6, 8), mat(['#1f56c8', '#101820', '#c8201a', '#2c9a52', '#101820'][i]), 0, y0 + 0.003, (i - 2) * 0.006, 'refill').rotation.z = PI / 2;
    b.add(box(w * 0.3, 0.004, d * 0.7), mat('#f2f2ee'), 0, y0 + 0.002, 0, 'card');
    return b.group;
}

function cutting_mat(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const grid = source.name.toLowerCase().includes('grid');
    const y0 = -h / 2;
    b.add(rbox(w, h, d, 0.0008), mat('#2a8a5a', 0.7), 0, y0 + h / 2, 0, 'mat');
    const step = 0.025;
    for (let x = -w / 2 + step; x < w / 2; x += step) b.add(box(0.0005, 0.0002, d * 0.94), mat('#cfeadf', 0.8), x, y0 + h + 0.0001, 0, 'grid_line');
    for (let z = -d / 2 + step; z < d / 2; z += step) b.add(box(w * 0.96, 0.0002, 0.0005), mat('#cfeadf', 0.8), 0, y0 + h + 0.0001, z, 'grid_line');
    if (grid) b.add(extrude([[0, 0], [0.12, 0], [0.12, 0.0004], [0, 0.0004]] as P2[], 0.12, 0).rotateX(-PI / 2), mat('#ffffff', 0.9), -w * 0.3, y0 + h + 0.0004, 0, 'ruler_print');
    return b.group;
}

export const PROCESS_RULES: ModelRule[] = [
    { name: 'laser_module', match: re(/^laser_module/), build: laser_module, pose: { az: -30, el: 22 } },
    { name: 'laser_optics', match: re(/^laser_optics/), build: laser_optics, pose: { az: -30, el: 28, zoom: 1.6 } },
    { name: 'laser_peripheral', match: re(/^laser_peripheral/), build: laser_peripheral, pose: { az: -30, el: 24 } },
    { name: 'laser_safety', match: re(/^laser_safety/), build: laser_safety, pose: { az: -30, el: 24, zoom: 1.1 } },
    { name: 'laser_consumable', match: re(/^laser_consumable/), build: laser_consumable, pose: { az: -30, el: 24, zoom: 1.4 } },
    { name: 'pen', match: re(/^pen_(?!set|part)/), build: pen, pose: { az: -22, el: 36, zoom: 1.2 } },
    { name: 'pen_set', match: re(/^pen_set/), build: pen_set, pose: { az: -30, el: 44, zoom: 1.1 } },
    { name: 'pen_part', match: re(/^pen_part/), build: pen_part, pose: { az: -30, el: 36, zoom: 1.5 } },
    { name: 'knife_part', match: re(/^knife_part/), build: knife_part, pose: { az: -30, el: 36, zoom: 1.4 } },
    { name: 'cutting_mat', match: re(/^cutting_mat/), build: cutting_mat, pose: { az: -30, el: 46 } },
];
void cyl;
