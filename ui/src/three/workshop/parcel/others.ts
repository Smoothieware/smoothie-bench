// External
import * as THREE from 'three';

// Ours
import { Rng, canvas_of, plain_kraft, seed_of, shared } from './cardboard';
import { INK, barcode, place, shipping_label, weather, marker } from './decals';
import { face } from './faces';
import { CRATE_SCREWS } from '../../../workshop/unbox_plan';

/**
 * The parcels that are not cartons: a padded envelope with a red tear strip, a spiral-wound mailing tube with
 * white end caps, and a plywood sheet crate whose lid is screwed down round its edge. Moving parts are named for the
 * opening: `tear_strip`, `tear_tab`, `mouth`; `cap:right`; `lid`, `screw:N`.
 */

export interface OtherLook { seed: string; size_mm: readonly [number, number, number]; weight_kg: number; contents: string }

function mesh(geometry: THREE.BufferGeometry, material: THREE.Material | THREE.Material[], name: string, x = 0, y = 0, z = 0): THREE.Mesh {
    const made = new THREE.Mesh(geometry, material);
    made.name = name;
    made.position.set(x, y, z);
    return made;
}

const materials = new Map<string, THREE.Material>();
function once(key: string, make: () => THREE.Material): THREE.Material {
    let found = materials.get(key);
    if (found === undefined) { found = make(); found.userData.shared = true; materials.set(key, found); }
    return found;
}

const painted = new Map<string, THREE.Texture | null>();
function remember(key: string, make: () => THREE.Texture | null): THREE.Texture | null {
    if (painted.has(key)) return painted.get(key)!;
    const made = make();
    if (made !== null) shared(made);
    painted.set(key, made);
    if (painted.size > 24) { const [oldest, texture] = painted.entries().next().value as [string, THREE.Texture | null]; painted.delete(oldest); texture?.dispose(); }
    return made;
}

/** The tear strip runs across the envelope this far in from its right end (metres). */
export const TEAR_INSET = 0.035;

/** Height of the envelope's puffy top at (x, z), in its group. */
export function envelope_top(x: number, z: number, w: number, d: number, h: number): number {
    // Pinched flat at the sealed rim, padded and domed toward the middle.
    const xn = Math.min(1, Math.abs(x / (w / 2))), zn = Math.min(1, Math.abs(z / (d / 2)));
    return -h * 0.25 + h * 0.55 * Math.pow((1 - xn ** 4) * (1 - zn ** 4), 0.6);
}

/** A padded kraft mailer lying flat, label on top, tear strip across one end. */
export function build_envelope(look: OtherLook): THREE.Group {
    const [w, d, h] = look.size_mm.map(v => v / 1000) as [number, number, number];
    const rng = new Rng(seed_of(look.seed));
    const group = new THREE.Group();
    group.name = 'visual:parcel';
    const top = remember(`env:${look.seed}`, () => face(look.size_mm[0], look.size_mm[1], 'outer', 'y', (context, ppm) => {
        weather(context, new Rng(rng.int(1, 1e9)), look.size_mm[0], look.size_mm[1], ppm, 0.7);
        const [mw, md] = look.size_mm;
        place(context, ppm, mw * 0.42, md * 0.5, 90 + rng.range(-3, 3), () => { context.scale(0.95, 0.95); shipping_label(context, new Rng(rng.int(1, 1e9)), { tracking: `BL ${rng.int(1000, 9999)} ${rng.int(1000, 9999)}`, weight_kg: look.weight_kg, contents: look.contents, service: 'LETTERBOX' }); });
        place(context, ppm, mw * 0.08, md * 0.18, -90, () => { context.font = 'bold 9px Arial, sans-serif'; context.fillStyle = INK; context.textAlign = 'center'; context.fillText('PADDED MAILER', 0, 0); }, true);
        place(context, ppm, mw - TEAR_INSET * 1000 - 14, md * 0.5, -90, () => { context.font = 'bold 6px Arial, sans-serif'; context.fillStyle = 'rgba(180,30,25,0.9)'; context.textAlign = 'center'; context.fillText('PULL TAB TO OPEN  >>>', 0, 0); }, true);
        if (rng.chance(0.5)) place(context, ppm, mw * 0.12, md * 0.75, rng.range(-15, 15), () => marker(context, new Rng(rng.int(1, 1e9)), rng.pick(['B4', '2x', 'URGENT', 'BAY 2']), 16));
    }));
    const kraft = new THREE.MeshStandardMaterial({ color: 0xffffff, map: top ?? plain_kraft('outer'), roughness: 0.9 });
    const edge = once('env_edge', () => new THREE.MeshStandardMaterial({ color: 0xe6d3b8, roughness: 0.92, map: plain_kraft('outer') }));
    // Puffy body: the top follows envelope_top, so the labels and tear strip sit on it.
    const geometry = new THREE.BoxGeometry(w, h, d, 24, 1, 16);
    const position = geometry.getAttribute('position') as THREE.BufferAttribute;
    for (let index = 0; index < position.count; index += 1) {
        if (position.getY(index) > 0) position.setY(index, envelope_top(position.getX(index), position.getZ(index), w, d, h));
    }
    geometry.computeVertexNormals();
    group.add(mesh(geometry, [edge, edge, kraft, edge, edge, edge], 'body', 0, 0, 0));
    // The strip: red, 6 mm wide, running the full depth, with a tab sticking out at the front.
    const red = once('tear', () => new THREE.MeshStandardMaterial({ color: 0xc8211e, roughness: 0.55, polygonOffset: true, polygonOffsetFactor: -2 }));
    const strip_geometry = new THREE.BoxGeometry(0.006, 0.0008, d, 1, 1, 24);
    const strip_x = w / 2 - TEAR_INSET;
    const along = strip_geometry.getAttribute('position') as THREE.BufferAttribute;
    for (let index = 0; index < along.count; index += 1) along.setY(index, along.getY(index) + envelope_top(strip_x, along.getZ(index), w, d, h) + 0.0005);
    strip_geometry.computeVertexNormals();
    group.add(mesh(strip_geometry, red, 'tear_strip', strip_x, 0, 0));
    group.add(mesh(new THREE.BoxGeometry(0.014, 0.0012, 0.022), red, 'tear_tab', strip_x, envelope_top(strip_x, d / 2, w, d, h), d / 2 + 0.008));
    return group;
}

