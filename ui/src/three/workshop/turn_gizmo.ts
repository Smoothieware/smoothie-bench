// External
import * as THREE from 'three';

// Ours
import { ARROW_DIRECTIONS, angle_between, front_of_heading, part_at, rotation_of_heading, turned_heading, wrap_deg } from './turn_gizmo_math';
import type { GizmoPart } from './turn_gizmo_math';

/** What the gizmo needs from the room around it. */
export interface TurnGizmoHost {
    /** Where the gizmo lives: the scene, never the room, which is emptied at every refresh. */
    scene: THREE.Object3D;
    canvas: HTMLCanvasElement;
    camera: () => THREE.Camera;
    group_of: (item_id: string) => THREE.Group | undefined;
    /** The item's footprint in millimetres (width, depth). */
    footprint_mm: (item_id: string) => readonly [number, number] | undefined;
    /** The heading the server keeps for the item, in degrees. */
    heading_of: (item_id: string) => number;
    /** The groups of the things lying on the item, which turn with it. */
    followers_of: (item_id: string) => THREE.Group[];
    /** The turn moved things: cables must be laid again. */
    moved: () => void;
    wake: () => void;
    is_reduced_motion: () => boolean;
}

/** What a press on the gizmo starts: a turn (handled here) or a move (the hand picks the item up). */
export type GizmoPress = 'turn' | 'move';

/** What a finished turn asks the server for. */
export interface GizmoTurn { item_id: string; heading_deg: number }

/** Screen size, in pixels, of the parts that must stay easy to grab at any zoom. */
const KNOB_PX = 9;
const ARROW_PX = 11;
const RING_PX = 3.2;
const REACH_PX = 11;
/** Seconds the gizmo takes to grow in when an item is chosen. */
const APPEAR_S = 0.18;
const RING_COLOUR = 0x8fc2ff;
const KNOB_COLOUR = 0xffffff;
const ARROW_COLOUR = 0xffd27a;
const HOT_COLOUR = 0xfff1b8;

/** The ring, handle and arrows drawn around the chosen item, as in a game's editor: turn on the ring, move by the arrows. */
export class TurnGizmo {
    private readonly root = new THREE.Group();
    private readonly ring = new THREE.Mesh(new THREE.BufferGeometry(), new THREE.MeshBasicMaterial({ color: RING_COLOUR, transparent: true, opacity: 0.5, side: THREE.DoubleSide, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -4, polygonOffsetUnits: -4 }));
    private readonly ticks = new THREE.Mesh(new THREE.BufferGeometry(), new THREE.MeshBasicMaterial({ color: RING_COLOUR, transparent: true, opacity: 0.45, side: THREE.DoubleSide, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -4, polygonOffsetUnits: -4 }));
    private readonly sweep = new THREE.Mesh(new THREE.BufferGeometry(), new THREE.MeshBasicMaterial({ color: ARROW_COLOUR, transparent: true, opacity: 0.28, side: THREE.DoubleSide, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -5, polygonOffsetUnits: -5 }));
    private readonly knob = new THREE.Mesh(new THREE.SphereGeometry(1, 24, 16), new THREE.MeshBasicMaterial({ color: KNOB_COLOUR, depthTest: false, transparent: true }));
    private readonly arrows = ARROW_DIRECTIONS.map(direction => {
        const cone = new THREE.Mesh(new THREE.ConeGeometry(0.62, 1.5, 4), new THREE.MeshBasicMaterial({ color: ARROW_COLOUR, depthTest: false, transparent: true }));
        cone.rotation.set(0, 0, 0);
        cone.userData = { direction };
        return cone;
    });
    private readonly readout: THREE.Sprite;
    private readonly readout_canvas = document.createElement('canvas');
    private item_id: string | null = null;
    private group: THREE.Group | null = null;
    private floor_y = 0;
    private radius = 0.2;
    private rung = 0;
    private px = 0.003;
    private appear = 0;
    private last_step = 0;
    private hot: GizmoPart | null = null;
    private turn: { item_id: string; centre: THREE.Vector3; a_last: number; swept: number; start_deg: number; heading_deg: number; rotation_0: number; followers: { group: THREE.Group; x: number; z: number; rotation: number }[] } | null = null;
    private readout_text = '';

