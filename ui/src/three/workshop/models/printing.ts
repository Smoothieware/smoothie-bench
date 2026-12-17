// External
import * as THREE from 'three';

// Ours
import { Builder, box, cyl, extrude, helix, lathe, mat, rbox, tube } from './kit';
import { legend } from './legend';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const has = (...subs: string[]) => (s: ModelSource): boolean => subs.some(p => s.id.startsWith(p));

/** Stand the reel on its rim, with the through bore parallel to room depth. */
function spool(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const radius = Math.min(w, h) / 2;
    const bore = 0.026;
    const core = Math.max(0.038, radius * 0.44);
    const strand = source.name.includes('2.85') ? 0.00285 : 0.00175;
    const fill = radius * (source.name.includes('250 g') ? 0.78 : 0.89);
    const flange = 0.003;
    const half = d / 2 - flange;
    const resin = mat('#282b31', 0.42);
    const filament = mat(source.visual.color, source.name.includes('PETG') ? 0.24 : 0.42);
    const reel = b.pivot('spool', 0, 0, 0, { kind: 'spin', axis: 'z', per_click_rad: PI / 20 });

    /** Closed profiles leave the axle open at both ends. */
    function ring(inner: number, outer: number, depth: number, z: number, material: THREE.Material, name: string): void {
        const profile = lathe([[inner, 0], [outer, 0], [outer, depth], [inner, depth], [inner, 0]], 64);
        b.add(profile, material, 0, 0, z - depth / 2, name, reel).rotation.x = PI / 2;
    }
    ring(bore, core, half * 2, 0, mat('cardboard'), 'core');
    ring(core, fill - strand * 0.38, half * 2, 0, filament, 'pack');
    const wind = new THREE.TorusGeometry(fill - strand / 2, strand / 2, 5, 64);
    const turns = Math.floor(half * 2 / strand);
    for (let i = 0; i < turns; ++i) {
        b.add(wind, filament, 0, 0, (i - (turns - 1) / 2) * strand, 'strand', reel);
    }
    for (const sign of [-1, 1]) {
        const z = sign * (half + flange / 2);
        ring(bore, core, flange, z, resin, 'collar');
        ring(radius * 0.91, radius, flange, z, resin, 'rim');
        // Radial webs leave real openings onto the flat sides of the winding.
        for (let i = 0; i < 8; ++i) {
            const angle = i * PI / 4;
            const length = radius * 0.94 - core;
            const arm = b.pivot('web', 0, 0, z, undefined, reel);
            arm.rotation.z = angle;
            b.add(rbox(length + 0.002, radius * 0.18, flange * 0.88, 0.001), resin, core + length / 2, 0, 0, 'spoke', arm);
            b.add(box(length * 0.72, radius * 0.1, 0.0003), i === 2 ? filament : mat('#40434a'), core + length / 2, 0, sign * 0.00134, 'inlay', arm);
        }
        // Sparse concentric grooves on the end turns catch the light through the webs.
        for (let r = core + strand; r < fill - strand; r += strand * 2) {
            b.add(new THREE.TorusGeometry(r, strand * 0.21, 4, 48), filament, 0, 0, sign * (half - strand * 0.13), 'end_turn', reel);
        }
    }
    return b.group;
}

