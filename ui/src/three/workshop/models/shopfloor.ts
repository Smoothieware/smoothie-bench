// External
import * as THREE from 'three';

// Ours
import { Builder, box, cyl, extrude, lathe, mat, rbox, tube } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;
const re = (r: RegExp) => (s: ModelSource): boolean => r.test(s.id);
type P2 = [number, number];
const has = (n: string, ...k: string[]): boolean => k.some(x => n.includes(x));

/** Hand-held power tools and bench machines. */
function power_tool(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const steel = mat('steel', 0.3, 0.9);
    const shell = mat('#2a8a4a', 0.45);
    const black = mat('#1c1c1e', 0.5);
    if (n.includes('drill press')) {
        b.add(rbox(w * 0.7, h * 0.05, d * 0.9, 0.004), mat('#2a6a8a', 0.45, 0.5), 0, y0 + h * 0.025, 0, 'base');
        b.add(cyl(0.02, 0.02, h * 0.92, 20), steel, -w * 0.25, y0 + h * 0.5, 0, 'column');
        b.add(rbox(w * 0.2, h * 0.2, d * 0.55, 0.01), mat('#2a6a8a', 0.45, 0.5), -w * 0.12, y0 + h * 0.82, 0, 'head');
        const quill = b.pivot('quill', -w * 0.05, y0 + h * 0.7, 0, { kind: 'slide', axis: 'y', travel: -h * 0.18 });
        b.add(cyl(0.012, 0.012, h * 0.1, 16), steel, 0, 0, 0, 'spindle', quill);
        b.add(cyl(0.022, 0.026, h * 0.08, 20), black, 0, -h * 0.07, 0, 'chuck', quill);
        const lever = b.pivot('feed_handle', -w * 0.0, y0 + h * 0.78, d * 0.28, { kind: 'spin', axis: 'z', per_click_rad: 0.5, drives: [{ node: 'quill', axis: 'y', per_rad: -0.012, min: -h * 0.18, max: 0 }] });
        for (let i = 0; i < 3; i++) b.add(cyl(0.004, 0.004, 0.08, 8), steel, 0, 0, 0, 'spoke', lever).rotation.z = (i / 3) * PI * 2 + PI / 2;
        b.add(rbox(w * 0.35, 0.012, d * 0.7, 0.003), steel, -w * 0.05, y0 + h * 0.22, 0, 'table');
        return b.group;
    }
    if (n.includes('bandsaw')) {
        b.add(rbox(w * 0.35, h * 0.9, d * 0.4, 0.01), mat('#c8501a', 0.45), 0, y0 + h * 0.45, 0, 'body');
        const wheel = b.pivot('upper_wheel', 0, y0 + h * 0.8, d * 0.22, { kind: 'spin', axis: 'z', per_click_rad: 0.4 });
        b.add(cyl(h * 0.14, h * 0.14, 0.02, 32), black, 0, 0, 0, 'wheel', wheel).rotation.x = PI / 2;
        b.add(box(0.001, h * 0.6, 0.012), steel, w * 0.1, y0 + h * 0.5, d * 0.22, 'blade');
        b.add(rbox(w * 0.6, 0.01, d * 0.7, 0.003), steel, 0, y0 + h * 0.35, 0, 'table');
        return b.group;
    }
    if (n.includes('mitre')) {
        b.add(rbox(w * 0.9, h * 0.1, d * 0.9, 0.004), black, 0, y0 + h * 0.05, 0, 'base');
        const arm = b.pivot('arm', 0, y0 + h * 0.3, -d * 0.3, { kind: 'hinge', axis: 'x', open_rad: 0.9, closed_rad: 0 });
        b.add(rbox(w * 0.2, h * 0.4, d * 0.2, 0.01), shell, 0, 0, d * 0.1, 'motor', arm);
        b.add(cyl(h * 0.3, h * 0.3, 0.003, 40), steel, 0, 0, d * 0.45, 'blade', arm).rotation.z = PI / 2;
        b.add(rbox(0.02, h * 0.3, 0.15, 0.005), black, 0, h * 0.2, d * 0.25, 'handle', arm);
        return b.group;
    }
    if (n.includes('belt sander')) { b.add(rbox(w * 0.7, h * 0.15, d * 0.5, 0.008), shell, 0, y0 + h * 0.2, 0, 'body'); const belt = b.pivot('belt', 0, y0 + h * 0.1, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.8 }); b.add(rbox(w * 0.95, 0.006, d * 0.35, 0.002), mat('#8a6a52', 0.95), 0, 0, 0, 'abrasive_belt', belt); b.add(cyl(0.015, 0.015, d * 0.36, 16), black, w * 0.42, 0.0, 0, 'roller_a', belt).rotation.x = PI / 2; b.add(cyl(0.015, 0.015, d * 0.36, 16), black, -w * 0.42, 0.0, 0, 'roller_b', belt).rotation.x = PI / 2; b.add(rbox(0.05, h * 0.3, 0.05, 0.01), black, 0, y0 + h * 0.5, 0, 'handle'); return b.group; }
    if (n.includes('grinder')) { b.add(rbox(w * 0.5, h * 0.3, d * 0.6, 0.01), mat('#6a6a68', 0.5, 0.5), 0, y0 + h * 0.2, 0, 'motor'); for (const s of [-1, 1]) { const wh = b.pivot(s < 0 ? 'wheel_a' : 'wheel_b', s * w * 0.32, y0 + h * 0.35, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.9 }); b.add(cyl(h * 0.28, h * 0.28, 0.025, 36), mat('#a8683a', 0.95), 0, 0, 0, 'grinding_wheel', wh).rotation.z = PI / 2; b.add(rbox(0.06, 0.02, 0.05, 0.003), black, s * w * 0.32, y0 + h * 0.2, d * 0.3, 'tool_rest'); } b.add(rbox(w * 0.6, h * 0.05, d * 0.7, 0.003), black, 0, y0 + h * 0.025, 0, 'base'); return b.group; }
    if (n.includes('rotary')) { b.add(cyl(0.015, 0.015, w * 0.55, 18), mat('#c8201a', 0.4), -w * 0.1, y0 + h * 0.4, 0, 'body').rotation.z = PI / 2; const chuck = b.pivot('collet', w * 0.22, y0 + h * 0.4, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.9 }); b.add(cyl(0.007, 0.007, 0.02, 12), steel, 0.012, 0, 0, 'collet_nut', chuck).rotation.z = PI / 2; b.add(cyl(0.0012, 0.0012, 0.03, 8), steel, 0.03, 0, 0, 'bit', chuck).rotation.z = PI / 2; b.add(tube([[-w * 0.38, y0 + h * 0.4, 0], [-w * 0.45, y0 + h * 0.1, 0.03], [-w * 0.5, y0 + 0.005, 0.1]], 0.003, 24), black, 0, 0, 0, 'cord'); return b.group; }
    if (n.includes('heat gun')) { b.add(cyl(0.025, 0.028, w * 0.45, 20), mat('#c8201a', 0.4), 0, y0 + h * 0.55, 0, 'barrel').rotation.z = PI / 2; b.add(cyl(0.017, 0.02, 0.06, 16), steel, w * 0.28, y0 + h * 0.55, 0, 'nozzle').rotation.z = PI / 2; b.add(rbox(0.04, h * 0.5, 0.05, 0.01), black, -w * 0.05, y0 + h * 0.25, 0, 'handle'); const sw = b.pivot('slide_switch', -w * 0.05, y0 + h * 0.8, 0, { kind: 'slide', axis: 'x', travel: 0.015 }); b.add(box(0.012, 0.005, 0.012), mat('#e8a02a'), 0, 0, 0, 'switch', sw); return b.group; }
    if (n.includes('jigsaw')) { b.add(rbox(w * 0.55, h * 0.4, d * 0.5, 0.01), shell, 0, y0 + h * 0.55, 0, 'body'); b.add(extrude([[0, 0], [0.03, 0], [0.03, 0.06], [0, 0.06]] as P2[], 0.04, 0.005), black, w * 0.0, y0 + h * 0.62, 0, 'handle'); b.add(rbox(w * 0.4, 0.006, d * 0.5, 0.002), steel, 0, y0 + h * 0.3, 0, 'shoe'); const bl = b.pivot('blade', w * 0.22, y0 + h * 0.25, 0, { kind: 'slide', axis: 'y', travel: 0.012 }); b.add(box(0.001, h * 0.4, 0.007), steel, 0, 0, 0, 'jig_blade', bl); return b.group; }
    if (n.includes('orbital')) { b.add(rbox(w * 0.5, h * 0.3, d * 0.5, 0.012), mat('#2a6ac8', 0.45), 0, y0 + h * 0.55, 0, 'body'); const pad = b.pivot('sanding_pad', 0, y0 + h * 0.25, 0, { kind: 'spin', axis: 'y', per_click_rad: 0.9 }); b.add(rbox(w * 0.5, h * 0.1, d * 0.55, 0.008), mat('#8a6a52', 0.95), 0, 0, 0, 'pad', pad); return b.group; }
    if (n.includes('battery pack')) { b.add(rbox(w * 0.2, h * 0.4, d * 0.4, 0.008), mat('#1c1c1e', 0.5), 0, y0 + h * 0.2, 0, 'pack'); b.add(rbox(w * 0.2, h * 0.08, d * 0.3, 0.003), mat('#c8201a'), 0, y0 + h * 0.42, 0, 'top_label'); const latch = b.pivot('latch', 0, y0 + h * 0.2, d * 0.2, { kind: 'press', axis: 'z', depth: 0.004 }); b.add(box(0.03, 0.012, 0.004), mat('#2a6ac8'), 0, 0, 0.002, 'latch_button', latch); return b.group; }
    if (n.includes('charger')) { b.add(rbox(w * 0.3, h * 0.2, d * 0.5, 0.008), mat('#2a2d33', 0.5), 0, y0 + h * 0.1, 0, 'charger'); b.add(rbox(w * 0.12, h * 0.12, d * 0.3, 0.003), mat('#101214'), 0, y0 + h * 0.24, 0, 'bay'); b.add(cyl(0.004, 0.004, 0.002, 10), mat('led_green'), w * 0.1, y0 + h * 0.2, d * 0.25, 'led'); return b.group; }
    // drill driver (cordless)
    b.add(cyl(h * 0.14, h * 0.16, w * 0.45, 20), shell, -w * 0.02, y0 + h * 0.78, 0, 'motor_housing').rotation.z = PI / 2;
    b.add(rbox(w * 0.1, h * 0.62, d * 0.25, 0.01), black, -w * 0.1, y0 + h * 0.4, 0, 'handle');
    b.add(rbox(w * 0.22, h * 0.18, d * 0.4, 0.008), black, -w * 0.1, y0 + h * 0.08, 0, 'battery');
    const trig = b.pivot('trigger', w * 0.0, y0 + h * 0.6, 0, { kind: 'press', axis: 'x', depth: 0.004 });
    b.add(box(0.012, 0.03, 0.012), mat('#c8201a'), 0.0, 0, 0, 'trigger_cap', trig);
    const chuck = b.pivot('chuck', w * 0.26, y0 + h * 0.78, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.9 });
    b.add(cyl(h * 0.1, h * 0.1, 0.035, 22), steel, 0.018, 0, 0, 'chuck_body', chuck).rotation.z = PI / 2;
    b.add(cyl(0.002, 0.002, 0.04, 8), steel, 0.05, 0, 0, 'bit', chuck).rotation.z = PI / 2;
    return b.group;
}

