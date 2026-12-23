// External
import * as THREE from 'three';

// Ours
import { DIAL_WIDTH, PANEL_SIZE, keep_dials_only } from './operator_panel';
import { STACK_LIGHT_FOOT } from './stack_light';

/**
 * Where a machine's signal tower and operator box go. Nothing is placed by a size box: the model's own solid meshes are
 * probed with rays, so the tower stands on a surface that is really there (the highest flat top near the back corner, on the
 * frame or, when a bridge rises well above the frame, on the bridge, which then carries it) and the operator box is pressed
 * against a front-facing surface of the fixed frame, clear of everything in front of it.
 */

/** Names of the two mounted parts. */
export const TOWER = 'stack_light';
export const PANEL = 'control_panel';

const STANDOFF = 0.028;

interface Solid {
    mesh: THREE.Mesh;
    /** Item frame from mesh frame. */
    to_item: THREE.Matrix4;
    /** Outermost moving ancestor, with the number of moving ancestors; null depth 0 = fixed. */
    mover: THREE.Object3D | null;
    depth: number;
}

/** What the mount reports, for tests and for the scene. */
export interface Mounting {
    tower: { point: THREE.Vector3; on: 'frame' | 'bridge' | 'fallback' };
    panel: { point: THREE.Vector3; support: number; on: 'frame' | 'fallback'; standoff: number; face: Face | 'top'; scale: number; leg?: number; bracket?: number };
}

function is_skipped(node: THREE.Object3D, root: THREE.Object3D): boolean {
    for (let at: THREE.Object3D | null = node; at !== null && at !== root; at = at.parent) {
        if (!at.visible || at.name === 'label' || at.name === TOWER || at.name === PANEL) return true;
        if (at.name.startsWith('tool_tip:') || at.name.startsWith('probe_tip:') || at.name === 'part_frame') return true;
    }
    return false;
}

function solids_of(root: THREE.Object3D): Solid[] {
    root.updateMatrixWorld(true);
    const inverse = root.matrixWorld.clone().invert();
    const out: Solid[] = [];
    root.traverse(node => {
        if (!(node instanceof THREE.Mesh) || is_skipped(node, root)) return;
        const material = node.material as THREE.Material | THREE.Material[];
        if ([material].flat().some(m => m.transparent && m.opacity < 0.9)) return;
        let mover: THREE.Object3D | null = null;
        let depth = 0;
        for (let at: THREE.Object3D | null = node; at !== null && at !== root; at = at.parent) {
            if (at.userData['moving'] === true || at.userData['mech'] !== undefined) { depth += 1; mover = at; }
        }
        out.push({ mesh: node, to_item: inverse.clone().multiply(node.matrixWorld), mover, depth });
    });
    return out;
}

/** The item-frame box of a set of solids. */
function box_of(solids: readonly Solid[]): THREE.Box3 {
    const box = new THREE.Box3();
    for (const solid of solids) {
        solid.mesh.geometry.computeBoundingBox();
        box.union(solid.mesh.geometry.boundingBox!.clone().applyMatrix4(solid.to_item));
    }
    return box;
}

const CELL = 0.004;

/** A height field over two axes of the item frame, filled from triangles. */
class Field {
    public readonly value: Float32Array;
    public readonly owner: Int16Array;
    public readonly cols: number;
    public readonly rows: number;
    public constructor(public readonly min_a: number, public readonly min_b: number, size_a: number, size_b: number) {
        this.cols = Math.min(900, Math.ceil(size_a / CELL) + 1);
        this.rows = Math.min(900, Math.ceil(size_b / CELL) + 1);
        this.value = new Float32Array(this.cols * this.rows).fill(-Infinity);
        this.owner = new Int16Array(this.cols * this.rows).fill(-1);
    }

    public col(a: number): number { return Math.round((a - this.min_a) / CELL); }
    public row(b: number): number { return Math.round((b - this.min_b) / CELL); }
    public at(col: number, row: number): number { return col < 0 || row < 0 || col >= this.cols || row >= this.rows ? -Infinity : this.value[row * this.cols + col]!; }
    public owner_at(col: number, row: number): number { return col < 0 || row < 0 || col >= this.cols || row >= this.rows ? -1 : this.owner[row * this.cols + col]!; }