function spool_gear(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const dark = mat('#2c2e33', 0.6);
    if (n.includes('holder') || n.includes('multi')) {
        const count = n.includes('multi') ? 3 : 1;
        b.add(rbox(w,0.011,d,0.004),dark,0,0.0055,0,'base');
        for (let i=0;i<count;i++) {
            const x = (i-(count-1)/2)*w/count;
            b.add(extrude([[-0.06,0],[0.06,0],[0.018,0.14],[0,0.15],[-0.018,0.14]],0.012,0.002),
                mat('steel'),x,0.009,-0.05,'support');
            const roller=b.pivot('roller_'+i,x,0.136,0,{kind:'spin',axis:'z',per_click_rad:0.31});
            b.add(cyl(0.018,0.018,0.096,32),mat('rubber'),0,0,0,'sleeve',roller).rotation.x=PI/2;
            b.add(cyl(0.023,0.023,0.007,32),dark,0,0,0.05,'stop',roller).rotation.x=PI/2;
            b.add(cyl(0.008,0.008,0.008,6),mat('chrome'),0,0,0.054,'end_nut',roller).rotation.x=PI/2;
            for (const sign of [-1,1]) {
                b.add(box(0.009,0.003,0.082),mat('abs_grey'),0,sign*0.017,0,'rib',roller);
                b.add(cyl(0.006,0.006,0.003,6),mat('steel'),x+sign*0.085,0.012,0.036,'bolt');
            }
        }
        return b.group;
    }
    if (n.includes('dryer') || n.includes('dry box')) {
        const dryer=n.includes('dryer');
        const base=dryer ? 0.045 : 0.024;
        const shell=dryer ? dark : mat('#d7e1df');
        const wall=mat('glass');
        b.add(rbox(w,base,d,0.009),shell,0,base/2,0,'base');
        for (const sign of [-1,1]) {
            b.add(box(w,h-base-0.012,0.004),wall,0,(h+base-0.012)/2,sign*(d/2-0.002),'window');
            b.add(box(0.005,h-base-0.012,d-0.008),wall,sign*(w/2-0.0025),(h+base-0.012)/2,0,'end');
            const roll=b.pivot(sign<0 ? 'left_roller':'right_roller',sign*0.061,base+0.014,0,
                {kind:'spin',axis:'z',per_click_rad:0.32});
            b.add(cyl(0.013,0.013,d-0.028,32),dark,0,0,0,'roller',roll).rotation.x=PI/2;
            b.add(cyl(0.005,0.005,d-0.008,6),mat('steel'),0,0,0,'bearing',roll).rotation.x=PI/2;
            for (const end of [-1,1]) b.add(rbox(0.02,0.024,0.008,0.003),shell,sign*0.061,base+0.012,end*(d/2-0.01),'carrier');
        }
        const lid=b.pivot('lid',0,h-0.012,-d/2,{kind:'hinge',axis:'x',open_rad:-1.85,closed_rad:0});
        b.add(rbox(w,0.012,d,0.004),shell,0,0.006,d/2,'cover',lid);
        b.add(cyl(0.009,0.01,0.005,24),mat('brass'),w*0.27,0.013,d/2,'outlet',lid);
        b.add(cyl(0.003,0.003,0.002,16),dark,w*0.27,0.015,d/2,'bore',lid);
        if (dryer) {
            b.add(rbox(0.072,0.028,0.004,0.002),mat('screen'),0,base/2,d/2,'display');
            const readout=b.add(legend('OFF'),mat('#ade1dd'),0,base/2,d/2+0.0021,'standby');
            readout.rotation.x=PI/2;
            readout.scale.setScalar(0.003);
            for (const side of [-1,1]) {
                const push=b.pivot(side<0 ? 'minus':'plus',side*0.053,base/2,d/2,{kind:'press',axis:'z',depth:0.002});
                b.add(cyl(0.009,0.009,0.006,20),mat('#288eac'),0,0,0,'key',push).rotation.x=PI/2;
                const mark=b.add(legend(side<0 ? '-':'+'),mat('paper'),0,0,0.0031,'symbol',push);
                mark.scale.setScalar(0.002);
                mark.rotation.x=PI/2;
            }
            for (let i=0;i<7;i++) b.add(box(0.12,0.001,0.004),mat('black_oxide'),0,0.012,i*0.012+0.04,'vent',lid);
        } else {
            for (const sign of [-1,1]) b.add(rbox(0.034,0.025,0.007,0.003),mat('#197777'),sign*0.078,0,d,'clip',lid);
            b.add(rbox(0.071,0.012,0.087,0.003),mat('paper'),0,base+0.006,0,'desiccant');
        }
        return b.group;
    }
    if (n.includes('desiccant')) { for (let i = 0; i < 4; i++) b.add(rbox(0.035, 0.004, 0.05, 0.001), mat('#f2f2ee', 0.95), (i - 1.5) * 0.04, y0 + 0.002 + i * 0.0005, (i % 2) * 0.03 - 0.015, 'pack'); return b.group; }
    if (n.includes('vacuum')) { b.add(rbox(w * 0.7, 0.012, d * 0.9, 0.004), mat('#cfe3ef', 0.15), 0, y0 + 0.006, 0, 'bag'); b.add(box(0.03, 0.014, 0.014), mat('#1f56c8'), w * 0.3, y0 + 0.007, -d * 0.4, 'valve'); return b.group; }
    b.add(rbox(0.1, 0.002, 0.07, 0.0006), mat('#f2f2ee', 0.9), 0, y0 + 0.001, 0, 'card');
    for (let i = 0; i < 6; i++) b.add(box(0.012, 0.0006, 0.05), mat(['#c8201a', '#e8a02a', '#2c9a52', '#1f56c8', '#6a2aa8', '#1c1c1e'][i], 0.6), -0.04 + i * 0.016, y0 + 0.0022, 0, 'swatch');
    return b.group;
}


