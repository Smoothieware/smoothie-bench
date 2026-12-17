// External
import * as THREE from 'three';

// Ours
import { legend } from './legend';
import { PENDANT_BUTTONS } from '../../../workshop/pendant_map';
import { Builder, box, cyl, extrude, helix, lathe, mat, rbox, rrect, works } from './kit';
import type { ModelRule, ModelSource, Dims } from './types';

/** Grip texture: a ring of small ribs around a wheel rim. */
function ribbed_rim(b: Builder, parent: THREE.Object3D, radius: number, thickness: number, ribs: number, finish: THREE.Material): void {
    for (let i = 0; i < ribs; i++) {
        const a = (i / ribs) * Math.PI * 2;
        const rib = b.add(box(radius * 0.085, thickness, radius * 0.05), finish, Math.cos(a) * radius, 0, Math.sin(a) * radius, 'rib', parent);
        rib.rotation.y = -a;
    }
}

/** A rotary selector knob on a skirt: a pointer line and a dial of tick marks around it. */
function selector(b: Builder, x: number, z: number, top: number, radius: number, ticks: number, pointer: THREE.Material, name: string): void {
    const dial = b.pivot(name, x, top, z, { kind: 'detent', axis: 'y', steps: ticks, step_rad: -Math.PI * 1.5 / ticks });
    dial.rotation.y = Math.PI * 0.75;
    b.add(lathe([[radius * 1.05, 0], [radius * 1.05, radius * 0.5], [radius * 0.92, radius * 0.9], [radius * 0.82, radius * 1.1], [0.0001, radius * 1.1]]), mat('abs_black'), 0, 0, 0, `${name}_cap`, dial);
    const bar = b.add(box(radius * 0.16, radius * 0.16, radius * 0.9), pointer, 0, radius * 1.12, -radius * 0.45, `${name}_pointer`, dial);
    bar.rotation.y = 0;
    // fixed scale printed around the knob on the body (tick marks), not part of the dial
    for (let i = 0; i < ticks + 1; i++) {
        const a = -Math.PI * 0.75 + (i / ticks) * Math.PI * 1.5;
        const t = b.add(box(radius * 0.07, 0.0004, radius * 0.22), mat('white_plastic'), x + Math.sin(a) * radius * 1.45, top + 0.0002, z - Math.cos(a) * radius * 1.45, 'tick');
        t.rotation.y = -a;
    }
}