/** A spiral-wound tube along x with white end caps. */
export function build_tube(look: OtherLook): THREE.Group {
    const [w, d, h] = look.size_mm.map(v => v / 1000) as [number, number, number];
    const rng = new Rng(seed_of(look.seed));
    const r = Math.min(d, h) / 2;
    const group = new THREE.Group();
    group.name = 'visual:parcel';
    const wrap = remember(`tube:${look.seed}`, () => {
        const circumference = 2 * Math.PI * r * 1000;
        return face(look.size_mm[0] - 60, circumference, 'outer', 'x', (context, ppm) => {
            const [cw, ch] = [look.size_mm[0] - 60, circumference];
            // The spiral seams of the wound paper.
            context.strokeStyle = 'rgba(80,50,20,0.35)'; context.lineWidth = 1.2 * ppm;
            for (let x = -ch; x < cw; x += 70) { context.beginPath(); context.moveTo(x * ppm, 0); context.lineTo((x + ch) * ppm, ch * ppm); context.stroke(); }
            weather(context, new Rng(rng.int(1, 1e9)), cw, ch, ppm, 0.6);
            place(context, ppm, cw * 0.4, ch * 0.5, 0, () => { context.scale(0.7, 0.7); shipping_label(context, new Rng(rng.int(1, 1e9)), { tracking: `BL ${rng.int(1000, 9999)} ${rng.int(1000, 9999)}`, weight_kg: look.weight_kg, contents: look.contents, service: 'STANDARD' }); });
            place(context, ppm, cw * 0.75, ch * 0.5, 0, () => { context.font = 'bold 14px Arial, sans-serif'; context.fillStyle = INK; context.textAlign = 'center'; context.fillText('DO NOT BEND', 0, 0); }, true);
        });
    });
    const paper = new THREE.MeshStandardMaterial({ color: 0xffffff, map: wrap ?? plain_kraft('outer'), roughness: 0.85 });
    const body = mesh(new THREE.CylinderGeometry(r, r, w - 0.06, 40, 1, true).rotateZ(Math.PI / 2), paper, 'body');
    group.add(body);
    // The inside wall, seen down the open end once a cap is off.
    const lining = once('tube_lining', () => new THREE.MeshStandardMaterial({ color: 0x9a7650, map: plain_kraft('inner'), roughness: 0.95, side: THREE.BackSide }));
    group.add(mesh(new THREE.CylinderGeometry(r - 0.002, r - 0.002, w - 0.06, 40, 1, true).rotateZ(Math.PI / 2), lining, 'lining'));
    const white = once('cap', () => new THREE.MeshStandardMaterial({ color: 0xf2f2ee, roughness: 0.4 }));
    for (const sign of [1, -1]) {
        const cap = new THREE.Group();
        cap.name = `cap:${sign > 0 ? 'right' : 'left'}`;
        cap.position.x = sign * (w / 2 - 0.03);
        const shell = mesh(new THREE.CylinderGeometry(r + 0.003, r + 0.003, 0.034, 40).rotateZ(Math.PI / 2), white, 'cap_shell', sign * 0.012, 0, 0);
        cap.add(shell);
        const rim = mesh(new THREE.TorusGeometry(r + 0.002, 0.0025, 8, 40).rotateY(Math.PI / 2), white, 'cap_rim', sign * 0.028, 0, 0);
        cap.add(rim);
        // Grip ribs round the cap.
        for (let rib = 0; rib < 16; rib += 1) {
            const a = (rib / 16) * Math.PI * 2;
            cap.add(mesh(new THREE.BoxGeometry(0.026, 0.002, 0.003), white, 'cap_rib', sign * 0.012, Math.cos(a) * (r + 0.004), Math.sin(a) * (r + 0.004)));
        }
        group.add(cap);
    }
    return group;
}