function nozzle(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const set = n.includes('set');
    const metal = n.includes('hardened') ? mat('black_oxide') : n.includes('high') ? mat('copper') : mat('brass');
    const sizes = set ? [0.2, 0.4, 0.6, 0.8, 1.2] : [Number(n.match(/([0-9.]+) mm/)?.[1] ?? 0.4)];
    if (set) b.add(rbox(w, 0.007, d, 0.001), mat('foam'), 0, y0 + 0.0035, 0, 'case');
    for (const [i, size] of sizes.entries()) {
        const x = set ? (i % 3 - 1 + (i >= 3 ? 0.5 : 0)) * 0.0082 : 0;
        const z = set ? (i < 3 ? -1 : 1) * 0.005 : 0;
        const head = b.pivot('nozzle_' + i, x, y0, z, { kind: 'spin', axis: 'y', per_click_rad: PI / 3 });
        // Profiles in millimetres. Keep the inlet, taper and metering orifice continuous.
        head.scale.setScalar(0.001);
        const bore = size / 2;
        const neck = n.includes('high') ? 14 : 7;
        b.add(lathe([[1,0],[2.5,0],[2.65,0.3],[2.65,neck],[1,neck],[1,0]]), metal, 0,0,0,'inlet',head);
        b.add(helix(2.69,0.31,neck-1.6,neck-1.6), metal, 0,0.6,0,'thread',head);
        const flats = lathe([[1,0],[3.6,0],[4,0.3],[4,2.7],[3.6,3],[1,3],[1,0]],6);
        b.add(flats,metal,0,neck,0,'hex',head);
        const mark = b.add(legend(size.toFixed(1)), n.includes('hardened') ? mat('aluminium') : mat('#222125'),-1.74,neck+1.5,3.015,'diameter',head);
        mark.rotation.order = 'YXZ';
        mark.rotation.set(PI/2,-PI/6,0);
        mark.scale.setScalar(0.27);
        b.add(lathe([[1,0],[2.7,0],[bore+0.32,2.4],[bore,2.4],[bore,1.8],[1,0]]),
            n.includes('ruby') ? mat('#ad1236',0.15) : metal, 0,neck+3,0,'tip',head);
    }
    return b.group;
}