    /** Raises every cell the triangle's box covers to its highest corner (a conservative cover). */
    public cover(ta: number[], tb: number[], tv: number[]): void {
        const top = Math.max(tv[0]!, tv[1]!, tv[2]!);
        const [c0, c1] = [this.col(Math.min(...ta)), this.col(Math.max(...ta))];
        const [r0, r1] = [this.row(Math.min(...tb)), this.row(Math.max(...tb))];
        for (let r = Math.max(0, r0); r <= Math.min(this.rows - 1, r1); r += 1) for (let c = Math.max(0, c0); c <= Math.min(this.cols - 1, c1); c += 1) {
            const at = r * this.cols + c;
            if (top > this.value[at]!) this.value[at] = top;
        }
    }

    /** Raises the cells whose centre lies inside a flat triangle to its height, recording who owns it. */
    public fill(ta: number[], tb: number[], height: number, owner: number): void {
        const [c0, c1] = [this.col(Math.min(...ta)), this.col(Math.max(...ta))];
        const [r0, r1] = [this.row(Math.min(...tb)), this.row(Math.max(...tb))];
        const area = (ta[1]! - ta[0]!) * (tb[2]! - tb[0]!) - (ta[2]! - ta[0]!) * (tb[1]! - tb[0]!);
        for (let r = Math.max(0, r0); r <= Math.min(this.rows - 1, r1); r += 1) for (let c = Math.max(0, c0); c <= Math.min(this.cols - 1, c1); c += 1) {
            const a = this.min_a + c * CELL;
            const b = this.min_b + r * CELL;
            const w0 = ((ta[1]! - a) * (tb[2]! - b) - (ta[2]! - a) * (tb[1]! - b)) * Math.sign(area);
            const w1 = ((ta[2]! - a) * (tb[0]! - b) - (ta[0]! - a) * (tb[2]! - b)) * Math.sign(area);
            const w2 = ((ta[0]! - a) * (tb[1]! - b) - (ta[1]! - a) * (tb[0]! - b)) * Math.sign(area);
            const tiny = Math.abs(area) < CELL * CELL;
            if (!tiny && (w0 < 0 || w1 < 0 || w2 < 0)) continue;
            const at = r * this.cols + c;
            if (height > this.value[at]!) { this.value[at] = height; this.owner[at] = owner; }
        }
    }
}

/** Visits every triangle of a solid in the item frame: three corner points as flat arrays. */
function each_triangle(solid: Solid, visit: (x: number[], y: number[], z: number[]) => void): void {
    const geometry = solid.mesh.geometry as THREE.BufferGeometry;
    const position = geometry.getAttribute('position');
    const index = geometry.index;
    const count = index === null ? position.count : index.count;
    const corner = new THREE.Vector3();
    const x = [0, 0, 0];
    const y = [0, 0, 0];
    const z = [0, 0, 0];
    for (let first = 0; first + 2 < count; first += 3) {
        for (let k = 0; k < 3; k += 1) {
            corner.fromBufferAttribute(position, index === null ? first + k : index.getX(first + k)).applyMatrix4(solid.to_item);
            x[k] = corner.x; y[k] = corner.y; z[k] = corner.z;
        }
        visit(x, y, z);
    }
}

/** The unit normal of a triangle (counter-clockwise outward). */
function normal_of(x: number[], y: number[], z: number[]): [number, number, number] {
    const [ux, uy, uz] = [x[1]! - x[0]!, y[1]! - y[0]!, z[1]! - z[0]!];
    const [vx, vy, vz] = [x[2]! - x[0]!, y[2]! - y[0]!, z[2]! - z[0]!];
    const n: [number, number, number] = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
    const length = Math.hypot(...n) || 1;
    return [n[0] / length, n[1] / length, n[2] / length];
}

/** Whether a moving part is a bridge: one moving level, spanning most of the machine's width or depth. */
function top_of(all: readonly Solid[], mover: THREE.Object3D): number {
    return box_of(all.filter(other => other.mover === mover)).max.y;
}

function bridge_ids(all: readonly Solid[], size: THREE.Vector3, level: number): Map<THREE.Object3D, number> {
    const bridges = new Map<THREE.Object3D, number>();
    for (const solid of all) {
        if (solid.mover === null || solid.depth !== 1 || bridges.has(solid.mover)) continue;
        const mine = box_of(all.filter(other => other.mover === solid.mover)).getSize(new THREE.Vector3());
        // A bridge spans the machine and rises high: a moving table spans it too but sits low.
        if ((mine.x >= 0.6 * size.x || mine.z >= 0.6 * size.z) && top_of(all, solid.mover) >= level) bridges.set(solid.mover, bridges.size + 1);
    }
    return bridges;
}

interface TowerSpot { point: THREE.Vector3; on: 'frame' | 'bridge' | 'fallback'; mover: THREE.Object3D | null }