function bench_gear(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    const iron = mat('#2a2d33', 0.5, 0.6);
    if (n.includes('arbor')) { b.add(rbox(w * 0.4, h * 0.06, d * 0.8, 0.004), iron, 0, y0 + h * 0.03, 0, 'base'); b.add(rbox(w * 0.12, h * 0.9, d * 0.35, 0.006), iron, -w * 0.12, y0 + h * 0.5, 0, 'frame'); const ram = b.pivot('ram', 0, y0 + h * 0.7, 0, { kind: 'slide', axis: 'y', travel: -h * 0.25 }); b.add(cyl(0.012, 0.012, h * 0.35, 14), mat('steel'), 0, 0, 0, 'ram_rod', ram); const lev = b.pivot('lever', -w * 0.12, y0 + h * 0.85, d * 0.2, { kind: 'spin', axis: 'z', per_click_rad: 0.4, drives: [{ node: 'ram', axis: 'y', per_rad: -0.01, min: -h * 0.25, max: 0 }] }); b.add(cyl(0.006, 0.006, w * 0.55, 10), mat('steel'), w * 0.25, 0, 0, 'lever_bar', lev).rotation.z = PI / 2; b.add(new THREE.SphereGeometry(0.012, 12, 10), mat('black_oxide'), w * 0.52, 0, 0, 'lever_ball', lev); return b.group; }
    if (n.includes('anvil')) { b.add(extrude([[-w * 0.3, 0], [w * 0.3, 0], [w * 0.25, h * 0.25], [w * 0.3, h * 0.5], [w * 0.5, h * 0.58], [w * 0.5, h * 0.8], [-w * 0.3, h * 0.8], [-w * 0.3, h * 0.5], [-w * 0.2, h * 0.25]] as P2[], d * 0.55, 0.004).translate(0, 0, -d * 0.275), mat('#6a6a68', 0.4, 0.8), 0, y0, 0, 'anvil'); b.add(rbox(w * 0.7, 0.003, d * 0.5, 0.001), mat('steel', 0.2, 0.95), -w * 0.0, y0 + h * 0.8 + 0.0015, 0, 'face'); return b.group; }
    b.add(rbox(w * 0.9, 0.004, d * 0.5, 0.001), mat('steel', 0.3, 0.9), 0, y0 + 0.002, 0, 'ruler_bar');
    const arm = b.pivot('centre_arm', 0, y0 + 0.006, 0, { kind: 'hinge', axis: 'y', open_rad: 0.5, closed_rad: 0 });
    b.add(box(w * 0.7, 0.003, 0.012), mat('brass', 0.3, 0.9), w * 0.2, 0, 0, 'arm_bar', arm);
    return b.group;
}