function hotend_part(source: ModelSource, { w }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const alu = mat('aluminium', 0.4, 0.85);
    if (n.includes('hot end')) {
        const x = -w * 0.2;
        b.add(cyl(0.007, 0.007, 0.03, 20), mat('steel', 0.35, 0.9), x, 0.004, 0, 'heatbreak').rotation.z = PI / 2;
        for (let i = 0; i < 14; i++) b.add(cyl(0.013, 0.013, 0.0012, 28), alu, x - 0.012 + i * 0.0021, 0.004, 0, 'fin').rotation.z = PI / 2;
        b.add(rbox(0.02, 0.012, 0.016, 0.001), alu, x + 0.025, 0.004, 0, 'heater_block');
        b.add(lathe([[0.0001, 0], [0.003, 0], [0.004, 0.005], [0.004, 0.007], [0.0001, 0.007]], 6), mat('brass', 0.3, 0.9), x + 0.025, -0.009, 0, 'nozzle');
        b.add(cyl(0.003, 0.003, 0.016, 12), mat('#c8201a'), x + 0.025, 0.004, 0.011, 'heater_cart').rotation.x = PI / 2;
        return b.group;
    }
    if (n.includes('heater')) { b.add(cyl(0.003, 0.003, 0.02, 14), mat('steel', 0.3, 0.9), -w * 0.1, 0, 0, 'cartridge').rotation.z = PI / 2; b.add(tube([[w * 0.0, 0, 0], [w * 0.12, 0.004, 0.01], [w * 0.4, 0, 0.01]], 0.0008, 20), mat('#c8201a'), 0, 0, 0, 'lead'); b.add(tube([[w * 0.0, 0, 0.002], [w * 0.12, 0.004, 0.014], [w * 0.4, 0, 0.014]], 0.0008, 20), mat('#101214'), 0, 0, 0, 'lead_b'); return b.group; }
    if (n.includes('thermistor')) { b.add(cyl(0.0022, 0.0022, 0.02, 12), mat('glass', 0.2, 0), -w * 0.2, 0, 0, 'glass_bead').rotation.z = PI / 2; b.add(tube([[-w * 0.1, 0, 0], [0, 0.003, 0.004], [w * 0.4, 0, 0.004]], 0.0006, 20), mat('#e8a02a'), 0, 0, 0, 'lead'); return b.group; }
    if (n.includes('sock')) { b.add(rbox(0.035, 0.016, 0.026, 0.006), mat('#e8a02a', 0.8), 0, 0, 0, 'sock'); b.add(cyl(0.004, 0.004, 0.02, 12), mat('#101214'), 0.0, 0.009, 0, 'notch'); return b.group; }
    if (n.includes('ptfe')) { b.add(tube([[-w * 0.4, 0, 0], [-w * 0.1, 0.006, 0.006], [w * 0.2, -0.002, 0.004], [w * 0.4, 0.002, 0]], 0.0032, 40), mat('#f2f2ee', 0.5), 0, 0, 0, 'tube'); return b.group; }
    // extruder gears
    const g1 = b.pivot('drive_gear', -0.011, 0, 0, { kind: 'spin', axis: 'z', per_click_rad: 0.5 });
    b.add(cyl(0.012, 0.012, 0.008, 30), mat('steel', 0.35, 0.9), 0, 0, 0, 'gear', g1).rotation.x = PI / 2;
    for (let i = 0; i < 20; i++) { const a = (i / 20) * PI * 2; b.add(box(0.0035, 0.002, 0.008), mat('steel', 0.35, 0.9), Math.cos(a) * 0.0125, Math.sin(a) * 0.0125, 0, 'tooth', g1).rotation.z = a; }
    const g2 = b.pivot('idler_gear', 0.012, 0, 0, { kind: 'spin', axis: 'z', per_click_rad: -0.5 });
    b.add(cyl(0.008, 0.008, 0.008, 22), mat('brass', 0.3, 0.9), 0, 0, 0, 'gear', g2).rotation.x = PI / 2;
    for (let i = 0; i < 14; i++) { const a = (i / 14) * PI * 2; b.add(box(0.0035, 0.002, 0.008), mat('brass', 0.3, 0.9), Math.cos(a) * 0.0085, Math.sin(a) * 0.0085, 0, 'tooth', g2).rotation.z = a; }
    return b.group;
}

function build_plate(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const cfg = n.includes('glass') ? ['#bcd6e0', 0.1, 0.1] : n.includes('textured') ? ['#c9a24a', 0.9, 0.5] : n.includes('smooth') ? ['#d8b258', 0.2, 0.6] : n.includes('spring') ? ['#2a2d33', 0.4, 0.8] : ['#c8b48a', 0.8, 0.0];
    b.add(rbox(w, h, d, 0.0018), mat(cfg[0] as string, cfg[1] as number, cfg[2] as number), 0, y0 + h / 2, 0, 'plate');
    if (n.includes('spring')) b.add(rbox(w * 0.98, h * 0.2, d * 0.98, 0.001), mat('#c8b48a', 0.5, 0.2), 0, y0 + h + 0.0004, 0, 'pei_layer');
    if (n.includes('textured')) for (let i = 0; i < 40; i++) b.add(box(w * 0.96, 0.0003, 0.0007), mat('#a8863a', 0.95), 0, y0 + h + 0.0002, -d * 0.48 + i * (d * 0.96 / 39), 'texture');
    b.add(box(w * 0.12, h * 1.02, d * 0.06), mat('rubber'), 0, y0 + h / 2, d * 0.52 - d * 0.03, 'tab');
    return b.group;
}