function find_tower(all: readonly Solid[], box: THREE.Box3, scale: number): TowerSpot {
    const size = box.getSize(new THREE.Vector3());
    const bridges = bridge_ids(all, size, box.min.y + 0.55 * size.y);
    const flat = new Field(box.min.x, box.min.z, size.x, size.z);
    const cover = new Field(box.min.x, box.min.z, size.x, size.z);
    for (const solid of all) {
        const owner = solid.depth === 0 ? 0 : solid.mover !== null && solid.depth === 1 ? bridges.get(solid.mover) ?? -1 : -1;
        each_triangle(solid, (x, y, z) => {
            cover.cover(x, z, y);
            if (owner >= 0 && normal_of(x, y, z)[1] > 0.95) flat.fill(x, z, (y[0]! + y[1]! + y[2]!) / 3, owner);
        });
    }
    const fixed_top = box_of(all.filter(solid => solid.depth === 0)).max.y;
    const foot = Math.ceil((STACK_LIGHT_FOOT * scale) / CELL);
    const margin = 3;
    let best: { score: number; col: number; row: number; height: number; owner: number } | null = null;
    for (let row = foot + margin; row < flat.rows - foot - margin; row += 1) for (let col = foot + margin; col < flat.cols - foot - margin; col += 1) {
        const height = flat.at(col, row);
        if (height === -Infinity) continue;
        const owner = flat.owner_at(col, row);
        // A tower that travels on a bridge must clear every fixed part along the whole travel: nothing fixed may stand higher.
        if (owner > 0 && fixed_top > height + 0.003) continue;
        let ok = true;
        let flat_cells = 0;
        let cells = 0;
        // The foot plate lies mostly on one flat top of one part (an extrusion's T-slots leave gaps), with nothing higher in its column.
        for (let dr = -foot - margin; dr <= foot + margin && ok; dr += 2) for (let dc = -foot - margin; dc <= foot + margin; dc += 2) {
            const inside = Math.abs(dr) <= foot && Math.abs(dc) <= foot;
            if (inside) {
                cells += 1;
                if (Math.abs(flat.at(col + dc, row + dr) - height) <= 0.003 && flat.owner_at(col + dc, row + dr) === owner) flat_cells += 1;
            }
            if (cover.at(col + dc, row + dr) > height + 0.006) { ok = false; break; }
        }
        if (ok && flat_cells < 0.4 * cells) ok = false;
        if (!ok) continue;
        const x = flat.min_a + col * CELL;
        const z = flat.min_b + row * CELL;
        // Rear-right corner preferred, as high as the machine allows; a bridge only when it is much higher.
        const corner = Math.hypot((box.max.x - x) / size.x, (z - box.min.z) / size.z);
        // Crowding: tall things within 4 cm of the foot (a blower, a motor) make a cramped spot.
        let near = 0;
        let looked = 0;
        for (let dr = -foot - 10; dr <= foot + 10; dr += 3) for (let dc = -foot - 10; dc <= foot + 10; dc += 3) {
            looked += 1;
            if (cover.at(col + dc, row + dr) > height + 0.02) near += 1;
        }
        const score = (height - box.min.y) / size.y - 0.3 * corner - (owner > 0 ? 0.12 : 0) - 0.5 * (near / looked);
        if (best === null || score > best.score) best = { score, col, row, height, owner };
    }
    if (best === null) return { point: new THREE.Vector3(box.max.x - 0.04, box.max.y, box.min.z + 0.04), on: 'fallback', mover: null };
    const mover = [...bridges].find(([, id]) => id === best.owner)?.[0] ?? null;
    return { point: new THREE.Vector3(flat.min_a + best.col * CELL, best.height, flat.min_b + best.row * CELL), on: best.owner > 0 ? 'bridge' : 'frame', mover };
}

type Face = 'front' | 'right';

