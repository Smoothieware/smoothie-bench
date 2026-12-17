// External
import * as THREE from 'three';

// Ours
import { Rng, face_uv, flute_bump, flute_edge, plain_kraft, seed_of, shared, tape_texture } from './cardboard';
import type { TapeKind } from './cardboard';
import { carton_faces } from './faces';
import type { CartonLook } from './faces';
import { wood } from '../textures';

/**
 * A regular slotted carton as it really is: four walls, a bottom, two long outer flaps that meet in a seam along the
 * width (x) and two short inner flaps under them, the seam taped with 48 mm tape that folds down over both ends.
 * Heavy cartons are double wall and strapped with two plastic bands over corner protectors; a pallet carton stands on
 * a wooden pallet under a telescoping cap. Every moving piece is named so the opening can find and swing it.
 */

export const TAPE_W = 0.048;
/** Flap pivots, named after the side they are hinged on. */
export const FLAPS = ['flap:front', 'flap:back', 'flap:left', 'flap:right'] as const;
export type FlapName = typeof FLAPS[number];
/** How far an open flap swings (radians): just past vertical, hanging out over the side. */
export const FLAP_OPEN_RAD = 2.35;
export const PALLET_H = 0.144;

const edge_cache = new Map<string, THREE.Material>();
function shared_material(key: string, make: () => THREE.Material): THREE.Material {
    let found = edge_cache.get(key);
    if (found === undefined) { found = make(); found.userData.shared = true; edge_cache.set(key, found); }
    return found;
}

/** A kraft material: painted face when given, otherwise plain repeating kraft. Flutes show a little in the light. */
function kraft_material(map: THREE.Texture | null, tone: 'outer' | 'heavy' | 'inner', color = 0xffffff): THREE.MeshStandardMaterial {
    const material = new THREE.MeshStandardMaterial({ color: map === null ? (tone === 'inner' ? 0xf2e6d2 : 0xe6d3b8) : color, roughness: 0.93, metalness: 0, map: map ?? plain_kraft(tone) });
    const bump = flute_bump();
    if (bump !== null) { material.bumpMap = bump; material.bumpScale = 0.35; }
    return material;
}

function edge_material(double_wall: boolean): THREE.Material {
    return shared_material(`edge:${double_wall}`, () => new THREE.MeshStandardMaterial({ color: 0xffffff, roughness: 1, map: flute_edge(double_wall) }));
}

/** Plain kraft (inner liner) repeating every 15 cm. */
function inner_material(): THREE.Material {
    return shared_material('inner', () => {
        const material = kraft_material(null, 'inner');
        material.map = plain_kraft('inner');
        return material;
    });
}

function mesh(geometry: THREE.BufferGeometry, material: THREE.Material | THREE.Material[], name: string, x = 0, y = 0, z = 0): THREE.Mesh {
    const made = new THREE.Mesh(geometry, material);
    made.name = name;
    made.position.set(x, y, z);
    return made;
}

/** Scales the texture coordinates of a box face so a repeating texture tiles every `tile` metres along u. */
function tile_u(geometry: THREE.BufferGeometry, face: number, length: number, tile: number): void { face_uv(geometry, face, 0, length / tile, 0, 1); }

/** A wall `len` long, `hh` high, `t` thick: +z is its outside. */
function wall(len: number, hh: number, t: number, outer: THREE.Material, double_wall: boolean, name: string): THREE.Mesh {
    const geometry = new THREE.BoxGeometry(len, hh, t);
    tile_u(geometry, 2, len, 0.008);
    face_uv(geometry, 5, 0, len / 0.15, 0, hh / 0.15);
    const edge = edge_material(double_wall);
    return mesh(geometry, [edge, edge, edge, edge, outer, inner_material()], name);
}

export interface CartonParts {
    group: THREE.Group;
    /** Where the top of the closed flaps is, in the group (metres). */
    top_y: number;
    /** The height of the carton itself (less the pallet). */
    body_h: number;
    base_y: number;
}