/** Plywood with a few knots, as a canvas `w` by `h` mm, optionally stencilled. */
function plywood(w: number, h: number, seed: string, stencil: (context: CanvasRenderingContext2D, ppm: number) => void): THREE.Texture | null {
    const ppm = Math.min(1.6, 1024 / Math.max(w, h));
    const made = canvas_of(w * ppm, h * ppm);
    if (made === null) return null;
    const { canvas, context } = made;
    const rng = new Rng(seed_of(seed));
    context.fillStyle = 'rgb(214,178,126)';
    context.fillRect(0, 0, canvas.width, canvas.height);
    for (let line = 0; line < 260; line += 1) {
        const y = rng.range(0, canvas.height);
        context.strokeStyle = `rgba(${rng.chance(0.5) ? '120,80,40' : '240,210,160'},${rng.range(0.06, 0.2)})`;
        context.lineWidth = rng.range(0.5, 2.5);
        context.beginPath(); context.moveTo(0, y);
        context.bezierCurveTo(canvas.width * 0.3, y + rng.range(-10, 10), canvas.width * 0.7, y + rng.range(-10, 10), canvas.width, y + rng.range(-6, 6));
        context.stroke();
    }
    for (let knot = 0; knot < 4; knot += 1) {
        const x = rng.range(0, canvas.width), y = rng.range(0, canvas.height), s = rng.range(4, 10);
        context.fillStyle = 'rgba(110,65,25,0.55)';
        context.beginPath(); context.ellipse(x, y, s * 1.8, s, 0, 0, Math.PI * 2); context.fill();
    }
    stencil(context, ppm);
    const texture = new THREE.CanvasTexture(canvas);
    texture.colorSpace = THREE.SRGBColorSpace;
    return texture;
}

function stencil_text(context: CanvasRenderingContext2D, words: string, size: number): void {
    context.font = `bold ${size}px "Courier New", "Liberation Mono", monospace`;
    context.textAlign = 'center'; context.textBaseline = 'middle';
    context.fillStyle = 'rgba(25,22,20,0.82)';
    context.fillText(words, 0, 0);
}

/** Where the lid's screws sit, in lid coordinates (x, z), spaced along the long edges and one on each short edge. */
export function crate_screws(w: number, d: number): Array<[number, number]> {
    const along = (CRATE_SCREWS - 2) / 2;
    const spots: Array<[number, number]> = [];
    for (let index = 0; index < along; index += 1) {
        const x = -w / 2 + 0.06 + (index * (w - 0.12)) / (along - 1);
        spots.push([x, d / 2 - 0.022], [x, -d / 2 + 0.022]);
    }
    spots.push([w / 2 - 0.022, 0], [-w / 2 + 0.022, 0]);
    return spots;
}