/** The best spot for the operator box on one face of the machine, or null when that face has no usable surface. */
function find_panel_on(all: readonly Solid[], box: THREE.Box3, scale: number, face: Face): (Omit<Mounting['panel'], 'scale'> & { score: number }) | null {
    const fixed_box = box_of(all.filter(solid => solid.depth === 0));
    const size = box.getSize(new THREE.Vector3());
    const is_front = face === 'front';
    const [min_a, size_a] = is_front ? [box.min.x, size.x] : [box.min.z, size.z];
    const [max_v, size_v] = is_front ? [box.max.z, size.z] : [box.max.x, size.x];
    const w = PANEL_SIZE.w * scale;
    const h = PANEL_SIZE.h * scale;
    const y_size = fixed_box.max.y - fixed_box.min.y;
    // A view of that face: a across, y up, the value is how far out (z or x) the surface is.
    const flat = new Field(min_a, fixed_box.min.y, size_a, y_size);
    const cover = new Field(min_a, fixed_box.min.y, size_a, y_size);
    for (const solid of all) {
        const is_fixed = solid.depth === 0;
        each_triangle(solid, (x, y, z) => {
            const [a, v] = is_front ? [x, z] : [z, x];
            cover.cover(a, y, v);
            if (is_fixed && normal_of(x, y, z)[is_front ? 2 : 0] > 0.95) flat.fill(a, y, (v[0]! + v[1]! + v[2]!) / 3, 0);
        });
    }
    const half_w = Math.ceil((w / 2) / CELL);
    const half_h = Math.ceil((h / 2) / CELL);
    const probes = [[0, 0], [1, 1], [1, -1], [-1, 1], [-1, -1]] as const;
    let best: { score: number; col: number; row: number; v: number; support: number } | null = null;
    const y_target = 0.55;
    for (let row = half_h; row < flat.rows - half_h; row += 1) for (let col = half_w; col < flat.cols - half_w; col += 1) {
        const v = flat.at(col, row);
        // Only surfaces on the outside of the machine: not a back wall seen through an open frame.
        if (v === -Infinity || v < max_v - Math.max(0.03, 0.12 * size_v)) continue;
        let support = 0;
        for (const [dx, dy] of probes) if (Math.abs(flat.at(col + dx * Math.round(half_w * 0.9), row + dy * Math.round(half_h * 0.9)) - v) < 0.004) support += 1;
        // The box needs clear air in front of its whole face: nothing of the machine stands proud of the surface.
        let clear = true;
        for (let dr = -half_h; dr <= half_h && clear; dr += 2) for (let dc = -half_w; dc <= half_w; dc += 2) {
            if (cover.at(col + dc, row + dr) > v + 0.0015) { clear = false; break; }
        }
        if (!clear) continue;
        const a = flat.min_a + col * CELL;
        const y = flat.min_b + row * CELL;
        const score = support * 10 + 2 * ((v - (is_front ? box.min.z : box.min.x)) / size_v) - Math.abs((y - fixed_box.min.y) / Math.max(y_size, 1e-6) - y_target) + 0.3 * ((a - min_a) / size_a);
        if (best === null || score > best.score) best = { score, col, row, v, support };
    }
    if (best === null) return null;
    // On a thin post or rail the box does not lie flat: it is held off the surface on a block bolted to it.
    const standoff = best.support >= 3 ? 0 : STANDOFF * scale;
    const a = flat.min_a + best.col * CELL;
    const y = flat.min_b + best.row * CELL;
    const point = is_front ? new THREE.Vector3(a, y, best.v + standoff) : new THREE.Vector3(best.v + standoff, y, a);
    return { point, support: best.support, on: 'frame', standoff, face, score: best.score + (is_front ? 3 : 0) };
}

const CONSOLE_TILT = Math.PI / 4;

