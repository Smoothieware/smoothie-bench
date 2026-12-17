// External
import * as THREE from 'three';

// Ours
import { Builder, box, cyl, extrude, helix, lathe, mat, rbox, tube, works } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const re = (r: RegExp) => (s: ModelSource): boolean => r.test(s.id);
type P2 = [number, number];

function hardware(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    const hexnut = (x: number, z: number, r = 0.005) => b.add(lathe([[r * 0.5, 0], [r, 0], [r, r * 0.9], [r * 0.5, r * 0.9]], 6), steel, x, y0, z, 'nut');
    if (source.id.startsWith('spare_hardware_screws_')) {
        b.add(rbox(w,0.004,d,0.001),mat('#2862a3'),0,y0+0.002,0,'tray');
        for (let i=0;i<6;i++) {
            b.add(box(0.002,0.016,d),mat('#2862a3'),w*(i/5-0.5),y0+0.009,0,'divider');
        }
        for (const sign of [-1,1]) b.add(box(w,0.016,0.002),mat('#2862a3'),0,y0+0.009,sign*(d/2-0.001),'edge');
        for (const [col,mm] of [2,3,4,6,8].entries()) {
            const r = mm*0.0005;
            for (const row of [-1,1]) {
                const x = (col-2)*w/5;
                const z = row*0.022;
                const y = y0+0.004+r*1.65;
                const length = 0.015+mm*0.002;
                b.add(cyl(r,r,length,16),steel,x,y,z,'shank').rotation.x = PI/2;
                b.add(helix(r,r*0.13,length,12),mat('chrome'),x,y,z-length/2,'thread').rotation.x = PI/2;
                b.add(cyl(r*1.65,r*1.65,r*1.6,20),steel,x,y,z+length/2+r*0.8,'cap').rotation.x = PI/2;
                b.add(cyl(r*0.85,r*0.85,0.0003,6),mat('abs_black'),x,y,z+length/2+r*1.6,'socket').rotation.x = PI/2;
            }
        }
        return b.group;
    }
    if (n.includes('nuts and washers')) { for (let i = 0; i < 8; i++) hexnut(-0.03 + (i % 4) * 0.018, (Math.floor(i / 4) - 0.5) * 0.02, 0.004 + (i % 3) * 0.001); for (let i = 0; i < 6; i++) b.add(lathe([[0.0025, 0], [0.006, 0], [0.006, 0.001], [0.0025, 0.001]], 22), mat('chrome'), -0.02 + (i % 3) * 0.02, y0 + Math.floor(i / 3) * 0.0012, 0.025, 'washer'); return b.group; }
    if (n.includes('inserts')) { for (let i = 0; i < 10; i++) b.add(lathe([[0.002, 0], [0.003, 0], [0.003, 0.006], [0.002, 0.006]], 12), mat('brass', 0.3, 0.9), -0.03 + (i % 5) * 0.015, y0, (Math.floor(i / 5) - 0.5) * 0.02, 'insert'); return b.group; }
    if (n.includes('bearings')) { for (let i = 0; i < 3; i++) { const br = b.pivot(`bearing_${i}`, -0.028 + i * 0.028, y0 + 0.004, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.9 }); b.add(lathe([[0.004, 0], [0.011, 0], [0.011, 0.007], [0.004, 0.007]], 28), mat('chrome', 0.25, 1), 0, -0.0035, 0, 'outer_race', br); b.add(lathe([[0.004, 0], [0.0075, 0], [0.0075, 0.007], [0.004, 0.007]], 22), mat('#9fa4a9', 0.3, 0.9), 0, -0.0035, 0, 'inner_race', br); for (let k = 0; k < 7; k++) { const a = (k / 7) * PI * 2; b.add(new THREE.SphereGeometry(0.0016, 8, 6), mat('chrome'), Math.cos(a) * 0.0058, 0.0, Math.sin(a) * 0.0058, 'ball', br); } } return b.group; }
    if (n.includes('linear rails')) { b.add(box(w * 0.95, 0.012, 0.015), mat('#9fa4a9', 0.3, 0.9), 0, y0 + 0.006, 0, 'rail'); for (let i = 0; i < 12; i++) b.add(cyl(0.0015, 0.0015, 0.0005, 8), mat('#15171a'), -w * 0.42 + i * w * 0.077, y0 + 0.012, 0, 'bolt_hole'); const blk = b.pivot('carriage', 0, y0 + 0.014, 0, { kind: 'slide', axis: 'x', travel: w * 0.3 }); b.add(rbox(0.04, 0.016, 0.034, 0.002), mat('#2a6ac8', 0.4, 0.6), 0, 0.004, 0, 'block', blk); return b.group; }
    if (n.includes('rods')) {
        for (const z of [-0.012,0,0.012]) b.add(cyl(0.005,0.005,w,32),mat('chrome'),0,0,z,'rod').rotation.z = PI/2;
        return b.group;
    }
    if (n.includes('lead screws') || n.includes('ball screws')) {
        const ball = n.includes('ball');
        const pitch = ball ? 0.005 : 0.002;
        const radius = ball ? 0.008 : 0.004;
        const thread = w-0.04;
        const travel = thread/2-0.035;
        const drive = b.pivot('shaft',0,0,0,{kind:'spin',axis:'x',per_click_rad:PI*0.4,
            drives:[{node:'travelling_nut',axis:'x',per_rad:pitch/(2*PI),min:-travel,max:travel}]});
        b.add(cyl(radius*0.65,radius*0.65,w,28),mat('chrome'),0,0,0,'journal',drive).rotation.z = -PI/2;
        b.add(cyl(radius*0.86,radius*0.86,thread,32),steel,0,0,0,'root',drive).rotation.z = -PI/2;
        b.add(helix(radius*0.9,radius*0.12,thread,thread/pitch),mat('chrome'),-thread/2,0,0,'thread',drive).rotation.z = -PI/2;
        const nut = b.pivot('travelling_nut',0,0,0);
        const r = ball ? 0.014 : 0.007;
        const finish = ball ? mat('steel') : mat('brass');
        b.add(lathe([[radius,0],[r,0],[r,r*3],[radius,r*3],[radius,0]]),finish,-r,0,0,'sleeve',nut).rotation.z = -PI/2;
        b.add(lathe([[radius,0],[r*1.68,0],[r*1.68,r*0.5],[radius,r*0.5],[radius,0]]),finish,-r,0,0,'flange',nut).rotation.z = -PI/2;
        for (let i=0;i<(ball ? 6 : 4);i++) {
            const a = i*PI/(ball ? 3 : 2);
            b.add(cyl(r*0.16,r*0.16,r*0.54,16),mat('black_oxide'),-r*0.75,r*1.33*Math.cos(a),r*1.33*Math.sin(a),'mount',nut).rotation.z = PI/2;
        }
        if (ball) {
            b.add(cyl(r*1.02,r*1.02,0.003,40),mat('#b62e28'),2*r,0,0,'wiper',nut).rotation.z = PI/2;
            b.add(cyl(0.002,0.003,0.009,6),mat('brass'),0.007,r+0.003,0,'grease_port',nut);
        }
        return b.group;
    }
    if (n.includes('couplers')) { const c = b.pivot('coupler', 0, y0 + 0.01, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.8 }); b.add(cyl(0.009, 0.009, 0.03, 20), mat('aluminium', 0.4, 0.9), 0, 0, 0, 'body', c).rotation.z = PI / 2; for (let k = 0; k < 6; k++) b.add(box(0.0015, 0.0006, 0.009), mat('#15171a'), -0.008 + k * 0.0032, 0, 0, 'flex_slot', c); b.add(cyl(0.0015, 0.0015, 0.004, 8), mat('black_oxide'), -0.01, 0.009, 0, 'set_screw', c); return b.group; }
    if (n.includes('pulleys')) { const p = b.pivot('pulley', 0, y0 + 0.007, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.8 }); b.add(cyl(0.009, 0.009, 0.007, 20), mat('aluminium', 0.4, 0.9), 0, 0, 0, 'hub', p); for (let k = 0; k < 20; k++) { const a = (k / 20) * PI * 2; b.add(box(0.0008, 0.007, 0.0009), mat('aluminium', 0.4, 0.9), Math.cos(a) * 0.0096, 0, Math.sin(a) * 0.0096, 'tooth', p).rotation.y = -a; } for (const s of [-1, 1]) b.add(cyl(0.0125, 0.0125, 0.0008, 22), mat('aluminium', 0.4, 0.9), 0, s * 0.0036, 0, 'flange', p); return b.group; }
    if (n.includes('belts')) { const pts = Array.from({ length: 32 }, (_, i) => { const a = (i / 32) * PI * 2; return [Math.cos(a) * w * 0.35, y0 + 0.004, Math.sin(a) * d * 0.35] as [number, number, number]; }); b.add(tube([...pts, pts[0]], 0.003, 100), mat('#15171a', 0.8), 0, 0, 0, 'belt'); for (let i = 0; i < 40; i++) { const a = (i / 40) * PI * 2; b.add(box(0.0012, 0.003, 0.0016), mat('#2a2d33', 0.85), Math.cos(a) * w * 0.342, y0 + 0.004, Math.sin(a) * d * 0.342, 'belt_tooth').rotation.y = -a; } return b.group; }
    if (n.includes('nema')) { const big = n.includes('23'); const S = big ? 0.057 : 0.042; const Lm = big ? 0.056 : 0.04; b.add(rbox(S, Lm, S, 0.002), mat('#15171a', 0.5, 0.5), 0, y0 + Lm / 2, 0, 'stator'); for (const y of [0.1, 0.9]) b.add(rbox(S * 1.02, Lm * 0.1, S * 1.02, 0.001), mat('#9fa4a9', 0.4, 0.8), 0, y0 + Lm * y, 0, 'end_cap'); const sh = b.pivot('shaft', 0, y0 + Lm, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.8 }); b.add(cyl(big ? 0.003 : 0.0025, big ? 0.003 : 0.0025, 0.022, 14), mat('chrome', 0.2, 1), 0, 0.011, 0, 'shaft_rod', sh); b.add(cyl(0.011, 0.011, 0.002, 20), mat('steel'), 0, 0.001, 0, 'pilot', sh); b.add(tube([[S * 0.5, y0 + Lm * 0.3, 0], [S * 0.75, y0 + Lm * 0.3, S * 0.2], [S * 0.9, y0 + 0.003, S * 0.5]], 0.002, 24), mat('#c8201a'), 0, 0, 0, 'cable'); return b.group; }
    if (n.includes('servo')) { b.add(rbox(0.04, 0.02, 0.02, 0.002), mat('#2a2d33', 0.5), 0, y0 + 0.012, 0, 'case'); b.add(box(0.012, 0.003, 0.02), mat('#2a2d33'), -0.026, y0 + 0.016, 0, 'ear'); b.add(box(0.012, 0.003, 0.02), mat('#2a2d33'), 0.026, y0 + 0.016, 0, 'ear'); const horn = b.pivot('horn', 0.008, y0 + 0.022, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.7 }); b.add(cyl(0.005, 0.005, 0.004, 14), mat('white_plastic'), 0, 0.002, 0, 'horn_hub', horn); b.add(box(0.026, 0.002, 0.005), mat('white_plastic'), 0.01, 0.003, 0, 'horn_arm', horn); b.add(tube([[-0.02, y0 + 0.012, 0], [-0.04, y0 + 0.006, 0.01], [-0.05, y0 + 0.002, 0.02]], 0.0015, 20), mat('#e8a02a'), 0, 0, 0, 'lead'); return b.group; }
    if (n.includes('stepper driver')) { b.add(box(0.02, 0.0016, 0.016), mat('#8a2a2a', 0.5), 0, y0 + 0.0008, 0, 'pcb'); b.add(box(0.012, 0.0008, 0.012), mat('chrome'), 0, y0 + 0.0024, 0, 'heatsink_pad'); for (let i = 0; i < 8; i++) b.add(cyl(0.0003, 0.0003, 0.006, 6), mat('#2a2d33'), -0.0075 + i * 0.0021, y0 - 0.002, -0.0075, 'pin'); const pot = b.pivot('trimpot', 0.007, y0 + 0.0016, 0.004, { kind: 'spin', axis: 'y', per_click_rad: 0.5 }); b.add(cyl(0.0022, 0.0022, 0.003, 12), mat('#2a6ac8'), 0, 0.0015, 0, 'pot', pot); return b.group; }
    if (n.includes('power supply')) { b.add(rbox(0.1, 0.03, 0.05, 0.002), mat('#c0c4c8', 0.3, 0.9), 0, y0 + 0.015, 0, 'case'); for (let i = 0; i < 12; i++) b.add(box(0.07, 0.0006, 0.0016), mat('#15171a'), 0, y0 + 0.0302, -0.02 + i * 0.0036, 'vent'); for (let i = 0; i < 6; i++) b.add(box(0.004, 0.008, 0.004), mat('#2a8a4a'), -0.044 + i * 0.0045, y0 + 0.012, 0.0265, 'terminal'); const f = b.pivot('voltage_adjust', 0.04, y0 + 0.031, 0.015, { kind: 'spin', axis: 'y', per_click_rad: 0.5 }); b.add(cyl(0.003, 0.003, 0.002, 10), mat('#c8a02a'), 0, 0.001, 0, 'pot', f); return b.group; }
    if (n.includes('endstop')) { b.add(box(0.04, 0.0016, 0.012), mat('#c8201a', 0.5), 0, y0 + 0.0008, 0, 'pcb'); b.add(rbox(0.02, 0.01, 0.007, 0.001), mat('#2a2d33'), 0.004, y0 + 0.006, 0, 'switch_body'); const lever = b.pivot('lever', -0.006, y0 + 0.008, 0, { kind: 'hinge', axis: 'z', open_rad: 0, closed_rad: -0.35 }); b.add(box(0.026, 0.0012, 0.004), mat('chrome'), -0.013, 0, 0, 'lever_arm', lever); b.add(cyl(0.003, 0.003, 0.003, 10), mat('chrome'), -0.026, 0.001, 0, 'roller', lever).rotation.x = PI / 2; return b.group; }
    if (n.includes('proximity')) { b.add(lathe([[0.0001, 0], [0.006, 0], [0.006, 0.04], [0.0001, 0.04]], 20), mat('chrome', 0.3, 0.9), 0, y0, 0, 'sensor_barrel').rotation.z = 0; b.add(cyl(0.0035, 0.0035, 0.002, 14), mat('#c8201a'), 0, y0 + 0.041, 0, 'sensing_face'); b.add(cyl(0.007, 0.007, 0.006, 6), mat('chrome'), 0, y0 + 0.015, 0, 'nut'); b.add(tube([[0, y0, 0], [0.01, y0 - 0.002, 0.01], [0.04, y0 - 0.004, 0.02]], 0.002, 24), mat('#15171a'), 0, 0, 0, 'cable'); return b.group; }
    if (n.includes('solid-state')) { b.add(rbox(0.058, 0.026, 0.045, 0.002), mat('#2c2e33', 0.4), 0, y0 + 0.013, 0, 'ssr'); b.add(box(0.05, 0.0006, 0.035), mat('#c8201a', 0.4), 0, y0 + 0.0263, 0, 'label'); for (let i = 0; i < 4; i++) b.add(cyl(0.0035, 0.0035, 0.004, 10), mat('chrome'), -0.02 + (i % 2) * 0.04, y0 + 0.028, (Math.floor(i / 2) - 0.5) * 0.03, 'terminal_screw'); return b.group; }
    if (n.includes('relay')) { b.add(rbox(0.036, 0.026, 0.03, 0.002), mat('#2a6ac8', 0.4), 0, y0 + 0.013, 0, 'relay_can'); b.add(box(0.026, 0.0006, 0.02), mat('#f2f2ee', 0.8), 0, y0 + 0.0263, 0, 'label'); for (let i = 0; i < 5; i++) b.add(cyl(0.0008, 0.0008, 0.006, 6), mat('chrome'), -0.012 + i * 0.006, y0 - 0.002, 0.012 * (i % 2 ? -1 : 1), 'pin'); return b.group; }
    if (n.includes('fan')) { b.add(rbox(w * 0.4, 0.01, w * 0.4, 0.003), mat('#15171a', 0.5), 0, y0 + 0.005, 0, 'frame'); const rot = b.pivot('rotor', 0, y0 + 0.006, 0, { kind: 'spin', axis: 'y', per_click_rad: 1.0 }); b.add(cyl(0.007, 0.007, 0.008, 18), mat('#15171a'), 0, 0, 0, 'hub', rot); for (let i = 0; i < 7; i++) { const bl = b.add(box(0.015, 0.0015, 0.007), mat('#2a2d33', 0.5), Math.cos((i / 7) * PI * 2) * 0.011, 0, Math.sin((i / 7) * PI * 2) * 0.011, 'blade', rot); bl.rotation.y = -(i / 7) * PI * 2; bl.rotation.x = 0.4; } return b.group; }
    if (n.includes('wire')) { const sp = b.pivot('spool', 0, y0 + 0.02, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.7 }); b.add(cyl(0.03, 0.03, 0.03, 26), mat('#c8201a', 0.5), 0, 0, 0, 'wire_wind', sp); for (const s of [-1, 1]) b.add(cyl(0.034, 0.034, 0.002, 26), mat('#2c2e33'), 0, s * 0.016, 0, 'flange', sp); b.add(cyl(0.012, 0.012, 0.034, 16), mat('#2c2e33'), 0, 0, 0, 'core', sp); return b.group; }
    if (n.includes('connectors')) { for (let i = 0; i < 5; i++) { b.add(rbox(0.012, 0.008, 0.01, 0.001), mat(['#e8e0c0', '#2a2d33', '#c8201a', '#2a6ac8', '#e8e0c0'][i], 0.5), -0.035 + i * 0.017, y0 + 0.004, -0.015, 'connector_housing'); for (let k = 0; k < 3; k++) b.add(box(0.0016, 0.004, 0.0016), mat('brass', 0.3, 0.9), -0.039 + i * 0.017 + k * 0.004, y0 + 0.01, -0.015, 'contact'); } b.add(rbox(0.07, 0.006, 0.014, 0.001), mat('#2a2d33'), 0, y0 + 0.003, 0.02, 'header_strip'); for (let i = 0; i < 12; i++) b.add(cyl(0.0004, 0.0004, 0.01, 6), mat('brass', 0.3, 0.9), -0.033 + i * 0.006, y0 + 0.008, 0.02, 'header_pin'); return b.group; }
    if (n.includes('cable chain')) { for (let i = 0; i < 14; i++) { const t = i / 13; const a = t * PI; b.add(rbox(0.012, 0.012, 0.016, 0.0015), mat('#2a2d33', 0.5), -w * 0.35 + t * w * 0.7 * 0 + Math.cos(a) * w * 0.3, y0 + 0.006 + Math.sin(a) * 0.014, 0, 'link').rotation.z = a; } return b.group; }
    if (n.includes('t-slot')) { const S = n.includes('8080') ? 0.04 : n.includes('4040') ? 0.032 : 0.02; const Lh = w * 0.8; const prof = (s: number) => { const q = s / 2; return [[-q, -q], [-q * 0.3, -q], [-q * 0.3, -q * 0.7], [-q * 0.6, -q * 0.7], [-q * 0.6, -q * 0.9], [q * 0.6, -q * 0.9], [q * 0.6, -q * 0.7], [q * 0.3, -q * 0.7], [q * 0.3, -q], [q, -q], [q, q], [-q, q]] as P2[]; }; b.add(extrude(prof(S), Lh, 0.0006).rotateY(PI / 2).translate(-Lh / 2, y0 + S / 2, 0), mat('aluminium', 0.4, 0.9), 0, 0, 0, 'profile'); b.add(cyl(S * 0.12, S * 0.12, Lh * 1.001, 10), mat('#15171a'), 0, y0 + S / 2, 0, 'centre_bore').rotation.z = PI / 2; return b.group; }
    if (n.includes('brackets')) { for (let i = 0; i < 4; i++) { b.add(extrude([[0, 0], [0.024, 0], [0.024, 0.003], [0.003, 0.003], [0.003, 0.024], [0, 0.024]] as P2[], 0.012, 0.0004), mat('#c0c4c8', 0.35, 0.9), -0.035 + i * 0.02, y0, (i % 2) * 0.014 - 0.007, 'angle_bracket'); } return b.group; }
    // Smoothieboard V2 spare
    b.add(box(w * 0.9, 0.0016, d * 0.9), mat('#8a1c1c', 0.5), 0, y0 + 0.0008, 0, 'pcb');
    for (let i = 0; i < 5; i++) b.add(box(0.016, 0.008, 0.012), mat('#2a2d33', 0.5), -w * 0.3 + i * w * 0.15, y0 + 0.005, -d * 0.3, 'driver_socket');
    b.add(box(0.03, 0.003, 0.03), mat('#15171a'), w * 0.1, y0 + 0.003, d * 0.1, 'mcu');
    for (let i = 0; i < 4; i++) b.add(box(0.014, 0.01, 0.01), mat('#2a8a4a', 0.5), -w * 0.35 + i * 0.016, y0 + 0.006, d * 0.35, 'terminal_block');
    b.add(box(0.014, 0.01, 0.016), mat('#c0c4c8', 0.3, 0.9), w * 0.42, y0 + 0.006, d * 0.2, 'usb_port');
    return b.group;
}

