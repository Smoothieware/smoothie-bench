// External
import * as THREE from 'three';

// Ours
import { pliers_like } from './pliers';
import { Builder, box, cyl, extrude, lathe, mat, rbox, tube } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const has = (...subs: string[]) => (s: ModelSource): boolean => subs.some(p => s.id.startsWith(p));
type P2 = [number, number];

/** Oval hickory haft through a transverse head, raised about the grip. */
function hammer(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const ball = source.id.includes('ball_peen');
    const wood = source.id.includes('mallet');
    const rubber = source.id.includes('rubber');
    const material = mat(wood ? 'wood' : rubber ? 'rubber' : ball ? 'black_oxide' : 'brass');
    const hand = b.pivot('hammer', -w/2, 0, 0, { kind: 'hinge', axis: 'z', open_rad: 0.42, closed_rad: 0 });
    const haft = lathe([[0,0],[0.014,0],[0.016,0.006],[0.014,w*0.19],[0.011,w*0.62],
        [0.014,w*0.82],[0.012,w*0.9],[0.011,w],[0,w]],32);
    haft.scale(0.74,1,1);
    b.add(haft,mat('#c78b4b',0.61),0,0,0,'haft',hand).rotation.z = -PI/2;
    const x = w - h * 0.52;
    const r = h * 0.49;
    if (wood) {
        b.add(rbox(h,h,d,0.005),material,x,0,0,'beech',hand);
        for (const sign of [-1,1]) b.add(rbox(h*0.98,h*0.98,0.01,0.002),mat('#986136'),x,0,sign*(d/2-0.006),'cheek',hand);
    } else {
        const profile: P2[] = ball ?
            [[0,-d*0.31],[r*0.52,-d*0.31],[r,-d*0.15],[r,d*0.13],[r*0.7,d*0.26],[r*0.92,d*0.37],[r*0.92,d*0.47],[0,d*0.47]] :
            [[0,-d/2],[r*0.93,-d/2],[r,-d*0.46],[r,-d*0.35],[r*0.92,-d*0.31],[r*0.92,d*0.31],[r,d*0.35],[r,d*0.46],[r*0.93,d/2],[0,d/2]];
        b.add(lathe(profile),material,x,0,0,'head',hand).rotation.x = PI/2;
        if (ball) {
            b.add(new THREE.SphereGeometry(r*0.76,32,20),mat('steel'),x,0,-d/2+r*0.76,'peen',hand);
            b.add(cyl(r*0.87,r*0.92,d*0.03),mat('steel'),x,0,d*0.485,'face',hand).rotation.x = PI/2;
        }
    }
    b.add(box(0.001,0.002,0.017),mat('steel'),w,0,0,'wedge',hand);
    b.add(cyl(0.013,0.012,0.018,24),mat('black_oxide'),x-r-0.008,0,0,'ferrule',hand).rotation.z = PI/2;
    if (rubber) for (let i=0;i<14;i++) b.add(cyl(0.015,0.015,0.006,24),mat('rubber'),0.015+i*0.007,0,0,'grip',hand).rotation.z = PI/2;
    return b.group;
}