/** Builds a closed, taped carton for `look`; size in mm as width, depth, height. */
export function build_carton(look: CartonLook): CartonParts {
    const [w, d, full_h] = look.size_mm.map(v => v / 1000) as [number, number, number];
    const rng = new Rng(seed_of(`${look.seed}:shape`));
    const heavy = look.style !== 'carton';
    const t = heavy ? 0.007 : 0.004;
    const on_pallet = look.style === 'pallet';
    const base_y = -full_h / 2 + (on_pallet ? PALLET_H : 0);
    const h = full_h - (on_pallet ? PALLET_H : 0);
    const cy = base_y + h / 2;
    const faces = carton_faces(look);
    const tone = heavy ? 'heavy' : 'outer';
    const group = new THREE.Group();
    group.name = 'visual:parcel';
    const carton = new THREE.Group();
    carton.name = 'carton';
    group.add(carton);
    // Walls and bottom.
    const hh = h - 2 * t;
    const sides: Array<[string, number, THREE.Texture | null, number, number, number]> = [
        ['wall:front', w, faces.front, 0, 0, d / 2 - t / 2],
        ['wall:back', w, faces.back, Math.PI, 0, -d / 2 + t / 2],
        ['wall:right', d - 2 * t, faces.right, Math.PI / 2, w / 2 - t / 2, 0],
        ['wall:left', d - 2 * t, faces.left, -Math.PI / 2, -w / 2 + t / 2, 0],
    ];
    for (const [name, len, map, yaw, x, z] of sides) {
        const part = wall(len, hh, t, kraft_material(map, tone), heavy, name);
        part.position.set(x, cy - t / 2, z);
        part.rotation.y = yaw;
        carton.add(part);
    }
    const bottom = new THREE.BoxGeometry(w, t, d);
    carton.add(mesh(bottom, [edge_material(heavy), edge_material(heavy), inner_material(), kraft_material(faces.bottom, tone), edge_material(heavy), edge_material(heavy)], 'bottom', 0, base_y + t / 2, 0));
    // Flaps: the inner (short) ones first, lower; then the outer ones meeting in the seam.
    const top_y = base_y + h;
    const flap_material = kraft_material(faces.top, tone);
    const gap = 0.0009;
    for (const [name, sign] of [['flap:front', 1], ['flap:back', -1]] as const) {
        const pivot = new THREE.Group();
        pivot.name = name;
        pivot.position.set(0, top_y - t, sign * d / 2);
        const depth = d / 2 - gap;
        const geometry = new THREE.BoxGeometry(w, t, depth);
        // Its share of the painted top: the front flap is the lower half of the canvas.
        face_uv(geometry, 2, 0, 1, sign > 0 ? 0 : 0.5 + gap / d, sign > 0 ? 0.5 - gap / d : 1);
        face_uv(geometry, 3, 0, w / 0.15, 0, depth / 0.15);
        tile_u(geometry, sign > 0 ? 5 : 4, w, 0.008);
        const edge = edge_material(heavy);
        const flap = mesh(geometry, [edge, edge, flap_material, inner_material(), edge, edge], `${name}:board`, 0, t / 2, -sign * depth / 2);
        pivot.add(flap);
        carton.add(pivot);
    }
    for (const [name, sign] of [['flap:right', 1], ['flap:left', -1]] as const) {
        const pivot = new THREE.Group();
        pivot.name = name;
        pivot.position.set(sign * (w / 2 - t), top_y - 2 * t, 0);
        const reach = Math.min(d / 2, w / 2 - t) - 0.004;
        const geometry = new THREE.BoxGeometry(reach, t, d - 2 * t - 0.002);
        face_uv(geometry, 2, 0, reach / 0.15, 0, d / 0.15);
        face_uv(geometry, 3, 0, reach / 0.15, 0, d / 0.15);
        const edge = edge_material(heavy);
        pivot.add(mesh(geometry, [edge, edge, inner_material(), inner_material(), edge, edge], `${name}:board`, -sign * reach / 2, t / 2, 0));
        carton.add(pivot);
    }
    if (look.style !== 'pallet') add_tape(carton, rng, w, d, top_y, t, heavy);
    else add_cap(carton, w, d, top_y, faces.top, tone);
    add_fill(carton, rng, look, w, d, top_y, t);
    if (heavy) add_straps(group, rng, w, d, full_h, base_y, h, on_pallet);
    if (on_pallet) group.add(build_pallet(w, d, -full_h / 2));
    return { group, top_y: look.style === 'pallet' ? top_y + 0.003 : top_y, body_h: h, base_y };
}