function print_tool(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    const red = mat('#c8201a', 0.5);
    if (n.includes('scraper')) { b.add(extrude([[0, 0], [0.05, 0], [0.045, 0.0006], [0, 0.0006]], 0.04, 0.0002).rotateX(-PI / 2), steel, w * 0.18, y0 + 0.0006, -0.02, 'blade'); b.add(rbox(w * 0.45, h * 0.6, d * 0.7, 0.004), red, -w * 0.15, y0 + h * 0.3, 0, 'handle'); return b.group; }
    if (n.includes('flush')) { for (const s of [-1, 1]) { const arm = b.pivot(s < 0 ? 'jaw_a' : 'jaw_b', 0, 0, 0, { kind: 'hinge', axis: 'y', open_rad: s * 0.12, closed_rad: 0 }); b.add(rbox(w * 0.5, h * 0.4, d * 0.2, 0.002), steel, w * 0.2, 0, s * d * 0.1, 'jaw', arm); b.add(rbox(w * 0.4, h * 0.5, d * 0.2, 0.004), red, -w * 0.25, 0, s * d * 0.15, 'grip', arm); } return b.group; }
    if (n.includes('deburr')) { b.add(rbox(w * 0.4, h * 0.6, d * 0.5, 0.004), mat('#2c2e33', 0.5), -w * 0.25, y0 + h * 0.3, 0, 'handle'); b.add(cyl(0.002, 0.002, w * 0.3, 8), steel, w * 0.1, y0 + h * 0.3, 0, 'shank').rotation.z = PI / 2; b.add(extrude([[0, 0], [0.012, 0], [0.012, 0.0015], [0.002, 0.003], [0, 0.003]], 0.003, 0.0002), steel, w * 0.25, y0 + h * 0.3, 0, 'hook'); return b.group; }
    if (n.includes('tweezer')) { for (const s of [-1, 1]) b.add(extrude([[0, 0], [w * 0.9, s * 0.0008], [w * 0.9, s * 0.0008 + 0.0015], [0, 0.0015]], 0.006, 0.0002), steel, -w * 0.45, y0 + h * 0.4, s * d * 0.0, 'arm'); return b.group; }
    if (n.includes('needle')) { b.add(rbox(w * 0.3, h * 0.5, d * 0.6, 0.002), mat('#2c2e33'), -w * 0.3, y0 + h * 0.25, 0, 'case'); for (let i = 0; i < 6; i++) b.add(cyl(0.0004, 0.0004, w * 0.4, 6), steel, w * 0.0, y0 + h * 0.2 + i * 0.002, (i - 2.5) * 0.004, 'needle').rotation.z = PI / 2; return b.group; }
    if (n.includes('brush')) { b.add(rbox(w * 0.7, h * 0.35, d * 0.7, 0.003), mat('wood'), -w * 0.1, y0 + h * 0.18, 0, 'handle'); b.add(box(w * 0.2, h * 0.35, d * 0.45), mat('brass', 0.4, 0.9), w * 0.3, y0 + h * 0.18, 0, 'bristles'); return b.group; }
    b.add(tube([[-w * 0.4, 0, 0], [-w * 0.1, 0.004, 0.006], [w * 0.2, -0.002, 0.004], [w * 0.4, 0.002, 0]], 0.0018, 40), mat('#e8a02a', 0.5), 0, y0 + h * 0.5, 0, 'pulled_filament');
    return b.group;
}