function lamp(source: ModelSource, { h }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const col = mat('#2a2d33', 0.45, 0.6);
    const H = Math.max(h, 0.3);
    void H;
    if (n.includes('magnifier')) { b.add(cyl(0.05, 0.06, 0.02, 24), col, 0, y0 + 0.01, 0, 'weighted_base'); b.add(cyl(0.006, 0.006, 0.25, 10), mat('chrome'), 0, y0 + 0.14, 0, 'pole'); const arm = b.pivot('arm', 0, y0 + 0.27, 0, { kind: 'hinge', axis: 'z', open_rad: -0.5, closed_rad: 0.2 }); b.add(cyl(0.005, 0.005, 0.17, 10), mat('chrome'), 0.085, 0, 0, 'arm_rod', arm).rotation.z = PI / 2; const head = b.pivot('head', 0.17, 0, 0, { kind: 'hinge', axis: 'z', open_rad: 0.3, closed_rad: -0.3 }); b.add(new THREE.TorusGeometry(0.045, 0.006, 8, 30), col, 0, 0, 0, 'ring', head).rotation.x = PI / 2; b.add(cyl(0.043, 0.043, 0.003, 30), mat('glass', 0.02, 0), 0, 0, 0, 'lens', head); b.add(new THREE.TorusGeometry(0.036, 0.003, 6, 24), mat('#fff6c8', 0.2), 0, -0.004, 0, 'led_ring', head).rotation.x = PI / 2; return b.group; }
    b.add(cyl(0.055, 0.06, 0.016, 28), col, 0, y0 + 0.008, 0, 'base');
    const shoulder = b.pivot('shoulder', 0, y0 + 0.016, 0, { kind: 'hinge', axis: 'z', open_rad: -0.5, closed_rad: 0.15 });
    const goose = n.includes('gooseneck');
    if (goose) { b.add(tube([[0, 0, 0], [0.01, 0.12, 0], [-0.02, 0.2, 0], [0.04, 0.26, 0]], 0.005, 40), mat('#4a4f56', 0.5, 0.6), 0, 0, 0, 'flex_neck', shoulder); const hd = b.pivot('head', 0.04, 0.26, 0, { kind: 'hinge', axis: 'z', open_rad: 0.8, closed_rad: 0 }); b.add(lathe([[0.012, 0], [0.04, -0.05], [0.042, -0.052]], 26), col, 0.0, 0.0, 0, 'shade', hd); b.add(new THREE.SphereGeometry(0.012, 12, 10), mat('#fff6c8', 0.2), 0, -0.02, 0, 'bulb', hd); return b.group; }
    b.add(cyl(0.005, 0.005, 0.2, 10), mat('chrome'), 0, 0.1, 0, 'lower_arm', shoulder);
    const elbow = b.pivot('elbow', 0, 0.2, 0, { kind: 'hinge', axis: 'z', open_rad: 1.0, closed_rad: -0.4 });
    shoulder.add(elbow);
    b.add(cyl(0.005, 0.005, 0.2, 10), mat('chrome'), 0, 0.1, 0, 'upper_arm', elbow);
    if (n.includes('counterbalance')) b.add(new THREE.SphereGeometry(0.02, 12, 10), col, 0, -0.03, 0, 'counterweight', elbow);
    const head = b.pivot('head', 0, 0.2, 0, { kind: 'hinge', axis: 'z', open_rad: 1.0, closed_rad: 0 });
    elbow.add(head);
    b.add(lathe([[0.012, 0], [0.05, -0.06], [0.052, -0.063], [0.05, -0.058]], 28), col, 0, 0, 0, 'shade', head);
    b.add(new THREE.SphereGeometry(0.014, 12, 10), mat('#fff6c8', 0.2), 0, -0.018, 0, 'bulb', head);
    return b.group;
}