function tape_material(kind: TapeKind): THREE.Material {
    return shared_material(`tape:${kind}`, () => new THREE.MeshStandardMaterial({
        color: 0xffffff, map: tape_texture(kind), transparent: true, roughness: kind === 'paper' ? 0.8 : 0.22, metalness: 0,
        depthWrite: false, polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2,
    }));
}

/** A flat strip of tape `len` along x and `width` across, lying in the xz plane. */
function strip(len: number, width: number, material: THREE.Material, name: string): THREE.Mesh {
    const geometry = new THREE.PlaneGeometry(len, width).rotateX(-Math.PI / 2);
    const uv = geometry.getAttribute('uv') as THREE.BufferAttribute;
    for (let index = 0; index < uv.count; index += 1) uv.setX(index, uv.getX(index) * (len / 0.2));
    return mesh(geometry, material, name);
}

/** The seam tape: one half on each outer flap (so it goes with the flap once cut), and a tab down each end. */
function add_tape(carton: THREE.Group, rng: Rng, w: number, d: number, top_y: number, t: number, heavy: boolean): void {
    const kind: TapeKind = heavy ? rng.pick<TapeKind>(['brown', 'paper', 'brown']) : rng.pick<TapeKind>(['brown', 'clear', 'clear', 'fragile', 'brown']);
    const material = tape_material(kind);
    const tab = Math.min(0.07, (top_y - carton.position.y) * 0.25 + 0.03);
    for (const [name, sign] of [['flap:front', 1], ['flap:back', -1]] as const) {
        const pivot = carton.getObjectByName(name)!;
        const half = strip(w + 0.002, TAPE_W / 2, material, `tape:${name}`);
        half.position.set(0, t + 0.0004, -sign * (d / 2 - TAPE_W / 4));
        pivot.add(half);
    }
    for (const sign of [1, -1]) {
        const end = mesh(new THREE.PlaneGeometry(TAPE_W, tab), material, `tape:tab:${sign > 0 ? 'right' : 'left'}`, sign * (w / 2 + 0.0004), top_y - tab / 2 - 0.001, 0);
        end.rotation.y = sign * Math.PI / 2;
        carton.add(end);
    }
    // Somebody ran an extra strip along one flap, for no good reason.
    if (rng.chance(0.45)) {
        const sign = rng.chance(0.5) ? 1 : -1;
        const extra = strip(w * rng.range(0.3, 0.6), TAPE_W, material, 'tape:extra');
        extra.rotation.y = rng.range(-0.12, 0.12);
        const pivot = carton.getObjectByName(sign > 0 ? 'flap:front' : 'flap:back')!;
        extra.position.set(rng.range(-w * 0.15, w * 0.15), t + 0.0006, -sign * d * rng.range(0.1, 0.2));
        pivot.add(extra);
    }
}

/** A telescoping cap over the top of a pallet carton. */
function add_cap(carton: THREE.Group, w: number, d: number, top_y: number, top: THREE.Texture | null, tone: 'outer' | 'heavy'): void {
    const depth = 0.16;
    const geometry = new THREE.BoxGeometry(w + 0.012, depth, d + 0.012);
    // The sides tile the plain kraft in metres; the top keeps its painted face.
    for (const [face, along] of [[0, d], [1, d], [4, w], [5, w]] as const) face_uv(geometry, face, 0, along / 0.3, 0, depth / 0.3);
    const side = kraft_material(null, tone);
    const cap = mesh(geometry, [side, side, kraft_material(top, tone), inner_material(), side, side], 'cap', 0, top_y - depth / 2 + 0.003, 0);
    carton.add(cap);
}

