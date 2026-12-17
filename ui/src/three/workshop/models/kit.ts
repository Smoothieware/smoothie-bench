// External
import * as THREE from 'three';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';

/** Millimetres to the room's metres. */
export const MM = 0.001;

/** What a part does when the player works it (see `mechanisms.ts`). */
export type Mechanism =
    | { kind: 'spin'; axis: 'x' | 'y' | 'z'; per_click_rad?: number; drives?: ReadonlyArray<Drive> }
    | { kind: 'hinge'; axis: 'x' | 'y' | 'z'; open_rad: number; closed_rad: number; is_open?: boolean; linkage?: string; release_only?: boolean }
    | { kind: 'slide'; axis: 'x' | 'y' | 'z'; travel: number; is_open?: boolean }
    | { kind: 'press'; axis: 'x' | 'y' | 'z'; depth: number; toggle_slide?: string }
    | { kind: 'detent'; axis: 'x' | 'y' | 'z'; steps: number; step_rad: number };

/** A part that follows a spinning one along an axis (a vise jaw on its screw): `per_rad` metres per radian, kept in [min, max]. */
export interface Drive { node: string; axis: 'x' | 'y' | 'z'; per_rad: number; min: number; max: number }

/** A flat description of how a model should be photographed. */
export interface Pose { az: number; el: number; zoom?: number }

const cache = new Map<string, THREE.Material>();

/** Surface finishes shared by every model, cached so a room of 200 things shares a few dozen materials. */
export type Finish =
    | 'steel' | 'chrome' | 'brass' | 'copper' | 'aluminium' | 'carbide' | 'black_oxide'
    | 'abs_black' | 'abs_grey' | 'rubber' | 'glass' | 'screen' | 'led_red' | 'led_green' | 'paper' | 'cardboard' | 'wood' | 'foam' | 'white_plastic';

const FINISH: Record<Finish, THREE.MeshStandardMaterialParameters> = {
    steel: { color: 0xb4b9bf, metalness: 0.9, roughness: 0.32 },
    chrome: { color: 0xe4e8ec, metalness: 1, roughness: 0.12 },
    brass: { color: 0xc9a24a, metalness: 0.9, roughness: 0.3 },
    copper: { color: 0xb86f4a, metalness: 0.9, roughness: 0.3 },
    aluminium: { color: 0xc6cacf, metalness: 0.85, roughness: 0.42 },
    carbide: { color: 0x6c6f74, metalness: 0.8, roughness: 0.35 },
    black_oxide: { color: 0x25272b, metalness: 0.7, roughness: 0.45 },
    abs_black: { color: 0x25272b, metalness: 0.05, roughness: 0.55 },
    abs_grey: { color: 0x5a5f66, metalness: 0.05, roughness: 0.55 },
    rubber: { color: 0x17181a, metalness: 0, roughness: 0.9 },
    glass: { color: 0x9ec7d8, metalness: 0, roughness: 0.05, transparent: true, opacity: 0.35 },
    screen: { color: 0x0a1218, emissive: 0x3a8fb0, emissiveIntensity: 0.9, metalness: 0, roughness: 0.2 },
    led_red: { color: 0xff3b2f, emissive: 0xff2010, emissiveIntensity: 1.2, roughness: 0.3 },
    led_green: { color: 0x3bd45a, emissive: 0x20c040, emissiveIntensity: 1.2, roughness: 0.3 },
    paper: { color: 0xf1ede2, metalness: 0, roughness: 0.95 },
    cardboard: { color: 0x9a6f43, metalness: 0, roughness: 0.9 },
    wood: { color: 0xb98a55, metalness: 0, roughness: 0.7 },
    foam: { color: 0x2d3035, metalness: 0, roughness: 1 },
    white_plastic: { color: 0xe8eaec, metalness: 0.02, roughness: 0.5 },
};

/** A cached material: a named finish, or a painted/plastic one from a `#rrggbb` colour. */
export function mat(finish: Finish | string, roughness = 0.5, metalness = 0.05): THREE.Material {
    const key = `${finish}:${roughness}:${metalness}`;
    let found = cache.get(key);
    if (found === undefined) {
        found = finish.startsWith('#')
            ? new THREE.MeshStandardMaterial({ color: new THREE.Color(finish), roughness, metalness })
            : new THREE.MeshStandardMaterial(FINISH[finish as Finish]);
        cache.set(key, found);
    }
    return found;
}

/** Rounded box: x width, y height, z depth, corner radius `r` in metres. */
export function rbox(w: number, h: number, d: number, r: number): THREE.BufferGeometry {
    return new RoundedBoxGeometry(w, h, d, 2, Math.max(0.0002, Math.min(r, w / 2 - 1e-4, h / 2 - 1e-4, d / 2 - 1e-4)));
}

/** Plain box: x width, y height, z depth (for small details where rounding is invisible). */
export function box(w: number, h: number, d: number): THREE.BufferGeometry {
    return new THREE.BoxGeometry(w, h, d);
}

/** Solid of revolution about +y from `[radius, y]` points (bottom to top). */
export function lathe(points: ReadonlyArray<readonly [number, number]>, segments = 40): THREE.BufferGeometry {
    return new THREE.LatheGeometry(points.map(([x, y]) => new THREE.Vector2(Math.max(x, 0.00001), y)), segments);
}