function cleaning(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('rags')) { for (let i = 0; i < 4; i++) { const rag = b.add(rbox(w * 0.6, 0.008, d * 0.6, 0.004), mat(['#e8e4dc', '#c8a02a', '#7a9ac8', '#c8c4bc'][i], 1), (i % 2) * 0.01 - 0.005, y0 + 0.004 + i * 0.007, (i % 3) * 0.008 - 0.008, `rag_${i}`); rag.rotation.y = i * 0.5; if (i === 3) works(rag, { kind: 'slide', axis: 'x', travel: w * 0.5 }); } return b.group; }
    if (n.includes('brush')) { const sweep = b.pivot('brush_sweep', 0, y0, 0, { kind: 'hinge', axis: 'z', open_rad: 0.5, closed_rad: -0.5 }); sweep.add(Object.assign(new THREE.Mesh(rbox(w * 0.7, 0.02, 0.035, 0.008), mat('wood', 0.7)), { name: 'brush_back' })); sweep.children[0]!.position.set(0, 0.012, 0); for (let i = 0; i < 60; i++) { const bristle = new THREE.Mesh(box(0.002, 0.03, 0.002), mat('#e8e0c0', 0.9)); bristle.name = 'bristle'; bristle.position.set(-w * 0.3 + (i % 20) * w * 0.03, 0.01, (Math.floor(i / 20) - 1) * 0.008); sweep.add(bristle); } return b.group; }
    if (n.includes('vacuum filters')) { for (let i = 0; i < 2; i++) { b.add(lathe([[0.03, 0], [0.04, 0], [0.04, 0.12], [0.03, 0.12]], 30), mat('#f2f2ee', 0.9), -0.04 + i * 0.09, y0, 0, 'pleated_filter'); for (let k = 0; k < 30; k++) { const a = (k / 30) * PI * 2; b.add(box(0.0006, 0.12, 0.007), mat('#e8e4dc', 0.95), -0.04 + i * 0.09 + Math.cos(a) * 0.04, y0 + 0.06, Math.sin(a) * 0.04, 'pleat').rotation.y = -a; } b.add(cyl(0.042, 0.042, 0.006, 30), mat('#2c2e33'), -0.04 + i * 0.09, y0 + 0.003, 0, 'end_cap'); } return b.group; }
    const bag = n.includes('chip') ? '#2c2e33' : '#e8e4dc';
    b.add(rbox(w * 0.7, h * 0.55, d * 0.5, 0.02), mat(bag, 0.8), 0, y0 + h * 0.28, 0, 'bag');
    const tie = b.pivot('drawstring_tab', 0, y0 + h * 0.56, 0, { kind: 'hinge', axis: 'z', open_rad: 0.6, closed_rad: 0 }); b.add(box(0.03, 0.012, 0.004), mat('#c8201a'), 0, 0.006, d * 0.25, 'tab', tie);
    return b.group;
}

