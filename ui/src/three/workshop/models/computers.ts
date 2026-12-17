// External
import * as THREE from 'three';

// Ours
import { legend } from './legend';
import { Builder, box, cached, cyl, helix, keycap, lathe, mat, rbox, rrect, extrude, tube, works } from './kit';
import type { Dims, ModelRule, ModelSource } from './types';

const PI = Math.PI;

/** Laptop of the room's "shut size" box; the lid pivot named `lid` is driven by `laptop_lid.ts` (0 = open, PI/2 = shut). */
function build_laptop(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const rugged = source.id.includes('rugged');
    const thin = source.id.includes('thin');
    const base_h = Math.max(h * (rugged ? 0.5 : 0.62), 0.008);
    const lid_h = Math.max(h - base_h, 0.006);
    const y0 = -h / 2;
    const shell = rugged ? mat('#34383d', 0.6) : thin ? mat('aluminium', 0.4, 0.8) : mat('#2c3036', 0.45, 0.4);
    b.add(rbox(w, base_h, d, rugged ? 0.008 : 0.004), shell, 0, y0 + base_h / 2, 0, 'base');
    // keyboard well: dark insert with rows of keys, a touchpad below it
    const deck_y = y0 + base_h;
    const kw = w * 0.88, kd = d * 0.42, kz = -d * 0.2;
    b.add(box(kw, 0.0006, kd), mat('#15171a', 0.6), 0, deck_y, kz, 'key_well');
    const rows = 6, cols = 14;
    const cap = cached(`lk${Math.round(kw * 1000)}x${Math.round(kd * 1000)}`, () => keycap(kw / cols * 0.84, Math.min(0.0025, base_h * 0.3), kd / rows * 0.78));
    for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) {
        if (r === rows - 1 && c > 3 && c < 9) continue;
        b.add(cap, mat('#20232a', 0.55), -kw / 2 + (c + 0.5) * (kw / cols), deck_y, kz - kd / 2 + (r + 0.5) * (kd / rows), 'key');
    }
    b.add(rbox(kw / cols * 5, 0.003, kd / rows * 0.78, 0.0008), mat('#20232a', 0.55), 0, deck_y + 0.0012, kz - kd / 2 + (rows - 0.5) * (kd / rows), 'space');
    b.add(rbox(w * 0.3, 0.0008, d * 0.17, 0.003), mat('#1b1e22', 0.3, 0.2), 0, deck_y + 0.0003, d * 0.3, 'touchpad');
    if (rugged) for (const sx of [-1, 1]) for (const sz of [-1, 1]) b.add(cyl(0.011, 0.011, base_h * 0.9, 12), mat('rubber'), sx * (w / 2 - 0.006), y0 + base_h / 2, sz * (d / 2 - 0.006), 'bumper');
    // hinge barrel
    b.add(cyl(0.004, 0.004, w * 0.7, 12), mat('abs_black'), 0, deck_y + 0.003, -d / 2 + 0.004, 'hinge').rotation.z = PI / 2;
    // lid: panel with bezel, display, camera dot; shut size, built shut like the room expects
    const lid = b.pivot('lid', 0, deck_y + 0.003, -d / 2);
    const tall = d - 0.006;
    b.add(rbox(w, tall, Math.max(lid_h * 0.7, 0.006), rugged ? 0.008 : 0.003), shell, 0, tall / 2, Math.max(lid_h * 0.7, 0.006) / 2, 'screen', lid);
    b.add(box(w * 0.93, tall * 0.9, 0.0008), mat('screen'), 0, tall * 0.5, Math.max(lid_h * 0.7, 0.006) + 0.0003, 'display', lid);
    b.add(cyl(0.0015, 0.0015, 0.0008, 10), mat('led_green'), 0, tall * 0.96, Math.max(lid_h * 0.7, 0.006) + 0.0003, 'camera', lid).rotation.x = PI / 2;
    if (!thin) b.add(cyl(0.012, 0.012, 0.0008, 24), mat('chrome'), 0, tall * 0.5, -0.0004, 'logo', lid).rotation.x = PI / 2;
    lid.rotation.x = PI / 2;
    return b.group;
}