function safety_wear(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('glasses')) { for (const s of [-1, 1]) { b.add(rbox(w * 0.34, h * 0.45, 0.004, 0.003), mat('#cfe3ef', 0.05, 0), s * w * 0.2, y0 + h * 0.5, 0, 'lens'); b.add(box(0.004, h * 0.15, d * 0.75), mat('#2a6ac8', 0.5), s * w * 0.44, y0 + h * 0.55, -d * 0.35, 'temple'); } b.add(box(w * 0.08, 0.004, 0.004), mat('#2a6ac8'), 0, y0 + h * 0.65, 0, 'bridge'); return b.group; }
    if (n.includes('face shield')) { b.add(rbox(w * 0.8, 0.014, d * 0.5, 0.004), mat('#c8201a', 0.5), 0, y0 + h * 0.95, 0, 'headband'); const vis = b.pivot('visor', 0, y0 + h * 0.95, d * 0.2, { kind: 'hinge', axis: 'x', open_rad: -1.3, closed_rad: 0 }); b.add(rbox(w * 0.8, h * 0.8, 0.002, 0.002), mat('#cfe3ef', 0.03, 0), 0, -h * 0.4, d * 0.05, 'visor_panel', vis); return b.group; }
    if (source.id === 'safety_wear_ear_defenders') {
        for (const z of [-0.012,0.012]) {
            b.add(tube([[-0.083,0,z],[-0.083,0.055,z],[-0.055,0.092,z],[0,0.103,z],
                [0.055,0.092,z],[0.083,0.055,z],[0.083,0,z]],0.003),mat('steel'),0,0,0,'band');
        }
        b.add(tube([[-0.071,0.078,0],[-0.05,0.095,0],[0,0.105,0],[0.05,0.095,0],[0.071,0.078,0]],0.009),mat('rubber'),0,0,0,'padding').scale.z=2;
        for (const side of [-1,1]) {
            const cup = b.pivot(side>0 ? 'right_cup' : 'left_cup',side*0.081,0,0,{kind:'hinge',axis:'z',open_rad:-side*0.5,closed_rad:0});
            b.add(rbox(0.038,0.105,0.086,0.018),mat('#e89627'),-side*0.005,-0.043,0,'shell',cup);
            b.add(rbox(0.014,0.109,0.09,0.007),mat('abs_black'),-side*0.024,-0.043,0,'seal',cup);
            const pad = b.add(new THREE.TorusGeometry(0.036,0.01,12,40),mat('rubber'),-side*0.037,-0.043,0,'cushion',cup);
            pad.rotation.y=PI/2;
            pad.scale.y=1.2;
            b.add(cyl(0.009,0.009,0.038,24),mat('black_oxide'),0,0,0,'pivot',cup).rotation.z=PI/2;
        }
        return b.group;
    }
    if (n.includes('respirator')) { b.add(rbox(w * 0.5, h * 0.55, d * 0.4, 0.02), mat('#2c2e33', 0.5), 0, y0 + h * 0.4, 0, 'mask'); for (const s of [-1, 1]) b.add(cyl(0.03, 0.03, 0.03, 22), mat('#c8201a', 0.5), s * w * 0.2, y0 + h * 0.35, d * 0.25, 'cartridge').rotation.x = PI / 2; b.add(tube([[-w * 0.25, y0 + h * 0.5, 0], [-w * 0.3, y0 + h * 0.5, -d * 0.4], [w * 0.3, y0 + h * 0.5, -d * 0.4], [w * 0.25, y0 + h * 0.5, 0]], 0.003, 30), mat('#101214'), 0, 0, 0, 'strap'); return b.group; }
    if (n.includes('dust masks')) { for (let i = 0; i < 3; i++) b.add(new THREE.SphereGeometry(0.06, 16, 10, 0, PI * 2, 0, PI / 2), mat('#f2f2ee', 0.9), 0, y0 + 0.002 + i * 0.012, 0, 'mask_shell').scale.set(1, 0.4, 0.8); return b.group; }
    if (n.includes('gloves')) {
        for (const side of [-1,1]) {
            const hand = b.pivot(side>0 ? 'right_glove' : 'left_glove',0,0,side*0.061);
            const fabric = mat('#dda04a',0.85);
            const patch = mat('#443934',0.9);
            b.add(rbox(0.111,0.024,0.092,0.011),fabric,-0.01,0,0,'palm',hand);
            b.add(rbox(0.068,0.023,0.088,0.01),patch,-0.092,0,0,'cuff',hand);
            b.add(rbox(0.018,0.027,0.091,0.008),fabric,-0.066,0,0,'seam',hand);
            b.add(rbox(0.071,0.004,0.067,0.002),patch,-0.009,0.012,0,'reinforcement',hand);
            for (const [i,len] of [0.081,0.09,0.081,0.064].entries()) {
                const z = side*(1.5-i)*0.023;
                b.add(rbox(len,0.019,0.0215,0.009),fabric,0.034+len/2,0,z,'finger',hand);
                b.add(rbox(0.028,0.020,0.022,0.009),patch,0.021+len,0,z,'tip',hand);
            }
            b.add(tube([[-0.04,0,side*0.034],[-0.015,0.004,side*0.049],[0.028,0.006,side*0.074]],0.012),fabric,0,0,0,'thumb',hand);
            b.add(new THREE.SphereGeometry(0.0123,20,12),patch,0.028,0.006,side*0.074,'thumb_tip',hand);
        }
        return b.group;
    }
    b.add(extrude([[-w * 0.25, 0], [w * 0.25, 0], [w * 0.3, h * 0.8], [w * 0.1, h * 0.95], [-w * 0.1, h * 0.95], [-w * 0.3, h * 0.8]] as P2[], 0.004, 0.001), mat('#2a6ac8', 0.85), 0, y0, 0, 'apron');
    b.add(box(w * 0.3, h * 0.15, 0.006), mat('#2a6ac8', 0.85), 0, y0 + h * 0.3, 0.003, 'pocket');
    return b.group;
}