/** Lay the saw on its side. A single serrated outline spans both blade pins. */
function saw(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const coping = source.id.includes('coping');
    const panel = source.id.includes('hand_saw');
    const steel = mat('steel');
    const start = -w/2 + (coping ? 0.112 : 0.08);
    const end = w/2 - (panel ? 0 : 0.026);
    const line = d * 0.38;
    const width = panel ? d * 0.68 : coping ? 0.003 : 0.012;
    const outline: P2[] = [[start,line-width],[end,line-width*(panel ? 0.45 : 1)],[end,line]];
    const count = Math.floor((end-start)/(panel ? 0.005 : 0.0025));
    const pitch = (end-start)/count;
    for (let i=0;i<count;i++) {
        const x = end - i*pitch;
        outline.push([x-pitch*0.32,line+pitch*0.56],[x-pitch,line]);
    }
    b.add(extrude(outline,0.0012),steel,0,0,0,'blade').rotation.x = PI/2;
    if (!panel) {
        const r = coping ? 0.004 : 0.009;
        const top = -d/2+r;
        const frame: P2[] = [[start-r,line],[start-r,top+0.026],[start+0.019,top],[end-0.025,top],
            [end+r,top+0.03],[end+r,line],[end-r,line],[end-r,top+0.036],[end-0.03,top+2*r],
            [start+0.025,top+2*r],[start+r,top+0.032],[start+r,line]];
        b.add(extrude(frame,0.011,0.001),mat(coping ? 'chrome' : '#233548'),0,0,0,'bow').rotation.x = PI/2;
        b.add(cyl(0.003,0.003,0.026),steel,end+0.012,0,line,'stud').rotation.z = PI/2;
        const wing = b.pivot('tension_wing',end+0.017,0,line,{kind:'spin',axis:'x',per_click_rad:0.4});
        b.add(rbox(0.005,0.006,0.024,0.002),steel,0,0,0,'wing_nut',wing);
    }
    if (coping) {
        b.add(lathe([[0,0],[0.012,0],[0.015,0.012],[0.011,0.082],[0.008,0.092],[0.008,0.112],[0,0.112]]),
            mat('wood'),-w/2,0,line,'handle').rotation.z = -PI/2;
    } else {
        const grip = mat(panel ? '#99532e' : '#de621d');
        const heel = -w/2;
        const contour: P2[] = [[0.008,-0.052],[0.076,-0.054],[0.105,-0.041],[0.105,0.052],[0.028,0.059],[0,0.043],
            [0.023,0.033],[0.077,0.031],[0.077,-0.032],[0.019,-0.032]];
        b.add(extrude(contour,h*0.86,0.003),grip,heel,0,0,'handle').rotation.x = PI/2;
        b.add(rbox(0.021,h,0.096,0.008),grip,heel+0.02,0,0,'grip').rotation.y = -0.15;
        for (const z of [-0.027,0,0.031]) {
            b.add(cyl(0.005,0.005,h*0.93,24),mat('brass'),heel+0.091,0,z,'rivet');
            b.add(box(0.006,0.0004,0.001),mat('black_oxide'),heel+0.091,h*0.465,z,'slot');
        }
    }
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
    if (source.id.includes('hex')) {
        b.add(rbox(w*0.18,h*0.65,d,0.004),mat('#bf3426'),-w*0.25,0,0,'clip');
        for (let i=0;i<8;i++) {
            const z = d*(i-3.5)/8;
            const r = 0.001 + 0.00048*i;
            const length = w*(0.48+i*0.066);
            const key = b.pivot('key_'+i,-w*0.46,0,z,{kind:'slide',axis:'x',travel:-0.035});
            b.add(cyl(r,r,length,6),mat('black_oxide'),length/2,0,0,'hex_shaft',key).rotation.z = PI/2;
            b.add(cyl(r,r,0.018+2*r,6),mat('black_oxide'),0,0.008,0,'return',key);
        }
        return b.group;
    }
    const tips = ['flat','cross','torx','flat','cross'];
    for (const [i,tip] of tips.entries()) {
        const z = (i-2)*d*0.19;
        const length = w*(0.29+0.06*i);
        const drive = b.pivot('driver_'+i,-w*0.49,0,z,{kind:'spin',axis:'x',per_click_rad:PI/12});
        const colour = mat(['#c73528','#3274bd','#3c9964'][i%3]!);
        const grip = lathe([[0,0],[0.009,0],[0.013,0.007],[0.013,0.054],[0.009,0.071],[0.013,0.075],[0.013,0.079],[0,0.079]]);
        b.add(grip,colour,0,0,0,'handle',drive).rotation.z = -PI/2;
        for (let k=0;k<6;k++) {
            const a = k*PI/3;
            b.add(rbox(0.048,0.002,0.007,0.0008),mat('rubber'),0.032,0.0128*Math.cos(a),0.0128*Math.sin(a),'inlay',drive).rotation.x = a;
        }
        b.add(cyl(0.003,0.003,length,16),mat('chrome'),0.079+length/2,0,0,'shaft',drive).rotation.z = PI/2;
        for (let k=0;k<1+i%3;k++) b.add(box(0.008,0.0014,0.006),mat('black_oxide'),0.083+length,0,0,tip,drive).rotation.x = k*PI/(1+i%3);
    }
    return b.group;
}