/** A console: the box tilted back and resting on a wide flat top of the fixed frame (a base plate or table), near its front edge. */
function find_console(all: readonly Solid[], box: THREE.Box3, scale: number, avoid: THREE.Vector3 | null): Mounting['panel'] | null {
    const size = box.getSize(new THREE.Vector3());
    const flat = new Field(box.min.x, box.min.z, size.x, size.z);
    const cover = new Field(box.min.x, box.min.z, size.x, size.z);
    for (const solid of all) each_triangle(solid, (x, y, z) => {
        cover.cover(x, z, y);
        if (solid.depth === 0 && normal_of(x, y, z)[1] > 0.95) flat.fill(x, z, (y[0]! + y[1]! + y[2]!) / 3, 0);
    });
    const w = PANEL_SIZE.w * scale;
    const depth = PANEL_SIZE.h * scale * Math.sin(CONSOLE_TILT) + PANEL_SIZE.d * scale * Math.cos(CONSOLE_TILT);
    const half_w = Math.ceil((w / 2) / CELL);
    const half_d = Math.ceil((depth / 2) / CELL);
    let best: { score: number; col: number; row: number; height: number } | null = null;
    for (let row = half_d; row < flat.rows - half_d; row += 1) for (let col = half_w; col < flat.cols - half_w; col += 1) {
        const height = flat.at(col, row);
        if (height === -Infinity || height > box.min.y + 0.6 * size.y) continue;
        // Keep the tower's foot clear of the console.
        if (avoid !== null && Math.abs(flat.min_a + col * CELL - avoid.x) < w / 2 + 0.05 && Math.abs(flat.min_b + row * CELL - avoid.z) < depth / 2 + 0.05) continue;
        let ok = true;
        for (let dr = -half_d; dr <= half_d && ok; dr += 2) for (let dc = -half_w; dc <= half_w; dc += 2) {
            if (Math.abs(flat.at(col + dc, row + dr) - height) > 0.003 || cover.at(col + dc, row + dr) > height + 0.0015) { ok = false; break; }
        }
        if (!ok) continue;
        const score = (row / flat.rows) + 0.3 * (col / flat.cols);
        if (best === null || score > best.score) best = { score, col, row, height };
    }
    const lift = (PANEL_SIZE.h * scale / 2) * Math.cos(CONSOLE_TILT);
    // The operator stands at the front (largest z). When the only flat room for a console is at the back (or nowhere), the console
    // goes on a short pedestal standing on the ground in front of the machine, left of centre, like a separate control stand.
    if (best === null || best.row < flat.rows * 0.4) {
        // Its top edge lines up with the tabletop (the most common flat height), so the stand never towers over a small machine.
        const heights: number[] = [];
        for (let row = 0; row < flat.rows; row += 2) for (let col = 0; col < flat.cols; col += 2) { const value = flat.at(col, row); if (value !== -Infinity) heights.push(value); }
        heights.sort((one, other) => one - other);
        const table = heights[Math.floor(heights.length / 2)] ?? box.min.y + 0.1;
        const centre_y = Math.max(box.min.y + 0.05 + lift, table - lift);
        const point = new THREE.Vector3(box.min.x + 0.3 * size.x, centre_y, box.max.z + depth / 2 + 0.05);
        return { point, support: 4, on: 'frame', standoff: 0, face: 'top', scale, leg: centre_y - box.min.y };
    }
    if (best === null) return null;
    return { point: new THREE.Vector3(flat.min_a + best.col * CELL, best.height + lift, flat.min_b + best.row * CELL), support: 5, on: 'frame', standoff: 0, face: 'top', scale };
}

function find_panel(all: readonly Solid[], box: THREE.Box3, scale: number, avoid: THREE.Vector3 | null): Mounting['panel'] {
    // A small or low machine gets a smaller box, as small as 40 % of the standard one. A box lying flat on a surface beats a
    // bigger one held on a standoff; only when no size lies flat does the first (largest) partial fit win.
    let partial: Mounting['panel'] | null = null;
    for (const shrink of [1, 0.75, 0.55, 0.4]) {
        const found = (['front', 'right'] as const).map(face => find_panel_on(all, box, scale * shrink, face)).filter(spot => spot !== null);
        found.sort((one, other) => other.score - one.score);
        const [first] = found;
        if (first === undefined) continue;
        const spot = { ...first, scale: scale * shrink };
        if (first.support >= 3) return spot;
        partial ??= spot;
    }
    for (const shrink of [1, 0.75, 0.55]) {
        const spot = find_console(all, box, scale * shrink, avoid);
        if (spot !== null) return spot;
    }
    if (partial !== null) return partial;
    const fixed_box = box_of(all.filter(solid => solid.depth === 0));
    return { point: new THREE.Vector3(box.max.x - 0.1, fixed_box.min.y + 0.5 * (fixed_box.max.y - fixed_box.min.y), box.max.z), support: 0, on: 'fallback', standoff: 0, face: 'front', scale };
}

/**
 * Design-wizard machines carry their own mushroom e-stop accessory (a yellow box with a red cap). The operator panel has the
 * working e-stop, so two would show: hide the accessory's red cap and its yellow box.
 */