function laser_bed(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('honeycomb')) { b.add(box(w, 0.002, d), mat('#2c2e33', 0.5, 0.6), 0, y0 + 0.001, 0, 'frame_floor'); const R = 0.006; for (let i = 0; i < 40; i++) for (let j = 0; j < 30; j++) { const x = -w / 2 + R * 1.8 + i * R * 1.75 + (j % 2) * R * 0.88; if (x > w / 2 - R) continue; b.add(new THREE.CylinderGeometry(R * 0.55, R * 0.55, 0.0012, 6), mat('#15171a'), x, y0 + 0.0026, -d / 2 + R * 1.5 + j * R * 1.5, 'cell'); } b.add(box(w, h * 0.5, 0.006), mat('aluminium', 0.4, 0.9), 0, y0 + h * 0.25, d / 2 - 0.003, 'rim'); return b.group; }
    if (n.includes('slat')) { b.add(box(w * 0.04, h, d), mat('#2c2e33'), -w * 0.48, y0 + h / 2, 0, 'rail'); b.add(box(w * 0.04, h, d), mat('#2c2e33'), w * 0.48, y0 + h / 2, 0, 'rail'); for (let i = 0; i < 26; i++) b.add(box(w * 0.94, h * 0.9, 0.006), mat('aluminium', 0.4, 0.9), 0, y0 + h * 0.5, -d * 0.47 + i * (d * 0.94 / 25), 'slat'); return b.group; }
    for (let i = 0; i < 5; i++) b.add(extrude([[0, 0], [0.02, 0], [0.01, h * 0.9]] as P2[], d * 0.9, 0.001).rotateY(PI / 2).translate(-d * 0.45, y0, 0), mat('aluminium', 0.4, 0.9), 0, 0, -w * 0.36 + i * w * 0.18 + 0, 'support_prism');
    return b.group;
}