/** An all-in-one or a monitor with a mini PC: an always-standing screen on a neck, with its own lid pivot for the room's contract. */
function build_standing_pc(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    const mini = source.id.startsWith('pc_mini');
    const foot_h = 0.012;
    b.add(rbox(Math.min(w * 0.5, 0.26), foot_h, d, 0.004), mat('aluminium', 0.4, 0.8), 0, y0 + foot_h / 2, 0, 'foot');
    const neck_h = h * 0.2;
    b.add(rbox(0.04, neck_h, 0.02, 0.004), mat('aluminium', 0.4, 0.8), 0, y0 + foot_h + neck_h / 2, -d * 0.1, 'neck');
    const panel_h = h - foot_h - neck_h;
    const lid = b.pivot('lid', 0, y0 + foot_h + neck_h * 0.9, -d / 2 + 0.03);
    const thick = Math.min(d * 0.5, 0.025);
    b.add(rbox(w * (mini ? 0.62 : 1), panel_h, thick, 0.006), mat('#2b2f35', 0.4, 0.4), 0, panel_h / 2, thick / 2, 'screen', lid);
    b.add(box(w * (mini ? 0.58 : 0.95), panel_h * 0.92, 0.0008), mat('screen'), 0, panel_h / 2, thick + 0.0003, 'display', lid);
    if (mini) {
        b.add(rbox(w * 0.3, h * 0.14, d * 0.55, 0.005), mat('#2c3036', 0.45, 0.4), w * 0.34, y0 + h * 0.07, 0, 'mini_pc');
        b.add(box(w * 0.12, 0.002, d * 0.02), mat('led_green'), w * 0.34, y0 + h * 0.1, d * 0.28, 'power_led');
        b.add(rbox(w * 0.2, 0.008, d * 0.28, 0.003), mat('#20232a'), -w * 0.26, y0 + 0.004, d * 0.15, 'keyboard');
    }
    return b.group;
}

function build_wall_touchscreen(_s: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const lid = b.pivot('lid', 0, -h / 2, -d / 2);
    b.add(rbox(w, h, d, 0.004), mat('#24272c', 0.45, 0.4), 0, h / 2, d / 2, 'screen', lid);
    b.add(box(w * 0.94, h * 0.9, 0.0008), mat('screen'), 0, h / 2, d + 0.0003, 'display', lid);
    b.add(rbox(w * 0.2, 0.012, d * 1.4, 0.003), mat('abs_grey'), 0, h * 0.5, -d * 0.2, 'vesa_plate');
    return b.group;
}

function build_tablet_arm(_s: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    b.add(rbox(0.07, 0.018, 0.07, 0.003), mat('black_oxide', 0.4, 0.6), -w * 0.3, y0 + 0.009, d * 0.2, 'clamp_base');
    b.add(cyl(0.012, 0.014, h * 0.5, 16), mat('aluminium', 0.4, 0.8), -w * 0.3, y0 + 0.018 + h * 0.25, d * 0.2, 'post');
    const arm = b.pivot('arm', -w * 0.3, y0 + h * 0.52, d * 0.2, { kind: 'hinge', axis: 'y', open_rad: 0.6, closed_rad: 0 });
    b.add(rbox(w * 0.42, 0.02, 0.02, 0.005), mat('aluminium', 0.4, 0.8), w * 0.21, 0, 0, 'arm_beam', arm);
    b.add(cyl(0.014, 0.014, 0.026, 16), mat('chrome'), 0, 0, 0, 'elbow', arm);
    const head = b.pivot('head', w * 0.42, 0, 0, undefined, arm);
    b.add(cyl(0.014, 0.014, 0.026, 16), mat('chrome'), 0, 0, 0, 'wrist', head);
    const tw = Math.min(w * 0.5, 0.25), th = Math.min(h * 0.6, 0.19);
    b.add(rbox(tw, 0.009, th, 0.006), mat('#2b2f35', 0.4, 0.4), tw * 0.35, 0.005, 0, 'tablet', head);
    b.add(box(tw * 0.93, 0.0008, th * 0.9), mat('screen'), tw * 0.35, 0.0101, 0, 'display', head);
    return b.group;
}