function hide_own_estop(root: THREE.Object3D): void {
    root.updateMatrixWorld(true);
    const meshes: { mesh: THREE.Mesh; box: THREE.Box3; red: boolean; yellow: boolean }[] = [];
    root.traverse(node => {
        if (!(node instanceof THREE.Mesh) || is_skipped(node, root) || node.name === 'estop' || node.parent?.name === PANEL) return;
        for (let at: THREE.Object3D | null = node; at !== null && at !== root; at = at.parent) if (at.name === PANEL || at.name === TOWER) return;
        const color = ([node.material].flat()[0] as THREE.MeshStandardMaterial).color;
        if (color === undefined) return;
        meshes.push({ mesh: node, box: new THREE.Box3().setFromObject(node), red: color.r > 0.4 && color.g < 0.1 && color.b < 0.1, yellow: color.r > 0.6 && color.g > 0.4 && color.g < 0.7 && color.b < 0.1 });
    });
    const caps = meshes.filter(entry => entry.red && Math.max(...entry.box.getSize(new THREE.Vector3()).toArray()) < 0.05);
    for (const cap of caps) {
        const centre = cap.box.getCenter(new THREE.Vector3());
        const plate = meshes.find(entry => entry.yellow && entry.box.getSize(new THREE.Vector3()).x > 0.04 && entry.box.expandByScalar(0.03).containsPoint(centre));
        if (plate === undefined) continue;
        for (const hidden of [cap, ...caps.filter(other => other !== cap && plate.box.containsPoint(other.box.getCenter(new THREE.Vector3()))), plate]) hidden.mesh.visible = false;
    }
}

/** Puts the tower and the operator box back directly under the item, wherever an earlier mount left them. */
export function release_controls(item: THREE.Group): void {
    for (const name of [TOWER, PANEL]) {
        const part = item.getObjectByName(name);
        if (part !== undefined && part.parent !== item) item.add(part);
    }
}

/** Removes (and frees) any tower or operator box left inside a model that is being reused. */
export function strip_controls(root: THREE.Object3D): void {
    const stale: THREE.Object3D[] = [];
    root.traverse(node => { if (node.name === TOWER || node.name === PANEL) stale.push(node); });
    for (const node of stale) {
        node.removeFromParent();
        node.traverse(child => {
            if (!(child instanceof THREE.Mesh)) return;
            child.geometry.dispose();
            for (const material of [child.material as THREE.Material].flat()) { (material as THREE.MeshBasicMaterial).map?.dispose(); material.dispose(); }
        });
    }
}

/** Reserve the entire built-in switch and display row, including the spaces between buttons. */
function beside_controls(solids: Solid[], box: THREE.Box3, scale: number): Mounting['panel'] | null {
    const controls = solids.filter(({ mesh }) => /^(button:|screen:control:)/.test(mesh.userData.tag ?? ''));
    if (!controls.length) return null;
    const row = box_of(controls);
    const left = row.min.x - box.min.x;
    const right = box.max.x - row.max.x;
    const size = Math.min(scale, Math.max(.65, (Math.max(left, right) - .018) / DIAL_WIDTH));
    const gap = .018 + DIAL_WIDTH * size / 2;
    const point = row.getCenter(new THREE.Vector3());
    point.x = left > right ? row.min.x - gap : row.max.x + gap;
    point.y = Math.max(point.y, box.min.y + PANEL_SIZE.h * size / 2);
    point.z = row.min.z - .012 - PANEL_SIZE.d * size * .5;
    const bracket = (left > right ? 1 : -1) * (gap + .026) / size;
    return { point, scale: size, on: 'frame', face: 'front', support: 1, standoff: STANDOFF, bracket };
}

/** True when the model carries its own front panel with a smoothie-control touch screen (tag `screen:control:*`). */
function has_front_panel(item: THREE.Object3D): boolean {
    let found = false;
    item.traverse(node => { if (typeof node.userData.tag === 'string' && node.userData.tag.startsWith('screen:control:')) found = true; });
    return found;
}

/**
 * (Re)places the machine's signal tower and operator box, both children of `item` named `TOWER` and `PANEL`, on its
 * current model. Call again whenever the model changes. A tower on a bridge becomes a child of the bridge so it travels with it.
 * `key` names the model (same key, same spots); `at_rest` runs a job with the model in its resting pose, for the idle
 * recheck of a mount restored from a previous visit.
 */