/** What is packed under the flaps: crumpled paper, air pillows, or foam end caps and a bagged machine. */
function add_fill(carton: THREE.Group, rng: Rng, look: CartonLook, w: number, d: number, top_y: number, t: number): void {
    const fill = new THREE.Group();
    fill.name = 'fill';
    const inner_w = w - 2 * t - 0.006, inner_d = d - 2 * t - 0.006;
    if (look.style !== 'carton') {
        const foam = shared_material('foam', () => new THREE.MeshStandardMaterial({ color: 0xf1f1ec, roughness: 0.95 }));
        const block = Math.min(0.12, inner_w * 0.22);
        for (const sign of [1, -1]) fill.add(mesh(new THREE.BoxGeometry(block, 0.06, inner_d), foam, 'foam', sign * (inner_w / 2 - block / 2), top_y - 2 * t - 0.035, 0));
        const film = shared_material('film', () => new THREE.MeshStandardMaterial({ color: 0xbfd3e6, roughness: 0.25, transparent: true, opacity: 0.75 }));
        const bag = new THREE.Mesh(crumple(new Rng(rng.int(1, 1e9)), 2, 0.12), film);
        bag.scale.set(inner_w / 2 - block, 0.05, inner_d / 2 - 0.01);
        bag.position.set(0, top_y - 2 * t - 0.06, 0);
        fill.add(bag);
    } else {
        const pillows = rng.chance(0.35);
        const material = pillows
            ? shared_material('pillow', () => new THREE.MeshStandardMaterial({ color: 0xeef3f6, roughness: 0.2, transparent: true, opacity: 0.8 }))
            : shared_material('crumple', () => { const m = kraft_material(null, 'inner'); m.flatShading = true; return m; });
        const size = Math.max(0.035, Math.min(inner_w, inner_d) / 4);
        const count = Math.min(26, Math.ceil((inner_w * inner_d) / (size * size * 0.9)));
        for (let index = 0; index < count; index += 1) {
            const geometry = pillows ? new THREE.SphereGeometry(1, 14, 8) : crumple(new Rng(rng.int(1, 1e9)), 1, 0.32);
            const piece = new THREE.Mesh(geometry, material);
            piece.name = 'fill_piece';
            const s = size * rng.range(0.45, 0.62);
            piece.scale.set(s * (pillows ? 1.4 : 1), s * (pillows ? 0.55 : rng.range(0.55, 0.8)), s);
            piece.position.set(rng.range(-inner_w / 2 + s, inner_w / 2 - s), 0, rng.range(-inner_d / 2 + s, inner_d / 2 - s));
            piece.rotation.set(rng.range(0, 3), rng.range(0, 3), rng.range(0, 3));
            // Its highest point stays just under the closed flaps, so no paper shows through the cardboard.
            piece.updateMatrix();
            const reach = new THREE.Box3().setFromBufferAttribute(geometry.getAttribute('position') as THREE.BufferAttribute).applyMatrix4(piece.matrix).max.y;
            piece.position.y = top_y - 2 * t - 0.004 - reach - rng.range(0, 0.01);
            fill.add(piece);
        }
    }
    carton.add(fill);
}

/** A lumpy ball, like crumpled paper: a sphere pushed in and out at random. */
function crumple(rng: Rng, detail: number, amount: number): THREE.BufferGeometry {
    const geometry = new THREE.IcosahedronGeometry(1, detail);
    const position = geometry.getAttribute('position') as THREE.BufferAttribute;
    const moved = new Map<string, number>();
    for (let index = 0; index < position.count; index += 1) {
        const key = `${position.getX(index).toFixed(3)},${position.getY(index).toFixed(3)},${position.getZ(index).toFixed(3)}`;
        let scale = moved.get(key);
        if (scale === undefined) { scale = 1 - amount + rng.next() * amount * 1.6; moved.set(key, scale); }
        position.setXYZ(index, position.getX(index) * scale, position.getY(index) * scale, position.getZ(index) * scale);
    }
    geometry.computeVertexNormals();
    return geometry;
}