function build_sbc_screen(_s: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    const pw = w * 0.8, ph = h * 0.5;
    b.add(rbox(w * 0.9, 0.006, d, 0.003), mat('#1c1f23'), 0, y0 + 0.003, 0, 'stand');
    const lid = b.pivot('lid', 0, y0 + 0.006, -d * 0.3);
    lid.rotation.x = -0.3;
    b.add(rbox(w, h * 0.95, 0.012, 0.004), mat('abs_black'), 0, h * 0.48, 0, 'screen', lid);
    b.add(box(w * 0.88, h * 0.78, 0.0008), mat('screen'), 0, h * 0.48, 0.0062, 'display', lid);
    b.add(box(pw * 0.55, 0.003, ph * 0.9), mat('#1f6b3a', 0.5), -w * 0.1, y0 + 0.0075, d * 0.2, 'board');
    b.add(box(0.018, 0.012, 0.014), mat('chrome'), w * 0.1, y0 + 0.012, d * 0.2, 'usb_port');
    return b.group;
}

/** Full-size keyboard: every key a separate pressable part, rows laid out in key units. */
function build_keyboard(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const numpad = source.id.includes('numpad');
    const y0 = -h / 2;
    // rows of key widths in units; negative = gap, 't' marks a tall (2 unit) key
    const full: Array<Array<number | string>> = [
        [1, -1, 1, 1, 1, 1, -0.5, 1, 1, 1, 1, -0.5, 1, 1, 1, 1, -0.25, 1, 1, 1, -0.25, -1.25],
        [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, -0.25, 1, 1, 1, -0.25, 1, 1, 1, 1],
        [1.5, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1.5, -0.25, 1, 1, 1, -0.25, 1, 1, 1, 't'],
        [1.75, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2.25, -0.25, -3, -0.25, 1, 1, 1, -1],
        [2.25, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2.75, -0.25, -1, 1, -1, -0.25, 1, 1, 1, 't'],
        [1.25, 1.25, 1.25, 6.25, 1.25, 1.25, 1.25, 1.25, -0.25, 1, 1, 1, -0.25, 2, 1],
    ];
    const pad: Array<Array<number | string>> = [
        [1, 1, 1, 1],
        [1, 1, 1, 1],
        [1, 1, 1, 't'],
        [1, 1, 1],
        [1, 1, 1, 't'],
        [2, 1],
    ];
    const layout = numpad ? pad : full;
    const rows = layout.length;
    const spans = layout.map(r => r.reduce<number>((sum, k) => sum + (typeof k === 'string' ? 1 : Math.abs(k)), 0));
    const units = Math.max(...spans);
    const u = Math.min(w / (units + 0.6), d / (rows + 0.9));
    const base_h = h * 0.55;
    // wedge-shaped case: back higher than front, like a real keyboard
    const case_geo = rbox(w, base_h, d, 0.005);
    b.add(case_geo, mat('#22252b', 0.5, 0.15), 0, y0 + base_h / 2, 0, 'case');
    b.add(rbox(w * 0.985, 0.002, d * 0.97, 0.003), mat('#15171a', 0.6), 0, y0 + base_h + 0.0005, 0, 'plate');
    const top = y0 + base_h;
    const cap_h = Math.min(h - base_h, 0.011);
    const cap_cache = (kw: number, kd: number): THREE.BufferGeometry => cached(`kb${kw.toFixed(4)}x${kd.toFixed(4)}x${cap_h.toFixed(4)}`, () => keycap(kw, cap_h, kd));
    const legends = numpad ? ['M1 M2 M3 M4', 'NUM / * -', '7 8 9 +', '4 5 6', '1 2 3 ENT', '0 .'] : [
        'ESC F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 PRT SCR PAU',
        '` 1 2 3 4 5 6 7 8 9 0 - = DEL INS HM PG NUM / * -',
        'TAB Q W E R T Y U I O P [ ] \\ DEL END PG 7 8 9 +',
        "CAP A S D F G H J K L ; ' ENTER 4 5 6",
        'SHIFT Z X C V B N M , . / SHIFT U 1 2 3 ENT',
        'CTL WIN ALT _ ALT WIN FN CTL L D R 0 .',
    ];
    const start_x = -(units * u) / 2;
    const top_z = -(rows * u + 0.004) / 2;
    layout.forEach((row, r) => {
        let x = start_x;
        const labels = legends[r]!.split(' ');
        row.forEach((k, i) => {
            if (typeof k === 'number' && k < 0) { x += -k * u; return; }
            const tall = k === 't';
            const kw = tall ? 1 : (k as number);
            const kd = tall ? 2 : 1;
            const cx = x + (kw * u) / 2;
            const cz = top_z + r * u + (kd * u) / 2 + (r > 0 ? 0.004 : 0) + (tall ? 0 : 0);
            const colour = (r === 0 && i === 0) ? '#a33a32' : (!numpad && r === 3 && kw > 2) || (!numpad && r === 1 && kw === 2) ? '#3b4048' : '#2d3138';
            const key = b.add(cap_cache(kw * u * 0.9, kd * u * 0.9 - 0.0005), mat(colour, 0.55), cx, top, cz - (tall ? 0 : 0), `key_${r}_${i}`);
            works(key, { kind: 'press', axis: 'y', depth: 0.0025 });
            const label = labels.shift();
            if (label && label !== '_') {
                const pitch = Math.min(u * 0.056, kw * u * 0.6 / (4 * label.length));
                b.add(legend(label), mat('paper'), 0, cap_h + 0.00005, 0, 'legend', key).scale.setScalar(pitch);
            }
            x += kw * u;
        });
    });
    // status LEDs and cable
    for (let i = 0; i < 3; i++) b.add(box(0.004, 0.0008, 0.0016), mat(i === 0 ? 'led_green' : 'abs_grey'), w * 0.1 + i * 0.012, top + 0.0012, -d / 2 + 0.003, 'led');
    b.add(tube([[0, y0 + base_h * 0.6, -d / 2], [0, y0 + base_h * 0.5, -d / 2 - 0.0], [0.0, y0 + 0.001, -d / 2]], 0.002, 6), mat('rubber'), 0, 0, 0, 'cable_stub');
    return b.group;
}