export function mount_controls(item: THREE.Group, key?: string, at_rest: (job: () => void) => void = job => job()): Mounting | null {
    release_controls(item);
    const tower = item.getObjectByName(TOWER);
    const panel = item.getObjectByName(PANEL);
    // A model with its own front panel (power button, function buttons and a smoothie-control touch screen) already has its
    // operator station: the generic operator box would be pressed over that screen, so it stays off and the model keeps its own e-stop.
    const is_dials_only = panel !== undefined && has_front_panel(item);
    if (panel !== undefined && is_dials_only) keep_dials_only(panel);
    if (tower === undefined && panel === undefined) return null;
    if (panel !== undefined && !is_dials_only) hide_own_estop(item);
    for (const part of [tower, panel]) { part?.position.set(0, 0, 0); part?.rotation.set(0, 0, 0); part?.scale.setScalar(1); }
    const how = { has_tower: tower !== undefined, has_panel: panel !== undefined, is_dials_only, at_rest };
    const cached = key === undefined ? undefined : CACHE.get(key) ?? restore_mount(key);
    if (key !== undefined && cached !== undefined && unchecked.has(key)) check_mount(key, cached, item, how);
    if (cached !== undefined) {
        const mover = cached.tower_parent === null ? null : item.getObjectByName(cached.tower_parent);
        if (cached.tower_parent === null || mover !== undefined) {
            if (tower !== undefined) { (mover ?? item).add(tower); tower.matrix.copy(cached.tower_matrix).decompose(tower.position, tower.quaternion, tower.scale); }
            if (panel !== undefined) apply_panel(panel, cached.mounting.panel);
            return cached.mounting;
        }
    }
    const found = find_spots(item, tower !== undefined, panel !== undefined, is_dials_only);
    if (found === null) return null;
    const { scale, placed_tower, placed_panel } = found;
    if (tower !== undefined && placed_tower !== null) {
        tower.scale.setScalar(scale);
        tower.position.copy(placed_tower.point);
        if (placed_tower.mover !== null) { item.updateMatrixWorld(true); placed_tower.mover.attach(tower); }
    }
    if (panel !== undefined && placed_panel !== null) apply_panel(panel, placed_panel);
    const mounting = mounting_of(found);
    if (key !== undefined && tower !== undefined && placed_tower !== null) {
        tower.updateMatrix();
        const entry = { mounting, tower_parent: placed_tower.mover?.name ?? null, tower_matrix: tower.matrix.clone() };
        CACHE.set(key, entry);
        bakes?.save(key, { mounting, tower_parent: entry.tower_parent, tower_matrix: [...entry.tower_matrix.elements] });
    }
    return mounting;
}

/** Where the tower and the operator box go on a model (no change to it), or null when it has no solid part. */
function find_spots(item: THREE.Group, has_tower: boolean, has_panel: boolean, is_dials_only: boolean): { scale: number; placed_tower: TowerSpot | null; placed_panel: Mounting['panel'] | null } | null {
    const solids = solids_of(item);
    if (solids.length === 0) return null;
    const box = box_of(solids);
    const size = box.getSize(new THREE.Vector3());
    // Bigger machines get bigger boxes (a router's operator box is read from a metre away), small ones smaller.
    const scale = Math.min(1.5, Math.max(0.7, Math.min(size.x, size.z) / 0.6));
    const placed_tower = has_tower ? find_tower(solids, box, scale) : null;
    const placed_panel = has_panel ? (is_dials_only && beside_controls(solids, box, scale)) || find_panel(solids, box, scale, placed_tower?.point ?? null) : null;
    return { scale, placed_tower, placed_panel };
}

/** The mount report of found spots. */
function mounting_of(found: { scale: number; placed_tower: TowerSpot | null; placed_panel: Mounting['panel'] | null }): Mounting {
    return {
        tower: { point: found.placed_tower?.point ?? new THREE.Vector3(), on: found.placed_tower?.on ?? 'fallback' },
        panel: found.placed_panel ?? { point: new THREE.Vector3(), support: 0, on: 'fallback', standoff: 0, face: 'front', scale: found.scale },
    };
}

/** What a model's mount found, kept so a rebuilt room costs nothing: keyed by model, not by item. */
interface MountEntry { mounting: Mounting; tower_parent: string | null; tower_matrix: THREE.Matrix4 }
const CACHE = new Map<string, MountEntry>();

/** How mounts are kept between visits (see `connect_mount_bakes`). */
export interface MountBakes {
    /** The stored mount of a model key, as saved. */
    stored(key: string): unknown;
    /** Stores a mount as plain data (null forgets it). */
    save(key: string, data: unknown): void;
    /** Runs a job in idle time; the same key replaces a waiting job. */
    later(key: string, job: () => void): void;
    /** A stored mount no longer matched the code: the room should be rebuilt. */
    stale(): void;
}
let bakes: MountBakes | null = null;

/**
 * Keeps mounts between visits: a stored mount is used at once (the costly surface search skipped) and searched again in
 * idle time; when the result differs (the model or the placement code changed) it is forgotten and the room rebuilt.
 */
export function connect_mount_bakes(next: MountBakes | null): void { bakes = next; }

/** Stops keeping mounts between visits, unless a newer room has connected its own link since. */
export function release_mount_bakes(link: MountBakes): void { if (bakes === link) bakes = null; }

/** Keys of mounts restored from storage and not yet searched again in this page. */
const unchecked = new Set<string>();