    public constructor(private readonly host: TurnGizmoHost) {
        this.readout_canvas.width = 160;
        this.readout_canvas.height = 64;
        this.readout = new THREE.Sprite(new THREE.SpriteMaterial({ map: new THREE.CanvasTexture(this.readout_canvas), depthTest: false, transparent: true, sizeAttenuation: false }));
        this.readout.scale.set(0.1, 0.04, 1);
        this.readout.visible = false;
        this.root.name = 'turn_gizmo';
        this.root.visible = false;
        for (const mesh of [this.ring, this.ticks, this.sweep]) mesh.renderOrder = 6;
        for (const mesh of [this.knob, ...this.arrows, this.readout]) mesh.renderOrder = 9;
        this.root.add(this.ring, this.ticks, this.sweep, this.knob, ...this.arrows, this.readout);
        host.scene.add(this.root);
    }

    /** Whether a turn is being dragged. */
    public get is_busy(): boolean { return this.turn !== null; }

    /** The item the gizmo stands round, or null. */
    public get target_id(): string | null { return this.item_id; }

    /** Sets the item to surround, or null to hide. A change drops any turn in progress. */
    public target(item_id: string | null): void {
        if (item_id === this.item_id) return;
        this.cancel();
        this.item_id = item_id;
        this.group = null;
        this.appear = 0;
        this.hot = null;
        this.root.visible = false;
        this.host.wake();
    }

    /** Places and sizes everything for this frame; true while something is still moving. */
    public step(now_ms: number): boolean {
        const seconds = Math.min(0.1, Math.max(0, (now_ms - this.last_step) / 1000));
        this.last_step = now_ms;
        const group = this.item_id === null ? undefined : this.host.group_of(this.item_id);
        if (this.item_id === null || group === undefined) { this.root.visible = false; return false; }
        if (group !== this.group) this.attach(group, this.item_id);
        const centre = group.getWorldPosition(new THREE.Vector3());
        const camera = this.host.camera();
        this.px = this.world_per_pixel(camera, centre);
        this.root.position.set(centre.x, this.floor_y, centre.z);
        this.retune();
        const is_growing = this.appear < 1;
        this.appear = this.host.is_reduced_motion() ? 1 : Math.min(1, this.appear + seconds / APPEAR_S);
        const grow = 1 - (1 - this.appear) ** 3;
        this.root.scale.setScalar(0.6 + 0.4 * grow);
        for (const mesh of [this.ring, this.ticks]) (mesh.material as THREE.MeshBasicMaterial).opacity = (mesh === this.ring ? (this.hot === 'ring' || this.turn !== null ? 0.85 : 0.5) : 0.45) * grow;
        (this.knob.material as THREE.MeshBasicMaterial).opacity = grow;
        for (const arrow of this.arrows) (arrow.material as THREE.MeshBasicMaterial).opacity = grow;
        const heading = this.turn?.heading_deg ?? this.host.heading_of(this.item_id);
        const knob_r = this.knob_radius();
        const front = front_of_heading(heading, this.radius);
        const is_knob_hot = this.hot === 'knob' || this.turn !== null;
        this.knob.position.set(front.x, knob_r, front.z);
        this.knob.scale.setScalar(knob_r * (is_knob_hot ? 1.3 : 1));
        (this.knob.material as THREE.MeshBasicMaterial).color.setHex(is_knob_hot ? HOT_COLOUR : KNOB_COLOUR);
        this.place_arrows();
        this.place_readout(front, knob_r);
        this.root.visible = true;
        return is_growing;
    }

    /** Which part of the gizmo a ray points at (and brightens it), or null. */
    public hover(ray: THREE.Ray): GizmoPart | null {
        const part = this.part_under(ray);
        if (part !== this.hot) { this.hot = part; this.host.wake(); }
        return part;
    }