/** A mouse: an ergonomic dome, split buttons, a scroll wheel that spins, side buttons, a cable. */
function build_mouse(_s: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    // Split the front of a single continuous profile into two independent
    // switches. Keeping the parameter seams exact avoids a saw-tooth edge.
    const shell = mat('#323943', 0.32, 0.18);
    const seam = -0.015;
    const crown = (x: number, z: number): number => {
        const t = z / (d / 2);
        return h * (0.13 + 0.83 * Math.sqrt(Math.max(0, 1 - t*t)) * (1 + t * 0.24) * Math.cos(x * PI / 2));
    };
    for (const side of [-1, 0, 1]) {
        const front = side !== 0;
        const positions: number[] = [], indices: number[] = [];
        const rows = 36, cols = 32;
        for (let row = 0; row <= rows; row++) {
            const z = front ? -d/2 + (seam + d/2) * row/rows : seam + 0.0007 + (d/2 - seam - 0.0007) * row/rows;
            const radius = w/2 * Math.sqrt(Math.max(0, 1 - (2*z/d)**4)) * (0.94 + 0.06 * Math.sin(z/d * 8));
            for (let col = 0; col <= cols; col++) {
                const u = front ? (side < 0 ? -1 + col/cols : col/cols) : 2*col/cols - 1;
                const x = radius * Math.sin(u * PI/2);
                const slot = Math.abs(z + d * 0.234) < 0.0105 ? 0.0041 : 0.00045;
                positions.push(front ? x * (1 - slot / Math.max(radius, slot)) + side * slot : x, crown(u,z), z);
                if (row && col) {
                    const p = row*(cols+1)+col;
                    indices.push(p-cols-2,p-1,p, p-cols-2,p,p-cols-1);
                }
            }
        }
        const g = new THREE.BufferGeometry();
        g.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
        g.setIndex(indices);
        g.computeVertexNormals();
        const piece = b.add(g, front ? mat('#4e5764', 0.34) : shell, 0, y0, 0, front ? (side < 0 ? 'button_left' : 'button_right') : 'body');
        if (front) works(piece, { kind: 'press', axis: 'y', depth: 0.0012 });
    }
    const foot = lathe([[0,0],[0.92,0],[1,0.07],[1,0.16],[0,0.16]],64);
    foot.scale(w*0.461,h,d/2);
    b.add(foot, mat('rubber'), 0, y0, 0, 'base');
    const wheel = b.pivot('scroll_wheel', 0, y0 + crown(0, -d*0.234) - 0.003, -d*0.234, { kind: 'spin', axis: 'x', per_click_rad: PI/12 });
    b.add(cyl(0.009,0.009,0.007,32), mat('rubber'), 0,0,0,'tread',wheel).rotation.z = PI/2;
    for (let k = 0; k < 24; ++k) {
        const a = k * PI / 12;
        b.add(box(0.007,0.0007,0.0009), mat('#758291'), 0, 0.009*Math.cos(a), 0.009*Math.sin(a), 'rib', wheel).rotation.x = a;
    }
    for (const sign of [-1, 1]) {
        const key = b.add(rbox(0.004,0.004,0.015,0.0015), mat('#738095'), -w*0.447, y0+h*0.36, sign*0.0085, sign < 0 ? 'side_button_a' : 'side_button_b');
        works(key, { kind: 'press', axis: 'x', depth: -0.001 });
    }
    b.add(box(w * 0.5, 0.0008, d * 0.5), mat('#17181a'), 0, y0 + 0.0004, 0, 'sole');
    b.add(cyl(w * 0.06, w * 0.06, 0.0008, 12), mat('led_red'), 0, y0 + 0.0003, 0, 'sensor');
    b.add(tube([[0, y0 + h * 0.55, -d / 2 + 0.002], [0.01, y0 + h * 0.3, -d / 2 - 0.0], [0, y0 + 0.002, -d / 2]], 0.0016, 6), mat('rubber'), 0, 0, 0, 'cable_stub');
    return b.group;
}