function safety_gear(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('extinguisher')) { const col = n.includes('co2') ? '#c8201a' : '#c8201a'; b.add(lathe([[0.0001, 0], [0.05, 0], [0.055, 0.02], [0.055, h * 0.7], [0.03, h * 0.82], [0.025, h * 0.86], [0.0001, h * 0.86]], 32), mat(col, 0.35, 0.3), 0, y0, 0, 'cylinder'); if (n.includes('co2')) b.add(tube([[0.04, y0 + h * 0.8, 0], [0.09, y0 + h * 0.6, 0.02], [0.08, y0 + h * 0.4, 0.0]], 0.008, 28), mat('#101214'), 0, 0, 0, 'horn_hose'); b.add(box(0.014, 0.012, 0.09), mat('black_oxide'), 0.03, y0 + h * 0.9, 0, 'handle'); const pin = b.pivot('safety_pin', 0, y0 + h * 0.92, 0.03, { kind: 'slide', axis: 'z', travel: 0.05 }); b.add(cyl(0.002, 0.002, 0.05, 8), mat('chrome'), 0, 0, 0, 'pin', pin).rotation.x = PI / 2; return b.group; }
    if (n.includes('blanket')) { b.add(rbox(w * 0.3, h * 0.35, d * 0.25, 0.006), mat('#c8201a', 0.5), 0, y0 + h * 0.18, 0, 'pouch'); const tab = b.pivot('pull_tab', 0, y0 + h * 0.2, d * 0.13, { kind: 'slide', axis: 'y', travel: -0.03 }); b.add(box(0.025, 0.05, 0.004), mat('#f2f2ee'), 0, 0, 0, 'tabs', tab); return b.group; }
    if (n.includes('smoke')) { b.add(cyl(0.055, 0.055, 0.03, 30), mat('#f2f2ee', 0.5), 0, y0 + 0.015, 0, 'detector'); b.add(cyl(0.01, 0.01, 0.002, 12), mat('led_green'), 0.03, y0 + 0.031, 0, 'led'); const tb = b.pivot('test_button', 0, y0 + 0.03, 0, { kind: 'press', axis: 'y', depth: 0.002 }); b.add(cyl(0.012, 0.012, 0.003, 16), mat('#f2f2ee', 0.5), 0, 0.0015, 0, 'button', tb); return b.group; }
    if (n.includes('first-aid')) { b.add(rbox(w * 0.5, h * 0.4, d * 0.2, 0.01), mat('#2a8a4a', 0.5), 0, y0 + h * 0.2, 0, 'case'); b.add(box(0.05, 0.015, 0.003), mat('#f2f2ee'), 0, y0 + h * 0.2, d * 0.101, 'cross_h'); b.add(box(0.015, 0.05, 0.003), mat('#f2f2ee'), 0, y0 + h * 0.2, d * 0.101, 'cross_v'); const lid = b.pivot('lid', 0, y0 + h * 0.4, -d * 0.1, { kind: 'hinge', axis: 'x', open_rad: -1.2, closed_rad: 0 }); b.add(rbox(w * 0.5, 0.008, d * 0.2, 0.003), mat('#2a8a4a', 0.5), 0, 0, d * 0.1, 'lid_panel', lid); return b.group; }
    if (n.includes('eye wash')) { b.add(rbox(w * 0.4, h * 0.3, d * 0.25, 0.01), mat('#2a8a4a', 0.5), 0, y0 + h * 0.2, 0, 'station'); for (const s of [-1, 1]) b.add(cyl(0.02, 0.025, 0.02, 16), mat('#e8e9ea'), s * 0.05, y0 + h * 0.37, 0.03, 'eye_cup'); const pad = b.pivot('push_paddle', 0, y0 + h * 0.2, d * 0.13, { kind: 'press', axis: 'z', depth: 0.006 }); b.add(box(0.05, 0.03, 0.004), mat('#2a8a4a'), 0, 0, 0.002, 'paddle', pad); return b.group; }
    if (n.includes('warning')) { for (let i = 0; i < 3; i++) { b.add(extrude([[0, 0.05], [0.045, -0.03], [-0.045, -0.03]] as P2[], 0.002, 0.003), mat('#e8c02a', 0.5), (i - 1) * 0.1, y0 + 0.001, 0, 'sign').rotation.x = -PI / 2; b.add(box(0.007, 0.002, 0.03), mat('#15171a'), (i - 1) * 0.1, y0 + 0.0035, 0.002, 'mark'); } return b.group; }
    const roll = b.pivot('tape_roll', 0, y0 + 0.04, 0, { kind: 'spin', axis: 'z', per_click_rad: 0.6 });
    b.add(lathe([[0.02, 0], [0.06, 0], [0.06, 0.05], [0.02, 0.05]], 40), mat('#e8c02a', 0.4), 0, 0, -0.025, 'tape', roll).rotation.x = PI / 2;
    for (let i = 0; i < 6; i++) b.add(box(0.02, 0.0004, 0.05), mat('#15171a'), 0.0, 0.0, 0.0, 'stripe', roll);
    return b.group;
}