    /** Clears the highlight when the pointer is elsewhere. */
    public unhover(): void { if (this.hot !== null) { this.hot = null; this.host.wake(); } }

    /** A press on the gizmo: starts a turn at once, or says a move was asked for; null when the ray misses it. */
    public press(ray: THREE.Ray): GizmoPress | null {
        const part = this.part_under(ray);
        const group = this.group;
        if (part === null || this.item_id === null || group === null) return null;
        if (part === 'arrow') return 'move';
        const at = this.floor_point(ray);
        if (at === null) return null;
        const centre = group.getWorldPosition(new THREE.Vector3());
        const heading = this.host.heading_of(this.item_id);
        const followers = this.host.followers_of(this.item_id).map(held => ({ group: held, x: held.position.x, z: held.position.z, rotation: held.rotation.y }));
        this.turn = { item_id: this.item_id, centre, a_last: Math.atan2(at.z - centre.z, at.x - centre.x), swept: 0, start_deg: heading, heading_deg: heading, rotation_0: group.rotation.y, followers };
        this.hot = part;
        this.host.wake();
        return 'turn';
    }

    /** The pointer moved during a turn: the item follows it, in notches. */
    public move(ray: THREE.Ray, is_coarse: boolean): void {
        const turn = this.turn;
        const group = this.group;
        if (turn === null || group === null) return;
        const at = this.floor_point(ray);
        if (at === null || Math.hypot(at.x - turn.centre.x, at.z - turn.centre.z) < this.px * 6) return;
        const a = Math.atan2(at.z - turn.centre.z, at.x - turn.centre.x);
        turn.swept += angle_between(turn.a_last, a);
        turn.a_last = a;
        const heading = turned_heading(turn.start_deg, turn.swept, is_coarse);
        if (heading === turn.heading_deg) return;
        turn.heading_deg = heading;
        this.apply(turn, group);
        this.host.wake();
    }

    /** The pointer was let go: the turn to ask the server for, or null when nothing changed. */
    public release(): GizmoTurn | null {
        const turn = this.turn;
        if (turn === null) return null;
        this.turn = null;
        this.hide_turn_marks();
        if (turn.heading_deg === turn.start_deg) { this.restore(turn); return null; }
        this.host.wake();
        return { item_id: turn.item_id, heading_deg: turn.heading_deg };
    }

    /** Puts the item and what lies on it back as they were (Escape, a lost pointer). */
    public cancel(): void {
        const turn = this.turn;
        if (turn === null) return;
        this.turn = null;
        this.restore(turn);
        this.hide_turn_marks();
        this.host.wake();
    }

    /** Frees the meshes. */
    public dispose(): void {
        this.host.scene.remove(this.root);
        this.root.traverse(node => {
            const mesh = node as THREE.Mesh;
            mesh.geometry?.dispose();
            const material = mesh.material as THREE.Material | THREE.Material[] | undefined;
            for (const each of Array.isArray(material) ? material : material === undefined ? [] : [material]) each.dispose();
        });
        (this.readout.material as THREE.SpriteMaterial).map?.dispose();
    }

    /** Learns the size and floor of a new group. */
    private attach(group: THREE.Group, item_id: string): void {
        this.group = group;
        const box = solid_box(group);
        this.floor_y = (box.isEmpty() ? group.getWorldPosition(new THREE.Vector3()).y : box.min.y) + 0.002;
        const [width, depth] = this.host.footprint_mm(item_id) ?? [300, 300];
        this.radius = Math.max(0.09, Math.hypot(width, depth) / 2000 + 0.045);
        this.rung = 0;
    }

    /** Metres one screen pixel spans at a point. */
    private world_per_pixel(camera: THREE.Camera, at: THREE.Vector3): number {
        if (!(camera instanceof THREE.PerspectiveCamera)) return 0.003;
        return (2 * camera.position.distanceTo(at) * Math.tan((camera.fov * Math.PI) / 360)) / Math.max(1, this.host.canvas.clientHeight);
    }