function build_monitor_arm(_s: ModelSource, { w, h }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    b.add(rbox(0.09, 0.012, 0.09, 0.003), mat('black_oxide', 0.4, 0.6), -w * 0.35, y0 + 0.006, 0, 'clamp');
    b.add(cyl(0.017, 0.017, h * 0.55, 16), mat('aluminium', 0.4, 0.8), -w * 0.35, y0 + 0.012 + h * 0.275, 0, 'post');
    const arm = b.pivot('arm', -w * 0.35, y0 + h * 0.57, 0, { kind: 'hinge', axis: 'y', open_rad: 0.9, closed_rad: 0 });
    b.add(rbox(w * 0.35, 0.03, 0.03, 0.008), mat('#2a2d33', 0.5, 0.4), w * 0.17, 0, 0, 'upper_arm', arm);
    const fore = b.pivot('forearm', w * 0.35, 0, 0, undefined, arm);
    b.add(rbox(w * 0.32, 0.026, 0.026, 0.008), mat('#2a2d33', 0.5, 0.4), w * 0.15, 0, 0, 'forearm_beam', fore);
    b.add(cyl(0.02, 0.02, 0.05, 16), mat('chrome'), 0, 0, 0, 'knuckle', fore);
    b.add(rbox(0.1, 0.1, 0.012, 0.004), mat('abs_black'), w * 0.32, 0, 0, 'vesa', fore);
    return b.group;
}

function build_webcam(_s: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    b.add(lathe([[w * 0.4, 0], [w * 0.4, 0.008], [w * 0.14, 0.012], [0.008, 0.014]]), mat('abs_black'), 0, y0, 0, 'foot');
    b.add(cyl(0.006, 0.007, h * 0.7, 12), mat('chrome'), 0, y0 + h * 0.37, 0, 'stem');
    const head = b.pivot('head', 0, y0 + h * 0.78, 0, { kind: 'hinge', axis: 'x', open_rad: 0.25, closed_rad: -0.15 });
    b.add(rbox(w * 0.8, h * 0.2, d * 0.5, 0.01), mat('abs_black'), 0, 0, 0, 'camera_body', head);
    b.add(cyl(w * 0.18, w * 0.2, 0.012, 24), mat('#101214', 0.1), 0, 0, d * 0.25 + 0.004, 'lens', head).rotation.x = PI / 2;
    b.add(cyl(w * 0.08, w * 0.08, 0.002, 16), mat('glass'), 0, 0, d * 0.25 + 0.011, 'lens_glass', head).rotation.x = PI / 2;
    b.add(cyl(0.002, 0.002, 0.001, 8), mat('led_green'), w * 0.3, h * 0.06, d * 0.25 + 0.0005, 'led', head).rotation.x = PI / 2;
    return b.group;
}