/** A stored mount for this model as a cache entry (to be checked), or undefined when there is none or it is malformed. */
function restore_mount(key: string): MountEntry | undefined {
    const data = bakes?.stored(key) as { mounting?: Mounting; tower_parent?: unknown; tower_matrix?: unknown } | null | undefined;
    if (bakes === null || data === null || data === undefined || data.mounting === undefined) return undefined;
    const { tower, panel } = data.mounting;
    if (typeof tower?.point !== 'object' || typeof panel?.point !== 'object' || !Array.isArray(data.tower_matrix) || data.tower_matrix.length !== 16) return undefined;
    if (data.tower_parent !== null && typeof data.tower_parent !== 'string') return undefined;
    const vector = (point: { x: number; y: number; z: number }): THREE.Vector3 => new THREE.Vector3(point.x, point.y, point.z);
    const entry: MountEntry = {
        mounting: { tower: { ...tower, point: vector(tower.point) }, panel: { ...panel, point: vector(panel.point) } },
        tower_parent: data.tower_parent, tower_matrix: new THREE.Matrix4().fromArray(data.tower_matrix as number[]),
    };
    CACHE.set(key, entry);
    unchecked.add(key);
    return entry;
}

/**
 * Queues the search that confirms a restored mount, on the item as it is now (each new mount of the key re-aims it: a
 * room rebuild replaces item groups). A different result forgets the stored mount and asks for a rebuild.
 */
function check_mount(key: string, entry: MountEntry, item: THREE.Group, how: { has_tower: boolean; has_panel: boolean; is_dials_only: boolean; at_rest: (job: () => void) => void }): void {
    const link = bakes;
    link?.later(`mount:${key}`, () => {
        // A group no longer in the room was replaced; its successor's mount queued its own check.
        if (item.parent === null || CACHE.get(key) !== entry || !unchecked.has(key)) return;
        // Searched in the pose of the first search (a machine at rest), not wherever its axes are now.
        let fresh: string | null = null;
        how.at_rest(() => {
            const found = find_spots(item, how.has_tower, how.has_panel, how.is_dials_only);
            fresh = found === null ? null : JSON.stringify([mounting_of(found), found.placed_tower?.mover?.name ?? null]);
        });
        unchecked.delete(key);
        if (fresh === JSON.stringify([entry.mounting, entry.tower_parent])) return;
        CACHE.delete(key);
        link.save(key, null);
        link.stale();
    });
}

function apply_panel(panel: THREE.Object3D, spot: Mounting['panel']): void {
    panel.scale.setScalar(spot.scale);
    panel.position.copy(spot.point);
    panel.rotation.set(spot.face === 'top' ? -CONSOLE_TILT : 0, spot.face === 'right' ? Math.PI / 2 : 0, 0);
    panel.userData['standoff'] = spot.standoff;
    panel.getObjectByName('leg')?.removeFromParent();
    if (spot.leg !== undefined && spot.leg > 0) {
        // A post from the ground up to the back of the tilted console; its group undoes the tilt so it stays vertical.
        const post = new THREE.Group();
        post.name = 'leg';
        post.rotation.x = CONSOLE_TILT;
        const length = spot.leg / spot.scale;
        const bar = new THREE.Mesh(new THREE.BoxGeometry(0.05 / spot.scale, length, 0.03 / spot.scale), new THREE.MeshStandardMaterial({ color: 0x3b3f46, roughness: 0.5, metalness: 0.6 }));
        bar.position.y = -length / 2;
        post.add(bar);
        const foot = new THREE.Mesh(new THREE.BoxGeometry(0.14 / spot.scale, 0.012 / spot.scale, 0.14 / spot.scale), new THREE.MeshStandardMaterial({ color: 0x3b3f46, roughness: 0.5, metalness: 0.6 }));
        foot.position.y = -length + 0.006 / spot.scale;
        post.add(foot);
        panel.add(post);
    }
    panel.getObjectByName('standoff')?.removeFromParent();
    if (spot.standoff > 0) {
        const reach = spot.bracket ?? 0;
        const depth = STANDOFF + (reach ? .04 : .002);
        const block = new THREE.Mesh(new THREE.BoxGeometry(Math.abs(reach) + .05, .05, depth), new THREE.MeshStandardMaterial({ color: 0x3b3f46, roughness: 0.5, metalness: 0.6 }));
        block.name = 'standoff';
        block.position.set(reach / 2, 0, -depth / 2 + .001);
        panel.add(block);
    }
}