/** A plywood crate with a screwed-down lid, stencilled on its sides. */
export function build_crate(look: OtherLook): THREE.Group {
    const [w, d, h] = look.size_mm.map(v => v / 1000) as [number, number, number];
    const group = new THREE.Group();
    group.name = 'visual:parcel';
    const ply = 0.012;
    const rng = new Rng(seed_of(look.seed));
    const side_map = remember(`crate:side:${look.seed}`, () => plywood(look.size_mm[0], look.size_mm[2], `${look.seed}:side`, (context, ppm) => {
        place(context, ppm, look.size_mm[0] * 0.5, look.size_mm[2] * 0.4, 0, () => stencil_text(context, 'SHEET STOCK - HANDLE WITH CARE', Math.min(36, look.size_mm[2] * 0.22)), true);
        place(context, ppm, look.size_mm[0] * 0.5, look.size_mm[2] * 0.75, 0, () => stencil_text(context, '^ THIS SIDE UP ^', Math.min(22, look.size_mm[2] * 0.14)), true);
        place(context, ppm, look.size_mm[0] * 0.9, look.size_mm[2] * 0.5, 0, () => { context.strokeStyle = 'rgba(25,22,20,0.8)'; context.lineWidth = 2; context.strokeRect(-24, -16, 48, 32); stencil_text(context, 'HT', 16); }, true);
    }));
    const lid_map = remember(`crate:lid:${look.seed}`, () => plywood(look.size_mm[0], look.size_mm[1], `${look.seed}:lid`, (context, ppm) => {
        place(context, ppm, look.size_mm[0] * 0.3, look.size_mm[1] * 0.5, rng.range(-3, 3), () => { context.scale(1.2, 1.2); shipping_label(context, new Rng(rng.int(1, 1e9)), { tracking: `BL ${rng.int(1000, 9999)} ${rng.int(1000, 9999)}`, weight_kg: look.weight_kg, contents: look.contents, service: 'FREIGHT' }); });
        place(context, ppm, look.size_mm[0] * 0.7, look.size_mm[1] * 0.5, 0, () => stencil_text(context, 'OPEN THIS END', 30), true);
        place(context, ppm, look.size_mm[0] * 0.55, look.size_mm[1] * 0.3, 0, () => barcode(context, new Rng(rng.int(1, 1e9)), -50, -10, 100, 20));
    }));
    const wood_side = new THREE.MeshStandardMaterial({ color: 0xffffff, map: side_map, roughness: 0.8 });
    const wood_plain = once('ply', () => new THREE.MeshStandardMaterial({ color: 0xd6b27e, roughness: 0.82 }));
    for (const sign of [1, -1]) {
        const long_side = mesh(new THREE.BoxGeometry(w, h - ply, ply), [wood_plain, wood_plain, wood_plain, wood_plain, wood_side, wood_side], 'wall', 0, -ply / 2, sign * (d / 2 - ply / 2));
        group.add(long_side);
        group.add(mesh(new THREE.BoxGeometry(ply, h - ply, d - 2 * ply), wood_plain, 'wall', sign * (w / 2 - ply / 2), -ply / 2, 0));
        // Battens across the ends.
        group.add(mesh(new THREE.BoxGeometry(0.02, h - ply, 0.07), wood_plain, 'batten', sign * (w / 2 + 0.008), -ply / 2, 0));
    }
    group.add(mesh(new THREE.BoxGeometry(w, ply, d), wood_plain, 'floor', 0, -h / 2 + ply / 2, 0));
    // Inside: the sheets, wrapped in film.
    const film = once('sheet_film', () => new THREE.MeshStandardMaterial({ color: 0xcfd8de, roughness: 0.3, metalness: 0.2, transparent: true, opacity: 0.85 }));
    group.add(mesh(new THREE.BoxGeometry(w - 0.08, h * 0.45, d - 0.08), film, 'sheets', 0, -h / 2 + ply + h * 0.225, 0));
    const lid = new THREE.Group();
    lid.name = 'lid';
    lid.position.y = h / 2 - ply / 2;
    lid.add(mesh(new THREE.BoxGeometry(w, ply, d), [wood_plain, wood_plain, new THREE.MeshStandardMaterial({ color: 0xffffff, map: lid_map, roughness: 0.8 }), wood_plain, wood_plain, wood_plain], 'lid_board'));
    const zinc = once('zinc', () => new THREE.MeshStandardMaterial({ color: 0xc4c8bf, roughness: 0.35, metalness: 0.9 }));
    const slot = once('slot', () => new THREE.MeshStandardMaterial({ color: 0x3a3c3e, roughness: 0.6, metalness: 0.5 }));
    crate_screws(w, d).forEach(([x, z], index) => {
        const screw = new THREE.Group();
        screw.name = `screw:${index}`;
        screw.position.set(x, ply / 2, z);
        screw.add(mesh(new THREE.CylinderGeometry(0.0055, 0.0045, 0.0022, 20), zinc, 'head', 0, 0.0011, 0));
        screw.add(mesh(new THREE.BoxGeometry(0.0075, 0.0008, 0.0012), slot, 'cross', 0, 0.0023, 0));
        screw.add(mesh(new THREE.BoxGeometry(0.0012, 0.0008, 0.0075), slot, 'cross', 0, 0.0023, 0));
        const thread = mesh(new THREE.CylinderGeometry(0.002, 0.0012, 0.035, 8), zinc, 'thread', 0, -0.0175, 0);
        screw.add(thread);
        lid.add(screw);
    });
    group.add(lid);
    return group;
}