function build_estop_box(_s: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    const box_h = h * 0.45;
    b.add(rbox(w, box_h, d, 0.008), mat('#e3b422', 0.5), 0, y0 + box_h / 2, 0, 'housing');
    b.add(cyl(w * 0.42, w * 0.42, 0.003, 32), mat('#c9a01a'), 0, y0 + box_h + 0.0005, 0, 'collar');
    const plunger = b.pivot('button', 0, y0 + box_h, 0, { kind: 'press', axis: 'y', depth: 0.012 });
    b.add(lathe([[w * 0.1, 0], [w * 0.26, 0.001], [w * 0.36, h * 0.12], [w * 0.4, h * 0.3], [w * 0.36, h * 0.5], [w * 0.2, h * 0.54], [0.0001, h * 0.55]], 40), mat('#c8201a', 0.3), 0, 0.004, 0, 'mushroom', plunger);
    b.add(box(w * 0.7, 0.0008, 0.012), mat('abs_black'), 0, y0 + box_h * 0.5, d / 2 + 0.0002, 'warning_plate').rotation.x = 0;
    b.add(tube([[w * 0.45, y0 + box_h * 0.3, 0], [w * 0.6, y0 + box_h * 0.3, 0.01], [w * 0.75, y0 + 0.004, 0.0]], 0.003, 6), mat('rubber'), 0, 0, 0, 'cable_stub');
    return b.group;
}

function build_foot_pedal(_s: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    b.add(rbox(w, h * 0.35, d, 0.006), mat('#2a2d33', 0.5, 0.4), 0, y0 + h * 0.175, 0, 'base');
    for (const sx of [-1, 1]) b.add(rbox(0.006, h * 0.65, d * 0.8, 0.002), mat('#2a2d33', 0.5, 0.4), sx * (w / 2 - 0.003), y0 + h * 0.5, -d * 0.05, 'guard');
    b.add(rbox(w * 0.9, h * 0.1, d * 0.12, 0.004), mat('#2a2d33'), 0, y0 + h * 0.8, -d * 0.4, 'back_guard');
    const pedal = b.pivot('pedal', 0, y0 + h * 0.35, -d * 0.35, { kind: 'hinge', axis: 'x', open_rad: 0, closed_rad: 0.32 });
    pedal.rotation.x = -0.12;
    b.add(rbox(w * 0.78, 0.012, d * 0.82, 0.005), mat('#c8201a', 0.45), 0, h * 0.14, d * 0.41, 'pedal_plate', pedal);
    for (let i = 0; i < 6; i++) b.add(box(w * 0.7, 0.0012, 0.003), mat('rubber'), 0, h * 0.14 + 0.007, d * 0.15 + i * d * 0.12, 'tread', pedal);
    b.add(tube([[0, y0 + h * 0.25, -d / 2], [0, y0 + h * 0.2, -d / 2 - 0.02], [0, y0 + 0.002, -d / 2 - 0.02]], 0.003, 6), mat('rubber'), 0, 0, 0, 'cable_stub');
    return b.group;
}