    private knob_radius(): number { return Math.min(this.radius * 0.2, Math.max(0.011, KNOB_PX * this.px)); }
    private ring_width(): number { return Math.max(this.radius * 0.02, RING_PX * this.px); }
    private reach(): number { return Math.max(this.ring_width() * 1.2, REACH_PX * this.px); }
    private arrow_radius(): number { return this.radius + this.knob_radius() * 4.2; }

    /** Rebuilds the ring when its pixel width drifted from the zoom. */
    private retune(): void {
        const width = this.ring_width();
        if (this.rung !== 0 && Math.abs(width - this.rung) / this.rung < 0.2) return;
        this.rung = width;
        this.ring.geometry.dispose();
        this.ring.geometry = annulus(this.radius - width / 2, this.radius + width / 2, 0, Math.PI * 2, 128);
        this.ticks.geometry.dispose();
        this.ticks.geometry = tick_marks(this.radius, width);
    }

    private place_arrows(): void {
        const size = Math.max(0.012, ARROW_PX * this.px) * 0.7;
        const radius = this.arrow_radius();
        for (const arrow of this.arrows) {
            const { x, z } = arrow.userData.direction as { x: number; z: number };
            const is_hot = this.hot === 'arrow' && this.turn === null;
            arrow.position.set(x * radius, size * 0.8, z * radius);
            arrow.scale.setScalar(size * (is_hot ? 1.25 : 1));
            // A cone points up along y: lay it flat and aim it outwards along (x, z).
            arrow.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), new THREE.Vector3(x, 0, z));
            (arrow.material as THREE.MeshBasicMaterial).color.setHex(is_hot ? HOT_COLOUR : ARROW_COLOUR);
        }
    }

    /** The angle readout beside the handle, and the wedge showing how far it turned, while dragging. */
    private place_readout(front: { x: number; z: number }, knob_r: number): void {
        const turn = this.turn;
        this.readout.visible = turn !== null;
        this.sweep.visible = turn !== null;
        if (turn === null) return;
        const by = wrap_deg(turn.heading_deg - turn.start_deg);
        const text = `${by > 0 ? '+' : ''}${by}°`;
        if (text !== this.readout_text) { this.readout_text = text; this.draw_readout(text); }
        const out = Math.hypot(front.x, front.z) || 1;
        this.readout.position.set(front.x + (front.x / out) * knob_r * 4, knob_r * 3, front.z + (front.z / out) * knob_r * 4);
        const from = Math.atan2(front_of_heading(turn.start_deg, 1).z, front_of_heading(turn.start_deg, 1).x);
        const to = Math.atan2(front_of_heading(turn.heading_deg, 1).z, front_of_heading(turn.heading_deg, 1).x);
        this.sweep.geometry.dispose();
        this.sweep.geometry = annulus(0, this.radius, from, angle_between(from, to) === 0 ? 0 : angle_between(from, to), 48);
    }

    private draw_readout(text: string): void {
        const context = this.readout_canvas.getContext('2d');
        if (context === null) return;
        context.clearRect(0, 0, 160, 64);
        context.fillStyle = 'rgba(20, 24, 32, 0.88)';
        context.beginPath();
        context.roundRect(4, 6, 152, 52, 16);
        context.fill();
        context.fillStyle = '#ffe9b5';
        context.font = '600 34px system-ui, sans-serif';
        context.textAlign = 'center';
        context.textBaseline = 'middle';
        context.fillText(text, 80, 33);
        (this.readout.material as THREE.SpriteMaterial).map!.needsUpdate = true;
    }

    private hide_turn_marks(): void { this.readout.visible = false; this.sweep.visible = false; this.readout_text = ''; }

    /** Turns the item and what lies on it to the heading being dragged. */
    private apply(turn: NonNullable<TurnGizmo['turn']>, group: THREE.Group): void {
        group.rotation.y = rotation_of_heading(turn.heading_deg);
        const by = group.rotation.y - turn.rotation_0;
        const [sin, cos] = [Math.sin(by), Math.cos(by)];
        for (const held of turn.followers) {
            const [dx, dz] = [held.x - turn.centre.x, held.z - turn.centre.z];
            held.group.position.x = turn.centre.x + dx * cos + dz * sin;
            held.group.position.z = turn.centre.z - dx * sin + dz * cos;
            held.group.rotation.y = held.rotation + by;
        }
        this.host.moved();
    }

    private restore(turn: NonNullable<TurnGizmo['turn']>): void {
        if (this.group !== null) this.group.rotation.y = turn.rotation_0;
        for (const held of turn.followers) { held.group.position.x = held.x; held.group.position.z = held.z; held.group.rotation.y = held.rotation; }
        this.host.moved();
    }

    /** Where a ray meets the plane of the gizmo. */
    private floor_point(ray: THREE.Ray): THREE.Vector3 | null {
        return ray.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 1, 0), -this.floor_y), new THREE.Vector3());
    }

    private part_under(ray: THREE.Ray): GizmoPart | null {
        const group = this.group;
        if (this.item_id === null || group === null || !this.root.visible) return null;
        const at = this.floor_point(ray);
        if (at === null) return null;
        const centre = group.getWorldPosition(new THREE.Vector3());
        const heading = this.turn?.heading_deg ?? this.host.heading_of(this.item_id);
        if (this.turn !== null) return 'knob';
        return part_at({ x: at.x - centre.x, z: at.z - centre.z }, { radius: this.radius, heading_deg: heading, reach: this.reach(), arrow_radius: this.arrow_radius() });
    }
}