function power_dist(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const n = source.name.toLowerCase();
    const y0 = -h / 2;
    if (n.includes('main power')) { b.add(rbox(w * 0.3, h * 0.9, d * 0.8, 0.006), mat('#e8c02a', 0.5), 0, y0 + h * 0.45, 0, 'enclosure'); const rot = b.pivot('rotary_switch', 0, y0 + h * 0.5, d * 0.4, { kind: 'detent', axis: 'z', steps: 2, step_rad: PI / 2 }); b.add(cyl(0.03, 0.03, 0.01, 24), mat('#c8201a', 0.4), 0, 0, 0.005, 'knob', rot).rotation.x = PI / 2; b.add(box(0.06, 0.012, 0.01), mat('#c8201a'), 0, 0, 0.012, 'handle', rot); return b.group; }
    if (n.includes('strip')) { b.add(rbox(w * 0.95, h * 0.5, d * 0.9, 0.006), mat('#f2f2ee', 0.5), 0, y0 + h * 0.25, 0, 'strip'); for (let i = 0; i < 6; i++) { b.add(rbox(0.04, 0.003, 0.04, 0.002), mat('#15171a'), -w * 0.38 + i * w * 0.15, y0 + h * 0.5, 0, 'socket'); b.add(box(0.004, 0.003, 0.012), mat('#2a2d33'), -w * 0.38 + i * w * 0.15 - 0.01, y0 + h * 0.5 + 0.002, 0, 'pin'); } const sw = b.pivot('rocker', w * 0.42, y0 + h * 0.5, 0, { kind: 'hinge', axis: 'z', open_rad: 0.25, closed_rad: -0.25 }); b.add(box(0.03, 0.006, 0.025), mat('#c8201a'), 0, 0.003, 0, 'rocker_cap', sw); return b.group; }
    if (n.includes('reel')) { const r = b.pivot('drum', 0, y0 + h * 0.5, 0, { kind: 'spin', axis: 'x', per_click_rad: 0.8 }); b.add(cyl(h * 0.4, h * 0.4, w * 0.5, 28), mat('#e8a02a', 0.5), 0, 0, 0, 'drum_body', r).rotation.z = PI / 2; for (const s of [-1, 1]) b.add(cyl(h * 0.48, h * 0.48, 0.006, 30), mat('#2c2e33'), s * w * 0.26, 0, 0, 'flange', r).rotation.z = PI / 2; b.add(rbox(0.04, h * 0.9, d * 0.5, 0.006), mat('#2c2e33'), w * 0.4, y0 + h * 0.45, 0, 'handle_frame'); b.add(tube([[w * 0.2, y0 + h * 0.3, 0], [w * 0.45, y0 + 0.01, d * 0.3], [w * 0.6, y0 + 0.003, d * 0.4]], 0.004, 30), mat('#e8a02a', 0.5), 0, 0, 0, 'cable'); return b.group; }
    b.add(rbox(w * 0.7, h * 0.9, d * 0.9, 0.008), mat('#2c2e33', 0.5), 0, y0 + h * 0.45, 0, 'ups');
    b.add(box(w * 0.2, 0.001, d * 0.2), mat('#2a3a2a'), 0, y0 + h * 0.91, 0, 'display');
    b.add(cyl(0.004, 0.004, 0.002, 12), mat('led_green'), w * 0.2, y0 + h * 0.91, 0, 'led');
    const bt = b.pivot('power_button', -w * 0.2, y0 + h * 0.91, 0, { kind: 'press', axis: 'y', depth: 0.002 }); b.add(cyl(0.008, 0.008, 0.003, 16), mat('#c8201a'), 0, 0.0015, 0, 'button', bt);
    return b.group;
}

export const SHOPFLOOR_RULES: ModelRule[] = [
    { name: 'power_tool', match: re(/^power_tool_/), build: power_tool, pose: { az: -30, el: 24, zoom: 1.0 } },
    { name: 'bench_gear', match: re(/^bench_gear_/), build: bench_gear, pose: { az: -30, el: 26 } },
    { name: 'safety_wear', match: re(/^safety_wear_/), build: safety_wear, pose: { az: -30, el: 28, zoom: 1.1 } },
    { name: 'safety_gear', match: re(/^safety_gear_/), build: safety_gear, pose: { az: -30, el: 24, zoom: 1.0 } },
    { name: 'power_dist', match: re(/^power_dist_/), build: power_dist, pose: { az: -30, el: 30, zoom: 1.1 } },
];
void has;