function test_part(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('cube')) { b.add(rbox(w * 0.9, h, d * 0.9, 0.0008), mat('#e8a02a', 0.5), 0, y0 + h / 2, 0, 'cube'); for (const [l, ang, ax] of [['X', 0, 'x'], ['Y', 0, 'z']] as const) { void l; void ang; void ax; } b.add(box(w * 0.3, w * 0.3, 0.0006), mat('#15171a'), 0, y0 + h * 0.5, d * 0.45 + 0.0003, 'engraved_x'); b.add(box(0.0006, w * 0.3, w * 0.3), mat('#15171a'), w * 0.45 + 0.0003, y0 + h * 0.5, 0, 'engraved_y'); return b.group; }
    if (n.includes('squareness')) { b.add(rbox(w * 0.9, h * 0.4, d * 0.9, 0.001), mat('#c0c4c8', 0.3, 0.9), 0, y0 + h * 0.2, 0, 'plate'); b.add(box(0.001, 0.0006, d * 0.85), mat('#15171a'), -w * 0.3, y0 + h * 0.41, 0, 'ref_line_a'); b.add(box(w * 0.85, 0.0006, 0.001), mat('#15171a'), 0, y0 + h * 0.41, -d * 0.3, 'ref_line_b'); for (const sx of [-1, 1]) for (const sz of [-1, 1]) b.add(cyl(0.003, 0.003, 0.0008, 12), mat('#15171a'), sx * w * 0.4, y0 + h * 0.41, sz * d * 0.4, 'datum'); return b.group; }
    if (n.includes('first-layer')) { b.add(rbox(w * 0.9, 0.0008, d * 0.9, 0.0003), mat('#f2f2ee', 0.8), 0, y0 + 0.0004, 0, 'card'); for (let i = 0; i < 6; i++) b.add(box(w * 0.7, 0.0003, 0.002), mat('#e8a02a', 0.5), 0, y0 + 0.001, -d * 0.35 + i * d * 0.14, 'extrusion_line'); return b.group; }
    for (let i = 0; i < 4; i++) { b.add(box(w * 0.8, 0.0006, 0.004), mat('#f2f2ee', 0.8), 0, y0 + 0.0003 + i * 0.0007, -0.012 + i * 0.008, 'sticker_strip'); for (let k = 0; k < 30; k++) b.add(box(0.0003, 0.0003, k % 5 === 0 ? 0.003 : 0.0015), mat('#15171a'), -w * 0.38 + k * w * 0.026, y0 + 0.0011 + i * 0.0007, -0.012 + i * 0.008, 'tick'); }
    return b.group;
}