/** The box round what an item is made of, without its label or outline. */
export function solid_box(group: THREE.Object3D): THREE.Box3 {
    group.updateWorldMatrix(true, true);
    const box = new THREE.Box3();
    group.traverse(node => {
        const mesh = node as THREE.Mesh;
        if (!mesh.isMesh || mesh.geometry === undefined || !mesh.visible || is_marking(mesh)) return;
        if (mesh.geometry.boundingBox === null) mesh.geometry.computeBoundingBox();
        if (mesh.geometry.boundingBox !== null) box.union(mesh.geometry.boundingBox.clone().applyMatrix4(mesh.matrixWorld));
    });
    return box;
}

/** Whether a mesh is a label, outline or other mark that is not part of the thing. */
function is_marking(node: THREE.Object3D): boolean {
    for (let at: THREE.Object3D | null = node; at !== null; at = at.parent) if (at.name === 'label' || at.name === 'outline' || at.name === 'turn_gizmo') return true;
    return false;
}

/** A flat annulus (or a pie slice when the inner radius is 0) on the floor plane, from angle `from` through `span` radians. */
function annulus(inner: number, outer: number, from: number, span: number, steps: number): THREE.BufferGeometry {
    const positions: number[] = [];
    const count = Math.max(1, Math.ceil((Math.abs(span) / (Math.PI * 2)) * steps));
    for (let index = 0; index < count; index += 1) {
        const [a, b] = [from + (span * index) / count, from + (span * (index + 1)) / count];
        const p = (radius: number, angle: number): number[] => [radius * Math.cos(angle), 0, radius * Math.sin(angle)];
        positions.push(...p(inner, a), ...p(outer, a), ...p(outer, b), ...p(inner, a), ...p(outer, b), ...p(inner, b));
    }
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
    return geometry;
}

/** Small marks every 15 degrees outside the ring, longer at each quarter turn. */
function tick_marks(radius: number, width: number): THREE.BufferGeometry {
    const positions: number[] = [];
    for (let step = 0; step < 24; step += 1) {
        const angle = (step * Math.PI) / 12;
        const is_quarter = step % 6 === 0;
        const [from, to] = [radius + width * 1.1, radius + width * (is_quarter ? 4.2 : 2.6)];
        const half = width * 0.28;
        const [c, s] = [Math.cos(angle), Math.sin(angle)];
        const [nx, nz] = [-s * half, c * half];
        positions.push(c * from - nx, 0, s * from - nz, c * to - nx, 0, s * to - nz, c * to + nx, 0, s * to + nz, c * from - nx, 0, s * from - nz, c * to + nx, 0, s * to + nz, c * from + nx, 0, s * from + nz);
    }
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
    return geometry;
}