function build_usb(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    if (source.id.includes('usb_cable')) {
        b.add(tube([[-w * 0.45, y0 + 0.003, 0], [-w * 0.2, y0 + 0.003, d * 0.35], [w * 0.1, y0 + 0.003, -d * 0.35], [w * 0.4, y0 + 0.003, 0]], 0.0016, 40), mat('#1c1e22', 0.7), 0, 0, 0, 'cable');
        b.add(rbox(w * 0.14, h * 0.8, d * 0.28, 0.0015), mat('chrome'), -w * 0.45, y0 + h * 0.4, 0, 'plug_a');
        b.add(rbox(w * 0.1, h * 0.7, d * 0.3, 0.0015), mat('abs_black'), w * 0.42, y0 + h * 0.35, 0, 'plug_b');
    } else if (source.id.includes('sd_card_reader')) {
        b.add(rbox(w * 0.7, h, d * 0.9, 0.002), mat('#3b4048'), 0, y0 + h / 2, 0, 'body');
        b.add(box(w * 0.4, 0.0014, d * 0.1), mat('#0c0d0f'), w * 0.0, y0 + h * 0.55, d * 0.44, 'slot');
        b.add(rbox(w * 0.2, h * 0.7, d * 0.7, 0.001), mat('chrome'), -w * 0.45, y0 + h * 0.4, 0, 'usb_plug');
        b.add(box(0.003, 0.0006, 0.003), mat('led_green'), w * 0.2, y0 + h + 0.0003, 0, 'led');
    } else if (source.id.includes('sd_card')) {
        const outline: Array<[number, number]> = [[-0.012, -0.016], [0.012, -0.016], [0.012, 0.01], [0.009, 0.016], [-0.012, 0.016]];
        const body = extrude(outline, 0.0021, 0.0003);
        body.rotateX(-PI / 2);
        b.add(body, mat('#1d2a44', 0.45), 0, y0 + 0.0012, 0, 'card');
        for (let i = 0; i < 8; i++) b.add(box(0.0016, 0.0003, 0.005), mat('brass'), -0.0092 + i * 0.0027, y0 + 0.0027, -0.0105, 'contact');
        b.add(box(0.011, 0.0003, 0.008), mat('#d9dde2'), 0, y0 + 0.0027, 0.006, 'label');
    } else {
        b.add(rbox(w * 0.7, h * 0.95, d * 0.8, 0.002), mat('#25272b'), w * 0.1, y0 + h * 0.5, 0, 'body');
        b.add(rbox(w * 0.3, h * 0.6, d * 0.5, 0.001), mat('chrome'), -w * 0.4, y0 + h * 0.4, 0, 'plug');
        b.add(box(0.004, 0.0006, 0.004), mat('led_red'), w * 0.2, y0 + h * 0.97, 0, 'led');
        b.add(cyl(0.003, 0.003, d * 0.8, 10), mat('chrome'), w * 0.42, y0 + h * 0.5, 0, 'ring').rotation.x = PI / 2;
    }
    return b.group;
}

function build_network(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    if (source.id.includes('cable')) {
        b.add(tube([[-w * 0.3, y0 + 0.004, 0], [-w * 0.1, y0 + 0.004, d * 0.4], [w * 0.15, y0 + 0.004, -d * 0.4], [w * 0.3, y0 + 0.004, 0]], 0.0028, 48), mat('#3a6ab0', 0.6), 0, 0, 0, 'cable');
        for (const sx of [-1, 1]) {
            b.add(rbox(0.016, 0.014, 0.022, 0.002), mat('#cfd6dd', 0.2), sx * w * 0.32, y0 + 0.007, 0, 'rj45');
            b.add(rbox(0.012, 0.01, 0.01, 0.001), mat('#3a6ab0'), sx * w * 0.38, y0 + 0.006, 0, 'boot');
        }
    } else if (source.id.includes('switch')) {
        b.add(rbox(w, h, d, 0.004), mat('#2c3036', 0.45, 0.5), 0, y0 + h / 2, 0, 'case');
        for (let i = 0; i < 8; i++) {
            b.add(box(w * 0.07, h * 0.5, 0.002), mat('#0c0d0f'), -w * 0.4 + i * w * 0.115, y0 + h * 0.45, d / 2 + 0.0002, 'port');
            b.add(box(0.003, 0.002, 0.0012), mat(i % 3 === 0 ? 'led_green' : 'abs_grey'), -w * 0.4 + i * w * 0.115 - 0.004, y0 + h * 0.82, d / 2 + 0.0004, 'led');
        }
        b.add(cyl(0.004, 0.004, 0.003, 10), mat('led_green'), w * 0.42, y0 + h * 0.8, d / 2 + 0.001, 'power_led').rotation.x = PI / 2;
    } else {
        b.add(rbox(w * 0.7, h * 0.5, d * 0.55, 0.005), mat('#e8eaec', 0.4), 0, y0 + h * 0.3, 0, 'body');
        for (const sx of [-1, 1]) {
            const ant = b.pivot(sx < 0 ? 'antenna_left' : 'antenna_right', sx * w * 0.3, y0 + h * 0.5, -d * 0.2, { kind: 'hinge', axis: 'z', open_rad: 0, closed_rad: sx * 1.2 });
            b.add(cyl(0.004, 0.004, h * 0.9, 8), mat('abs_black'), 0, h * 0.45, 0, 'antenna', ant);
        }
        b.add(box(w * 0.4, 0.002, 0.002), mat('led_green'), 0, y0 + h * 0.4, d * 0.28, 'status');
    }
    return b.group;
}