/** A cylinder along +y, optionally a frustum. */
export function cyl(r_top: number, r_bottom: number, h: number, segments = 32): THREE.BufferGeometry {
    return new THREE.CylinderGeometry(r_top, r_bottom, h, segments);
}

/** A closed 2D outline (x, y in metres) extruded `depth` along z and centred on z = 0, with an optional bevel. */
export function extrude(outline: ReadonlyArray<readonly [number, number]>, depth: number, bevel = 0): THREE.BufferGeometry {
    const shape = new THREE.Shape(outline.map(([x, y]) => new THREE.Vector2(x, y)));
    const geometry = new THREE.ExtrudeGeometry(shape, { depth: depth - bevel * 2, bevelEnabled: bevel > 0, bevelThickness: bevel, bevelSize: bevel, bevelSegments: 2, curveSegments: 12 });
    geometry.translate(0, 0, -(depth - bevel * 2) / 2);
    return geometry;
}

/** Rounded rectangle outline, for extrusions. */
export function rrect(w: number, h: number, r: number, steps = 6): Array<[number, number]> {
    const pts: Array<[number, number]> = [];
    const corners: Array<[number, number, number]> = [[w / 2 - r, h / 2 - r, 0], [-w / 2 + r, h / 2 - r, 90], [-w / 2 + r, -h / 2 + r, 180], [w / 2 - r, -h / 2 + r, 270]];
    for (const [cx, cy, a0] of corners) for (let i = 0; i <= steps; i++) {
        const a = ((a0 + (90 * i) / steps) * Math.PI) / 180;
        pts.push([cx + r * Math.cos(a), cy + r * Math.sin(a)]);
    }
    return pts;
}

/** A helix tube (a coiled cable or a spring) along +y. */
export function helix(radius: number, wire: number, length: number, turns: number): THREE.BufferGeometry {
    class Coil extends THREE.Curve<THREE.Vector3> {
        public constructor() { super(); }
        public override getPoint(t: number, target = new THREE.Vector3()): THREE.Vector3 {
            const a = t * turns * Math.PI * 2;
            return target.set(radius * Math.cos(a), t * length, radius * Math.sin(a));
        }
    }
    return new THREE.TubeGeometry(new Coil(), Math.round(turns * 16), wire, 8, false);
}

/** A tube along a list of points (a cable, a hose, a wire). */
export function tube(points: ReadonlyArray<readonly [number, number, number]>, radius: number, segments = 48): THREE.BufferGeometry {
    const curve = new THREE.CatmullRomCurve3(points.map(([x, y, z]) => new THREE.Vector3(x, y, z)));
    return new THREE.TubeGeometry(curve, segments, radius, 10, false);
}

/** Collects named parts into a group; every method returns the mesh so a caller can tag a mechanism on it. */
export class Builder {
    public readonly group = new THREE.Group();

    public add(geometry: THREE.BufferGeometry, material: THREE.Material, x = 0, y = 0, z = 0, name = 'part', parent: THREE.Object3D = this.group): THREE.Mesh {
        const mesh = new THREE.Mesh(geometry, material);
        mesh.position.set(x, y, z);
        mesh.name = name;
        parent.add(mesh);
        return mesh;
    }

    /** An empty pivot (for hinges and spinning parts) the parts are added to. */
    public pivot(name: string, x: number, y: number, z: number, mechanism?: Mechanism, parent: THREE.Object3D = this.group): THREE.Group {
        const pivot = new THREE.Group();
        pivot.name = name;
        pivot.position.set(x, y, z);
        if (mechanism !== undefined) pivot.userData['mech'] = mechanism;
        parent.add(pivot);
        return pivot;
    }
}

/** Tags a mesh or pivot as a working part. */
export function works(object: THREE.Object3D, mechanism: Mechanism): void {
    object.userData['mech'] = mechanism;
}

/** A keycap: a box whose top is narrower than its foot, centred on its footprint, resting on y = 0. */
export function keycap(w: number, h: number, d: number, taper = 0.8): THREE.BufferGeometry {
    const geometry = new THREE.BoxGeometry(w, h, d);
    const position = geometry.getAttribute('position');
    for (let i = 0; i < position.count; i++) {
        if (position.getY(i) > 0) { position.setX(i, position.getX(i) * taper); position.setZ(i, position.getZ(i) * taper); }
    }
    geometry.translate(0, h / 2, 0);
    geometry.computeVertexNormals();
    return geometry;
}

/** A thin lit panel with a bezel: used for monitors and screens. Faces +z, centred, thickness along z. */
export function screen_panel(b: Builder, w: number, h: number, thick: number, parent: THREE.Object3D, bezel = 0.008, name = 'screen'): void {
    b.add(rbox(w, h, thick, Math.min(0.004, thick * 0.4)), mat('abs_black', 0.45), 0, 0, 0, `${name}_shell`, parent);
    b.add(box(w - bezel * 2, h - bezel * 2, 0.0008), mat('screen'), 0, 0, thick / 2 + 0.0002, 'display', parent);
}

/** The shared per-size geometry cache, so a hundred identical keycaps share one buffer. */
const shared = new Map<string, THREE.BufferGeometry>();
export function cached(key: string, make: () => THREE.BufferGeometry): THREE.BufferGeometry {
    let found = shared.get(key);
    if (found === undefined) { found = make(); shared.set(key, found); }
    return found;
}