function kit(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const col = n.includes('laser') ? '#ff9a20' : n.includes('first mill') ? '#2a6ac8' : n.includes('printer') ? '#e8a02a' : n.includes('plotter') ? '#6a2aa8' : n.includes('pcb') ? '#1f6b3a' : n.includes('measuring') ? '#c8a02a' : n.includes('clamping') ? '#c8201a' : '#4a4f56';
    b.add(rbox(w, h * 0.6, d, 0.012), mat(col, 0.45), 0, y0 + h * 0.3, 0, 'case_body');
    const lid = b.pivot('lid', 0, y0 + h * 0.6, -d / 2, { kind: 'hinge', axis: 'x', open_rad: -1.7, closed_rad: 0 });
    b.add(rbox(w, h * 0.4, d, 0.012), mat(col, 0.45), 0, h * 0.2, d / 2, 'lid_shell', lid);
    for (const s of [-1, 1]) b.add(box(0.03, 0.02, 0.012), mat('#e8e9ea', 0.3, 0.8), s * w * 0.3, y0 + h * 0.58, d / 2, 'latch');
    b.add(rbox(w * 0.45, 0.003, 0.1, 0.001), mat('#f2f2ee', 0.8), 0, y0 + h * 0.4, d / 2 + 0.0005, 'label_card');
    b.add(rbox(0.08, 0.012, 0.18, 0.006), mat('#15171a', 0.6), 0, y0 + h * 0.62, 0, 'carry_handle');
    return b.group;
}

export const MISC_RULES: ModelRule[] = [
    { name: 'hardware', match: re(/^spare_hardware_/), build: hardware, pose: { az: -30, el: 36, zoom: 1.4 } },
    { name: 'lamp', match: re(/^desk_lamp_/), build: lamp, pose: { az: -30, el: 20, zoom: 1.0 } },
    { name: 'cleaning', match: re(/^cleaning_/), build: cleaning, pose: { az: -30, el: 34, zoom: 1.2 } },
    { name: 'laser_bed', match: re(/^laser_bed_/), build: laser_bed, pose: { az: -30, el: 42 } },
    { name: 'test_part', match: re(/^test_part_/), build: test_part, pose: { az: -30, el: 36, zoom: 1.2 } },
    { name: 'kit', match: re(/^kit_/), build: kit, pose: { az: -32, el: 26 } },
];