function print_accessory(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('enclosure')) {
        const t = 0.004;
        for (const s of [-1, 1]) { b.add(box(t, h, d), mat('#cfe3ef', 0.1), s * (w / 2 - t / 2), y0 + h / 2, 0, 'side_panel'); }
        b.add(box(w, h, t), mat('#cfe3ef', 0.1), 0, y0 + h / 2, -d / 2 + t / 2, 'back_panel');
        b.add(box(w, t, d), mat('#cfe3ef', 0.1), 0, y0 + h - t / 2, 0, 'top_panel');
        b.add(box(w, t, d), mat('#2c2e33'), 0, y0 + t / 2, 0, 'floor');
        for (const sx of [-1, 1]) for (const sz of [-1, 1]) b.add(box(0.012, h, 0.012), mat('black_oxide', 0.4, 0.7), sx * (w / 2 - 0.006), y0 + h / 2, sz * (d / 2 - 0.006), 'post');
        const door = b.pivot('door', -w / 2, y0 + h / 2, d / 2, { kind: 'hinge', axis: 'y', open_rad: -1.6, closed_rad: 0 });
        b.add(box(w * 0.98, h * 0.96, t), mat('#cfe3ef', 0.1), w / 2, 0, 0, 'door_panel', door);
        b.add(box(0.012, 0.06, 0.012), mat('black_oxide'), w * 0.95, 0, t, 'handle', door);
        return b.group;
    }
    if (n.includes('camera')) { b.add(rbox(w * 0.3, h * 0.12, d * 0.3, 0.004), mat('#2c2e33'), 0, y0 + h * 0.06, 0, 'base'); b.add(cyl(0.006, 0.006, h * 0.4, 12), mat('chrome'), 0, y0 + h * 0.3, 0, 'neck'); const head = b.pivot('head', 0, y0 + h * 0.52, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.4 }); b.add(rbox(0.05, 0.035, 0.03, 0.006), mat('#2c2e33'), 0, 0, 0, 'camera_body', head); b.add(cyl(0.011, 0.011, 0.008, 20), mat('glass', 0.05, 0.3), 0, 0, 0.018, 'lens', head).rotation.x = PI / 2; return b.group; }
    if (n.includes('led')) { b.add(rbox(w * 0.9, 0.006, 0.014, 0.002), mat('white_plastic'), 0, y0 + 0.004, 0, 'strip'); for (let i = 0; i < 18; i++) b.add(box(0.005, 0.0015, 0.005), mat('#fff6c8', 0.2), -w * 0.4 + i * (w * 0.8 / 17), y0 + 0.008, 0, 'led'); b.add(tube([[w * 0.45, y0 + 0.005, 0], [w * 0.48, y0 + 0.005, 0.03], [w * 0.5, y0 + 0.005, 0.08]], 0.0015, 20), mat('#101214'), 0, 0, 0, 'lead'); return b.group; }
    if (n.includes('air filter')) { b.add(rbox(w * 0.5, h * 0.8, d * 0.4, 0.008), mat('#e8e9ea', 0.5), 0, y0 + h * 0.4, 0, 'body'); const fan = b.pivot('fan', 0, y0 + h * 0.5, d * 0.2, { kind: 'spin', axis: 'z', per_click_rad: 0.6 }); b.add(cyl(0.06, 0.06, 0.004, 28), mat('#2c2e33'), 0, 0, 0.002, 'grille', fan).rotation.x = PI / 2; for (let i = 0; i < 7; i++) b.add(box(0.05, 0.012, 0.002), mat('#4a4f56'), 0, 0, 0.005, 'blade', fan).rotation.z = (i / 7) * PI * 2; return b.group; }
    b.add(lathe([[0.04, 0], [0.05, 0.1], [0.05, 0.12], [0.044, 0.12], [0.036, 0.004]], 32), mat('#2c2e33', 0.6), 0, y0, 0, 'bucket');
    b.add(extrude([[0, 0], [0.01, 0.0], [0.01, 0.12], [0, 0.12]], 0.002, 0.0001), mat('steel'), 0.0, y0, 0.0, 'bracket');
    return b.group;
}

export const PRINTING_RULES: ModelRule[] = [
    { name: 'spool', match: has('spool_filament', 'spool_special'), build: spool, pose: { az: -44, el: 18, zoom: 1.0 } },
    { name: 'spool_gear', match: has('spool_gear'), build: spool_gear, pose: { az: -30, el: 28, zoom: 1.2 } },
    { name: 'nozzle', match: has('nozzle_'), build: nozzle, pose: { az: -30, el: 20, zoom: 2.2 } },
    { name: 'hotend_part', match: has('hotend_part'), build: hotend_part, pose: { az: -30, el: 28, zoom: 1.7 } },
    { name: 'build_plate', match: has('build_plate'), build: build_plate, pose: { az: -30, el: 40 } },
    { name: 'print_tool', match: has('print_tool'), build: print_tool, pose: { az: -30, el: 40, zoom: 1.3 } },
    { name: 'print_accessory', match: has('print_accessory'), build: print_accessory, pose: { az: -32, el: 24 } },
];