function build_printer_office(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const y0 = -h / 2;
    const label = source.id.includes('label');
    b.add(rbox(w * (label ? 0.5 : 1), h * (label ? 0.7 : 0.55), d, 0.01), mat(label ? '#e6e8ea' : '#d6d9dd', 0.5), 0, y0 + h * (label ? 0.35 : 0.275), 0, 'body');
    if (label) {
        const lid = b.pivot('lid', 0, y0 + h * 0.7, -d * 0.2, { kind: 'hinge', axis: 'x', open_rad: -1.1, closed_rad: 0 });
        b.add(rbox(w * 0.5, 0.012, d * 0.7, 0.004), mat('#cfd3d8'), 0, 0.006, d * 0.35, 'cover', lid);
        b.add(rbox(w * 0.35, h * 0.1, 0.004, 0.001), mat('#14171a'), 0, y0 + h * 0.35, d / 2, 'label_exit');
        const roll = b.add(cyl(h * 0.2, h * 0.2, w * 0.25, 28), mat('white_plastic'), 0, y0 + h * 0.5, -d * 0.1, 'label_roll');
        roll.rotation.z = PI / 2;
        works(roll, { kind: 'spin', axis: 'x', per_click_rad: 0.4 });
    } else {
        b.add(rbox(w * 0.96, h * 0.4, d * 0.9, 0.008), mat('#c4c8cd'), 0, y0 + h * 0.75, 0, 'scanner_lid');
        const tray = b.pivot('tray', 0, y0 + h * 0.2, d / 2, { kind: 'slide', axis: 'z', travel: d * 0.25 });
        b.add(rbox(w * 0.8, 0.006, d * 0.4, 0.002), mat('#eceef0'), 0, 0, -d * 0.1, 'paper_tray', tray);
        b.add(box(w * 0.7, 0.002, d * 0.3), mat('paper'), 0, 0.005, -d * 0.1, 'paper', tray);
        b.add(box(w * 0.2, 0.002, 0.003), mat('led_green'), w * 0.3, y0 + h * 0.55, d / 2 + 0.0003, 'panel');
    }
    return b.group;
}

const id_is = (prefix: string) => (s: ModelSource): boolean => s.id === prefix || s.id.startsWith(`${prefix}_`);

export const COMPUTER_RULES: ModelRule[] = [
    { name: 'laptop', match: s => /^laptop(_|$)/.test(s.id), build: build_laptop, pose: { az: -32, el: 22, zoom: 1.1 } },
    { name: 'standing_pc', match: s => s.id === 'pc_mini_monitor' || s.id === 'pc_all_in_one', build: build_standing_pc },
    { name: 'wall_touchscreen', match: id_is('touchscreen_wall'), build: build_wall_touchscreen, pose: { az: -28, el: 14 } },
    { name: 'tablet_arm', match: id_is('tablet_arm'), build: build_tablet_arm, pose: { az: -30, el: 34 } },
    { name: 'sbc_screen', match: id_is('sbc_screen'), build: build_sbc_screen },
    { name: 'keyboard', match: s => s.id === 'desk_input_keyboard' || s.id === 'desk_input_numpad_macro_keys', build: build_keyboard, pose: { az: -20, el: 50, zoom: 1.1 } },
    { name: 'mouse', match: id_is('desk_input_mouse'), build: build_mouse, pose: { az: -135, el: 32, zoom: 1.05 } },
    { name: 'monitor_arm', match: id_is('desk_input_monitor_arm'), build: build_monitor_arm, pose: { az: -30, el: 38 } },
    { name: 'webcam', match: id_is('webcam_stand'), build: build_webcam },
    { name: 'estop_box', match: id_is('estop_box'), build: build_estop_box, pose: { az: -30, el: 30, zoom: 1.2 } },
    { name: 'foot_pedal', match: id_is('foot_pedal_hold'), build: build_foot_pedal, pose: { az: -32, el: 34, zoom: 1.2 } },
    { name: 'usb', match: id_is('usb_media'), build: build_usb, pose: { az: -30, el: 42, zoom: 1.8 } },
    { name: 'network', match: id_is('network_gear'), build: build_network, pose: { az: -30, el: 36, zoom: 1.3 } },
    { name: 'office_printer', match: id_is('printer_office'), build: build_printer_office },
];
void helix;
void rrect;
