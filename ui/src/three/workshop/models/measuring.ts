// External
import * as THREE from 'three';

// Ours
import { legend } from './legend';
import { Builder, box, cyl, extrude, lathe, mat, rbox, tube } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const re = (r: RegExp) => (s: ModelSource): boolean => r.test(s.id);
type P2 = [number, number];

function ticks(b: Builder, x0: number, len: number, y: number, z: number, count: number, tall: number, parent?: THREE.Object3D): void {
    for (let i = 0; i <= count; i++) b.add(box(0.0003, 0.0003, i % 5 === 0 ? tall : tall * 0.5), mat('#15171a'), x0 + (i / count) * len, y, z, 'tick', parent);
}

/** The beam graduation, slider, wheel and reading share one metric travel.
 * A loose caliper indicates its opening, never a simulated stock reading. */
function calipers(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const range = n.includes('200 mm') ? 0.2 : 0.15;
    const steel = mat('steel');
    const ink = mat('#171e24');
    const start = -w / 2 + 0.017;
    const level = -h / 2;
    const beam_z = -0.006;
    b.add(rbox(w - 0.016, 0.0035, 0.016, 0.0004), steel, 0.008, level + 0.003, beam_z, 'beam');
    for (let i = 0; i <= Math.round(range * 1000); i++) {
        const x = start + i / 1000;
        const height = i % 10 === 0 ? 0.005 : i % 5 === 0 ? 0.0035 : 0.002;
        b.add(box(0.00016, 0.0001, height), ink, x, level + 0.0048, beam_z - 0.008 + height / 2, 'graduation');
        if (i % 10 === 0) b.add(legend(String(i)), ink, x, level + 0.0049, beam_z, 'scale').scale.setScalar(0.00055);
    }
    const slider = b.pivot('slider', start, level, beam_z, { kind: 'slide', axis: 'x', travel: range });
    const fixed = b.pivot('fixed', start, level, beam_z);
    for (const sign of [-1, 1]) {
        const jaw = sign > 0 ? slider : fixed;
        const reach = d / 2 - beam_z;
        const edge: P2[] = [[0,0],[0.014,0],[0.014,0.011],[0.005,reach-0.007],[0.002,reach],[0,reach]];
        const face = extrude(edge.map(([x,z]) => [sign*x,z]), 0.005);
        b.add(face, steel, 0, 0.003, 0, sign > 0 ? 'moving_jaw' : 'fixed_jaw', jaw).rotation.x = PI/2;
        const inside = extrude([[0,0],[sign*0.009,0],[0,-d/2-beam_z]], 0.004);
        b.add(inside, steel, 0, 0.003, 0, 'inside_jaw', jaw).rotation.x = PI/2;
    }
    const body = n.includes('vernier') ? steel : mat('#273443');
    b.add(rbox(0.045,0.008,0.022,0.0015), body, 0.0225,0.008,0,'slider_body',slider);
    b.add(cyl(0.003,0.003,0.005,16), steel,0.033,0.007,-0.013,'lock',slider).rotation.x = PI/2;
    if (n.includes('dial')) {
        b.add(cyl(0.014,0.014,0.003,48), mat('chrome'),0.021,0.013,0,'bezel',slider);
        b.add(cyl(0.013,0.013,0.0006,48), mat('paper'),0.021,0.0146,0,'dial',slider);
        for (let i = 0; i < 100; ++i) {
            const a = i * PI / 50;
            b.add(box(0.00016,0.0002,i%10 ? 0.001 : 0.002),ink,0.021+Math.sin(a)*0.0115,0.015,-Math.cos(a)*0.0115,'tick',slider).rotation.y = -a;
        }
        const needle = b.pivot('needle',0.021,0.0153,0,undefined,slider);
        b.add(box(0.0006,0.0003,0.012),mat('#cf3224'),0,0,-0.005,'pointer',needle);
        slider.userData.indicate = (travel: number): void => { needle.rotation.y = -travel * 2000 * PI; };
    } else if (n.includes('vernier')) {
        ticks(b,0,0.019,0.0122,-0.007,20,0.007,slider);
    } else {
        b.add(rbox(0.035,0.0008,0.012,0.0003),mat('#b4c6a9'),0.022,0.0123,-0.002,'lcd',slider);
        const digits = Array.from({ length: 6 }, (_, i) =>
            b.add(legend('0'),ink,0.009+i*0.0045,0.0128,-0.002,'digit',slider));
        for (const [i, colour] of ['#bf3123','#e6b337','#28779f'].entries()) {
            b.add(rbox(0.007,0.001,0.003,0.0004),mat(colour),0.012+i*0.01,0.0124,0.007,'button',slider);
        }
        const indicate = (travel: number): void => {
            const text = (travel * 1000).toFixed(2).padStart(6,'0');
            slider.userData.reading_mm = Number(text);
            digits.forEach((digit,i) => {
                digit.geometry = legend(text[i]!);
                digit.scale.setScalar(0.0011);
            });
        };
        slider.userData.indicate = indicate;
        indicate(0);
    }
    const thumb = b.pivot('thumb_wheel', 0.038,0.007,0.014, { kind: 'spin', axis: 'z', per_click_rad: 0.2,
        drives: [{ node: 'slider', axis: 'x', per_rad: 0.005, min: 0, max: range }] }, slider);
    b.add(cyl(0.005,0.005,0.0065,32), mat('chrome'),0,0,0,'knurl',thumb).rotation.x = PI/2;
    for (let k = 0; k < 24; k++) {
        const a = k * PI / 12;
        b.add(box(0.0004,0.0004,0.0066),ink,Math.cos(a)*0.005,Math.sin(a)*0.005,0,'rib',thumb);
    }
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
        const pitch=n.includes('thread');
        const round=n.includes('radius');
        const gauges = pitch ? [0.5,0.7,0.8,1,1.25,1.5,2] : round ? [2,3,4,5,6,7,8] : [0.05,0.1,0.15,0.2,0.25,0.3,0.4,0.5];
        b.group.scale.setScalar(0.001);
        b.add(cyl(4,4,14,32),mat('chrome'),0,0,0,'rivet');
        b.add(cyl(2,2,14.4,6),mat('black_oxide'),0,0,0,'socket');
        for (const sign of [-1,1]) {
            b.add(rbox(67,1.4,18,0.6),mat('#30425a'),26,sign*5.5,0,'cover');
        }
        for (const [i,value] of gauges.entries()) {
            const leaf=b.pivot('leaf_'+i,0,i-3.5,0,{kind:'hinge',axis:'y',open_rad:(i+1)*0.27,closed_rad:0});
            const shape: [number,number][]=[[-6,-6],[78,-6]];
            if (pitch) {
                for (let x=78;x<103;x+=value) shape.push([x+value/2,-6-value*0.86],[x+value,-6]);
            }
            if (round) {
                shape.push([106,-8],[106,-value]);
                for (let j=1;j<=20;j++) shape.push([106-value*Math.sin(j*PI/20),-value*Math.cos(j*PI/20)]);
                if (value<8) shape.push([106,8]);
            } else shape.push([106,-6],[109,-3],[109,3],[106,6]);
            shape.push([78,6],[-6,6]);
            b.add(extrude(shape,round || pitch ? 0.81 : value),steel,0,0,0,'blade',leaf).rotation.x=-PI/2;
            const size=b.add(legend((round ? 'R' : '')+value),mat('black_oxide'),73,round || pitch ? 0.42 : value/2+0.02,0,'size',leaf);
            size.scale.setScalar(1.05);
        }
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
    if (n.includes('thermometer')) {
        b.group.scale.setScalar(0.001);
        const outline: [number,number][] = [[-44,0],[-15,0],[7,96],[49,100],[54,143],[-40,152],[-56,137],[-51,100],[-30,91]];
        b.add(extrude(outline,38,3),body,0,0,0,'housing');
        b.add(rbox(22,87,40,6),mat('rubber'),-27,45,0,'grip').rotation.z=-0.19;
        b.add(cyl(20,21,24,36),mat('black_oxide'),47,122,0,'sensor').rotation.z=PI/2;
        b.add(cyl(13,13,2,32),mat('screen'),59,122,0,'lens').rotation.z=PI/2;
        b.add(rbox(6,39,42,2),mat('abs_black'),-54,121,0,'bezel');
        b.add(box(1,24,30),mat('#b4c6a9'),-57,124,0,'display');
        const trigger=b.pivot('trigger',3,92,0,{kind:'hinge',axis:'z',open_rad:-0.35,closed_rad:0});
        b.add(rbox(10,30,19,4),mat('#d34a2c'),3,-11,0,'button',trigger);
        const mark=b.add(legend('IR'),mat('abs_black'),1,122,19.2,'mark');
        mark.rotation.x=PI/2;
        mark.scale.setScalar(3);
        return b.group;
    }
    if (n.includes('tachometer')) {
        b.group.scale.setScalar(0.001);
        b.add(rbox(122,29,62,11),mat('#315675'),0,0,0,'housing');
        b.add(rbox(57,4,42,2),mat('abs_black'),21,14,0,'bezel');
        b.add(box(51,1,36),mat('#cad8ba'),21,16,0,'display');
        b.add(legend('RPM'),mat('abs_black'),21,16.7,0,'unit').scale.setScalar(2.4);
        b.add(cyl(10,10,19,32),mat('steel'),64,0,0,'shaft').rotation.z=PI/2;
        const tip=b.pivot('contact_roller',74,0,0,{kind:'spin',axis:'x',per_click_rad:0.43});
        b.add(cyl(13,13,10,32),mat('rubber'),5,0,0,'roller',tip).rotation.z=PI/2;
        b.add(box(9,1,3),mat('paper'),5,13,0,'stripe',tip);
        const key=b.pivot('read',-29,14,0,{kind:'press',axis:'y',depth:2});
        b.add(cyl(10,10,4,28),mat('#e2a72f'),0,2,0,'key',key);
        return b.group;
    }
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