/** XHC WHB04B-4 style wired pendant: LCD, fifteen keys, two rotary selectors, a handwheel and a deadman switch. */
function build_whb04b(source: ModelSource, { w, h, d }: Dims): THREE.Group {
    const b = new Builder();
    const body_h = h * 0.62;
    const y0 = -h / 2;
    // two-part shell: a rounded back, a slimmer front plate with a lip, taller at the top end where the display is
    const shell = extrude(rrect(w, d * 0.96, w * 0.2, 8).map(([x, z]) => [x, z] as [number, number]), body_h, 0.002);
    shell.rotateX(-Math.PI / 2);
    b.add(shell, mat('abs_grey', 0.55), 0, y0 + body_h / 2, 0, 'body');
    const face_y = y0 + body_h;
    const plate = extrude(rrect(w * 0.93, d * 0.9, w * 0.17, 8), 0.004, 0.0008);
    plate.rotateX(-Math.PI / 2);
    b.add(plate, mat('abs_black', 0.4), 0, face_y + 0.002, 0, 'face');
    // LCD in a bezel
    const lcd_w = w * 0.78;
    const lcd_d = d * 0.11;
    const lcd_z = -d * 0.37;
    b.add(rbox(lcd_w + 0.004, 0.003, lcd_d + 0.004, 0.0015), mat('#14171b', 0.3), 0, face_y + 0.0045, lcd_z, 'lcd_bezel');
    b.add(rbox(lcd_w, 0.002, lcd_d, 0.001), mat('screen'), 0, face_y + 0.0062, lcd_z, 'display');
    // A disconnected pendant shows empty coordinate fields.
    for (const [i, axis] of ['X', 'Y', 'Z'].entries()) {
        b.add(legend(axis + '  --.---'), mat('#c3f6ed'), 0, face_y + 0.0073, lcd_z + (i - 1) * lcd_d * 0.31, 'reading').scale.set(0.0016, 1, 0.001);
    }
    const labels = ['RST', 'STOP', 'RUN', 'F+', 'F-', 'S+', 'S-', 'M-H', 'Z+', 'W-H', 'S/0', 'FN', 'Z-', 'CONT', 'STEP'];
    const key_w = w * 0.245;
    const key_d = d * 0.05;
    for (const [index, button] of PENDANT_BUTTONS.entries()) {
        const x = (index % 3 - 1) * w * 0.28;
        const z = (Math.floor(index / 3) * 0.061 - 0.269) * d;
        const colour = ['#d58a26', '#be2925', '#2a884e'][index] ?? (button.id === 'fn' ? '#2676af' : '#41464d');
        const key = b.add(rbox(key_w, 0.0042, key_d, 0.0014), mat(colour), x, face_y + 0.0062, z, button.id);
        works(key, { kind: 'press', axis: 'y', depth: 0.0018 });
        b.add(legend(labels[index]!), mat('paper'), 0, 0.00215, 0, 'legend', key).scale.setScalar(0.00094);
    }
    // selectors left and right of the wheel, wheel in the lower middle
    const wheel_z = d * 0.268;
    const wheel_r = Math.min(w * 0.36, d * 0.14);
    selector(b, -w * 0.31, d * 0.069, face_y + 0.004, w * 0.095, 7, mat('#d9a441'), 'feed_selector');
    selector(b, w * 0.31, d * 0.069, face_y + 0.004, w * 0.095, 6, mat('#d9a441'), 'axis_selector');
    // handwheel: a rim with ribs, a dished face, a finger dimple and a centre cap, on a collar
    b.add(lathe([[wheel_r * 1.12, 0], [wheel_r * 1.12, 0.003], [wheel_r * 0.98, 0.0035], [0.0001, 0.0035]]), mat('abs_black'), 0, face_y + 0.004, wheel_z, 'collar');
    const wheel = b.pivot('wheel', 0, face_y + 0.0075, wheel_z, { kind: 'spin', axis: 'y', per_click_rad: (Math.PI * 2) / 100 });
    b.add(lathe([[wheel_r, 0], [wheel_r, h * 0.2], [wheel_r * 0.96, h * 0.24], [wheel_r * 0.8, h * 0.25], [wheel_r * 0.78, h * 0.2], [wheel_r * 0.3, h * 0.17], [0.0001, h * 0.17]], 64), mat('#1d1f23', 0.35, 0.1), 0, 0, 0, 'wheel_body', wheel);
    ribbed_rim(b, wheel, wheel_r * 0.99, h * 0.18, 48, mat('#2b2e33', 0.6));
    b.add(cyl(wheel_r * 0.16, wheel_r * 0.16, 0.0025, 24), mat('chrome'), wheel_r * 0.55, h * 0.20, 0, 'finger_dimple', wheel);
    b.add(cyl(wheel_r * 0.2, wheel_r * 0.2, 0.002, 24), mat('chrome'), 0, h * 0.18, 0, 'wheel_cap', wheel);
    for (let i = 0; i < 100; ++i) {
        const angle = i * Math.PI / 50;
        const radius = wheel_r * 0.88;
        const tick = b.add(box(0.00036, 0.0003, i % 10 ? 0.0015 : 0.003), mat('paper'), radius * Math.sin(angle), h * 0.248, -radius * Math.cos(angle), 'graduation', wheel);
        tick.rotation.y = -angle;
    }
    // deadman enable switch on the long edge
    const enable = b.add(rbox(0.006, h * 0.3, d * 0.09, 0.002), mat('#d9a441', 0.5), w / 2 + 0.0004, y0 + body_h * 0.55, d * 0.1, 'enable_switch');
    works(enable, { kind: 'press', axis: 'x', depth: 0.003 });
    // cable gland at the top end and a coiled cable stub
    b.add(cyl(w * 0.075, w * 0.09, 0.012, 20), mat('abs_black'), 0, y0 + body_h * 0.5, -d / 2 + 0.003, 'gland').rotation.x = Math.PI / 2;
    const coil = b.add(helix(w * 0.045, 0.0016, Math.min(d * 0.045, 0.014), 6), mat('abs_black', 0.6), 0, y0 + body_h * 0.5, -d / 2, 'cable');
    coil.rotation.x = -Math.PI / 2;
    // magnets in the back and rubber feet so it lies steady
    for (const sx of [-1, 1]) for (const sz of [-1, 1]) b.add(cyl(0.004, 0.004, 0.0015, 12), mat('rubber'), sx * w * 0.32, y0 + 0.0006, sz * d * 0.4, 'foot');
    return b.group;
}

export const PENDANT_RULES: ModelRule[] = [
    { name: 'pendant_whb04b', match: s => s.id.startsWith('pendant_wired_pendant_whb04b'), build: build_whb04b, pose: { az: -28, el: 57, zoom: 1.05 } },
];