/** Two plastic bands round the carton (and its pallet) at a third of the width, over cardboard corner protectors. */
function add_straps(group: THREE.Group, rng: Rng, w: number, d: number, full_h: number, base_y: number, h: number, on_pallet: boolean): void {
    const colour = rng.pick([0x2a5db0, 0x1d1f22, 0xe9e6dc, 0x2a5db0]);
    const band = shared_material(`strap:${colour}`, () => new THREE.MeshStandardMaterial({ color: colour, roughness: 0.45, metalness: 0 }));
    const guard = shared_material('guard', () => kraft_material(null, 'heavy'));
    const steel = shared_material('seal', () => new THREE.MeshStandardMaterial({ color: 0xb9bec4, roughness: 0.35, metalness: 0.85 }));
    const top = base_y + h;
    const bottom = on_pallet ? -full_h / 2 + 0.03 : base_y;
    const lift = 0.0045;
    for (let index = 0; index < 2; index += 1) {
        const x = (index === 0 ? -1 : 1) * w * 0.3;
        const strap = new THREE.Group();
        strap.name = `strap:${index}`;
        strap.position.x = x;
        strap.add(mesh(new THREE.BoxGeometry(0.012, 0.0008, d + 2 * lift), band, `strap:${index}:top`, 0, top + lift, 0));
        for (const sign of [1, -1]) {
            const side = new THREE.Group();
            side.name = `strap:${index}:${sign > 0 ? 'front' : 'back'}`;
            side.position.set(0, bottom, sign * (d / 2 + lift));
            side.add(mesh(new THREE.BoxGeometry(0.012, top - bottom + lift, 0.0008), band, 'band', 0, (top - bottom + lift) / 2, 0));
            strap.add(side);
            // Corner protectors where the band turns over the top edge.
            const guard_part = new THREE.Group();
            guard_part.name = `strap:${index}:guard`;
            guard_part.add(mesh(new THREE.BoxGeometry(0.06, 0.003, 0.05), guard, 'guard', 0, top + 0.0015, sign * (d / 2 - 0.025)));
            guard_part.add(mesh(new THREE.BoxGeometry(0.06, 0.05, 0.003), guard, 'guard', 0, top - 0.025, sign * (d / 2 + 0.0015)));
            strap.add(guard_part);
        }
        strap.add(mesh(new THREE.BoxGeometry(0.012, 0.0008, d + 2 * lift), band, `strap:${index}:under`, 0, bottom - 0.0005, 0));
        strap.add(mesh(new THREE.BoxGeometry(0.016, 0.0025, 0.03), steel, `strap:${index}:seal`, 0, top + lift + 0.0012, d * rng.range(-0.2, 0.2)));
        group.add(strap);
    }
}

let pallet_wood: THREE.Material | null = null;

/** A plain four-way pallet: deck boards, blocks and bottom boards. */
function build_pallet(w: number, d: number, floor_y: number): THREE.Group {
    pallet_wood ??= (() => {
        const texture = shared(wood([206, 172, 120], 3));
        const material = new THREE.MeshStandardMaterial({ map: texture, roughness: 0.85 });
        material.userData.shared = true;
        return material;
    })();
    const pallet = new THREE.Group();
    pallet.name = 'pallet';
    const board = 0.022, block = PALLET_H - 2 * board;
    for (let index = 0; index < 5; index += 1) pallet.add(mesh(new THREE.BoxGeometry(w, board, d * 0.12), pallet_wood, 'deck', 0, floor_y + PALLET_H - board / 2, -d / 2 + d * 0.06 + index * (d * 0.88 / 4)));
    for (const x of [-1, 0, 1]) for (const z of [-1, 0, 1]) pallet.add(mesh(new THREE.BoxGeometry(0.14, block, 0.1), pallet_wood, 'block', x * (w / 2 - 0.07), floor_y + board + block / 2, z * (d / 2 - 0.05)));
    for (const z of [-1, 0, 1]) pallet.add(mesh(new THREE.BoxGeometry(w, board, 0.1), pallet_wood, 'runner', 0, floor_y + board / 2, z * (d / 2 - 0.05)));
    return pallet;
}