/** Sheet-cutting tools. A single moving carriage carries both the thumb control and the blade. */
function blade_tool(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const id = source.id;
    const steel = mat('steel');
    const grip = mat(id.includes('box_cutter') ? '#2c75a4' : '#dc8c26');
    if (/scissors|shears|snips/.test(id)) {
        const stout = !id.includes('scissors');
        const reach = id.includes('snips') ? w*0.28 : w*0.48;
        for (const sign of [-1,1]) {
            const arm = b.pivot(sign < 0 ? 'blade_a' : 'blade_b',0,sign*0.001,0,
                {kind:'hinge',axis:'y',open_rad:-sign*0.22,closed_rad:0});
            const shape: P2[] = [[-0.01,0],[0.012,sign*0.001],[reach,0],[reach*0.75,sign*0.005],[0,sign*(stout?0.014:0.009)]];
            b.add(extrude(shape,0.0019,0.0002),steel,0,0,0,'blade',arm).rotation.x = PI/2;
            const z = -sign*d*0.24;
            b.add(tube([[0,0,0],[-w*0.11,0,z*0.48],[-w*0.21,0,z]],0.003),steel,0,0,0,'shank',arm);
            const loop = new THREE.TorusGeometry(d*0.17,h*0.3,10,40);
            loop.scale(w*0.136/(d*0.17),1,1);
            b.add(loop,mat(stout ? '#236656' : '#dc5428'),-w*0.34,0,z,'finger_loop',arm).rotation.x = PI/2;
        }
        b.add(cyl(0.005,0.005,0.007,24),mat('brass'),0,0,0,'pivot');
        b.add(box(0.007,0.0004,0.001),mat('black_oxide'),0,0.0035,0,'slot');
    } else if (id.includes('rotary')) {
        b.add(rbox(w*0.81,h*0.68,d*0.56,0.007),grip,-w*0.09,0,0,'handle');
        const wheel = b.pivot('blade_wheel',w*0.33,h*0.36,0,{kind:'spin',axis:'y',per_click_rad:0.5});
        b.add(cyl(0.0225,0.0225,0.0012,64),steel,0,0,0,'disc',wheel);
        b.add(cyl(0.011,0.011,0.004,24),mat('black_oxide'),0,0.002,0,'hub',wheel);
        b.add(box(0.011,0.001,0.002),steel,0,0.004,0,'slot',wheel);
    } else {
        const fixed = id.includes('scalpel');
        const nose = w*0.27;
        b.add(rbox(w*0.77,h*0.72,d*0.93,h*0.26),fixed ? steel : grip,-w*0.115,0,0,'handle');
        for (let i=0;i<11;i++) b.add(box(0.001,h*0.05,d*0.61),mat('black_oxide'),-w*0.405+i*w*0.025,h*0.36,0,'grip_rib').rotation.y = -0.15;
        const carrier = b.pivot('blade',nose,0,0,fixed ? undefined : {kind:'slide',axis:'x',travel:-w*0.23});
        const edge: P2[] = [[-w*0.08,-d*0.25],[w*0.22,-d*0.25],[w*0.15,d*0.25],[-w*0.08,d*0.25]];
        b.add(extrude(edge,0.0008),steel,0,0,0,'blade_body',carrier).rotation.x = PI/2;
        if (!fixed) {
            b.add(rbox(w*0.36,0.001,d*0.33,0.0004),mat('black_oxide'),0.006,h*0.36,0,'track');
            b.add(rbox(0.018,h*0.2,d*0.42,0.001),mat('abs_grey'),-w*0.12,h*0.46,0,'thumb_button',carrier);
            for (let i=-2;i<=2;i++) b.add(box(0.001,0.001,d*0.4),mat('rubber'),-w*0.12+i*0.003,h*0.56,0,'thumb_rib',carrier);
        }
    }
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
    { name: 'saw', match: (s) => /^hand_tool_(hand_saw|hacksaw|coping_saw)/.test(s.id), build: saw, pose: { az: -24, el: 55, zoom: 1.1 } },
    { name: 'pliers', match: (s) => /^hand_tool_(combination|needle_nose|circlip|locking|cutters|wire_stripper|crimper)/.test(s.id), build: pliers_like, pose: { az: -28, el: 50, zoom: 1.3 } },
    { name: 'wrench', match: (s) => /^hand_tool_(spanner|socket|adjustable|torque)/.test(s.id), build: wrench, pose: { az: -28, el: 40, zoom: 1.2 } },
    { name: 'driver_set', match: (s) => /^hand_tool_(screwdriver|hex_key)/.test(s.id), build: screwdriver_set, pose: { az: -28, el: 45, zoom: 1.3 } },
    { name: 'blade', match: (s) => /^hand_tool_(utility|scalpel|box_cutter|scissors|rotary|shears|tin_snips)/.test(s.id), build: blade_tool, pose: { az: -28, el: 45, zoom: 1.3 } },
    { name: 'striking', match: (s) => /^hand_tool_(pry|punch|chisel|gouge|hand_plane|rasp)/.test(s.id), build: striking, pose: { az: -28, el: 40, zoom: 1.2 } },
    { name: 'ferrule', match: (s) => s.id.startsWith('hand_tool_ferrule'), build: crimp_like, pose: { az: -28, el: 45, zoom: 1.2 } },
];
void has; void tube;
