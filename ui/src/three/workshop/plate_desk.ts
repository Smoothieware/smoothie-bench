// External
import * as THREE from 'three';

// Ours
import { paint_plate } from './bench_dressing';
import { PILE_SCALE, PLATE_AT, PLATE_D, PLATE_T, PLATE_W, build_cup, build_desk, build_pen, build_slab, build_stencil, pen_pose, pen_rest, seeded } from './plate_desk_props';
import { PENS, STENCILS, panel_of, pen_of } from '../../workshop/plate_style';
import type { PlateLook } from '../../workshop/plate_style';

/** The three kinds of thing lying on the desk that can be picked up. */
export type DeskKind = 'pen' | 'stencil' | 'panel';

/** One panel of the pile: a blank panel or a saved style. */
export interface PileEntry { id: string; name: string; look: PlateLook; sample: string; is_blank: boolean }

/** What the desk tells the page. */
export interface DeskEvents {
    /** A thing was used on the plate: the page changes the look now. */
    apply: (kind: DeskKind, id: string) => void;
    /** The player clicked beyond the desk: hang the plate back. */
    leave: () => void;
    /** The plate (or the desk) was clicked: typing goes to the plate. */
    focus_text: () => void;
    /** What the pointer is over, in words, or null. */
    hover: (text: string | null) => void;
}

/** What the plate shows. */
export interface DeskState { text: string; look: PlateLook; pile_id: string | null }

interface Pose { position: THREE.Vector3; quaternion: THREE.Quaternion }
interface Tween { t: number; seconds: number; fn: (e: number) => void; resolve: () => void }

/** A thing on the desk that can be clicked. */
interface Pick {
    kind: DeskKind;
    id: string;
    name: string;
    index: number;
    group: THREE.Group;
    /** Lifted on hover and when chosen (slabs); pens move the whole group. */
    body: THREE.Object3D;
    is_selected: boolean;
    hov: number;
    sel: number;
    /** A flight is moving it: the settling loop leaves it alone. */
    held: boolean;
    rest: { position: THREE.Vector3; rotation_y: number; scale: number };
}

const PLATE_TURN = -0.02;
const ease = (x: number): number => x * x * (3 - 2 * x);
const WRITE_AXIS = new THREE.Vector3(0.5, 1, 0.3);

/**
 * The name-plate workbench as a small 3D scene: a wooden desk seen in perspective, the plate on it, a mug of pens,
 * a pile of blank panels and a loose heap of stencils. It owns its own renderer and canvas.
 */
export class PlateDesk {
    private readonly renderer: THREE.WebGLRenderer;
    private readonly scene = new THREE.Scene();
    private readonly camera = new THREE.PerspectiveCamera(38, 1.6, 0.05, 6);
    private readonly raycaster = new THREE.Raycaster();
    private readonly desk = build_desk();
    private readonly plate: ReturnType<typeof build_slab>;
    private readonly picks: Pick[] = [];
    private pile: Pick[] = [];
    private readonly tweens: Tween[] = [];
    private readonly observer: ResizeObserver;
    private state: DeskState;
    private hovered: Pick | null = null;
    private is_caret_on = true;
    private is_busy = false;
    private is_disposed = false;
    private entrance = 1;
    private frame_id = 0;
    private last = performance.now();
    private readonly speed = globalThis.matchMedia?.('(prefers-reduced-motion: reduce)').matches === true ? 0.2 : 1;
    private readonly bound_move = (event: PointerEvent): void => this.pointer_move(event);
    private readonly bound_down = (event: PointerEvent): void => this.pointer_down(event);

    /** Throws when the browser cannot make a WebGL context; the caller falls back to plain controls. */
    public constructor(private readonly canvas: HTMLCanvasElement, private readonly events: DeskEvents, initial: DeskState) {
        this.renderer = new THREE.WebGLRenderer({ canvas, antialias: true });
        this.renderer.shadowMap.enabled = true;
        this.renderer.shadowMap.type = THREE.PCFSoftShadowMap;
        this.state = initial;
        this.scene.background = new THREE.Color(0x120c07);
        this.scene.fog = new THREE.Fog(0x120c07, 1.8, 3.6);
        this.add_lights();
        this.scene.add(this.desk);
        this.plate = build_slab(PLATE_W, PLATE_D, PLATE_T, initial.text, initial.look);
        this.plate.mesh.position.copy(PLATE_AT); this.plate.mesh.rotation.y = PLATE_TURN;
        this.plate.mesh.name = 'plate';
        this.scene.add(this.plate.mesh, build_cup());
        this.add_pens();
        this.add_stencils();
        this.repaint();
        canvas.addEventListener('pointermove', this.bound_move);
        canvas.addEventListener('pointerdown', this.bound_down);
        this.observer = new ResizeObserver(() => this.resize());
        this.observer.observe(canvas);
        this.resize();
        this.entrance = 0;
        void this.go(0.8, e => { this.entrance = e; this.resize(); });
        this.frame_id = requestAnimationFrame(this.frame);
    }

    private add_lights(): void {
        this.scene.add(new THREE.HemisphereLight(0xfff0dc, 0x3a2614, 1.1));
        const sun = new THREE.DirectionalLight(0xffe2bd, 2.6);
        sun.position.set(-0.6, 1.4, 0.8);
        sun.castShadow = true;
        sun.shadow.mapSize.set(2048, 2048);
        Object.assign(sun.shadow.camera, { left: -1, right: 1, top: 1, bottom: -1, near: 0.4, far: 3.5 });
        sun.shadow.bias = -0.0004;
        this.scene.add(sun);
    }

    private add_pens(): void {
        PENS.forEach((pen, index) => {
            const group = build_pen(pen.colour);
            this.scene.add(group);
            const pose = pen_rest(index, PENS.length, 0);
            group.position.copy(pose.position); group.quaternion.copy(pose.quaternion);
            this.register({ kind: 'pen', id: pen.id, name: `Pen: ${pen.name}`, index, group, body: group, rest: { position: pose.position, rotation_y: 0, scale: 1 } });
        });
    }

    private add_stencils(): void {
        const random = seeded(11);
        STENCILS.forEach((stencil, index) => {
            const group = new THREE.Group();
            const body = build_stencil(stencil);
            group.add(body);
            const position = new THREE.Vector3(0.43 + ((index % 3) - 1) * 0.07 + (random() - 0.5) * 0.03, 0.003 + index * 0.0045, 0.27 + (Math.floor(index / 3) - 0.5) * 0.09 + (random() - 0.5) * 0.03);
            const rotation_y = (random() - 0.5) * 1.1;
            group.position.copy(position); group.rotation.y = rotation_y;
            this.scene.add(group);
            this.register({ kind: 'stencil', id: stencil.id, name: `Stencil: ${stencil.name}`, index, group, body, rest: { position, rotation_y, scale: 1 } });
        });
    }

    private register(partial: Omit<Pick, 'is_selected' | 'hov' | 'sel' | 'held'>): Pick {
        const pick: Pick = { ...partial, is_selected: false, hov: 0, sel: 0, held: false };
        pick.group.userData['pick'] = pick;
        this.picks.push(pick);
        return pick;
    }

    /** Lays the panels in the pile like roof tiles, each a little askew, the newest in front. */
    public set_pile(entries: readonly PileEntry[]): void {
        for (const old of this.pile) { this.scene.remove(old.group); this.picks.splice(this.picks.indexOf(old), 1); this.dispose_object(old.group); }
        const random = seeded(23);
        const step = Math.min(0.034, 0.5 / Math.max(1, entries.length));
        this.pile = entries.map((entry, index) => {
            const { mesh } = build_slab(PLATE_W * PILE_SCALE, PLATE_D * PILE_SCALE, 0.01, entry.sample, entry.look);
            const group = new THREE.Group();
            group.add(mesh);
            const position = new THREE.Vector3(-0.5 + (random() - 0.5) * 0.09, 0.005 + index * 0.0105, -0.27 + index * step);
            const rotation_y = (random() - 0.5) * 0.3;
            group.position.copy(position); group.rotation.y = rotation_y;
            this.scene.add(group);
            return this.register({ kind: 'panel', id: entry.id, name: `Panel: ${entry.name}`, index, group, body: mesh, rest: { position, rotation_y, scale: 1 } });
        });
        this.mark_selected();
    }

    /** Shows this text and look on the plate and marks the pen, stencil and panel in use. */
    public set_state(state: DeskState): void { this.state = state; this.repaint(); this.mark_selected(); }

    private mark_selected(): void {
        for (const pick of this.picks) pick.is_selected = pick.kind === 'pen' ? pick.id === this.state.look.pen_id : pick.kind === 'stencil' ? pick.id === this.state.look.stencil_id : pick.id === this.state.pile_id;
    }

    /** Page position of a thing, for tests. */
    public where(kind: DeskKind | 'plate', id: string): { x: number; y: number } | null {
        const target = kind === 'plate' ? this.plate.mesh : this.picks.find(pick => pick.kind === kind && pick.id === id)?.group;
        if (target === undefined) return null;
        // A panel in the pile shows its back strip; the next panel covers the middle.
        const spot = kind === 'panel' ? target.localToWorld(new THREE.Vector3(0, 0.005, -PLATE_D * PILE_SCALE * 0.3)) : target.getWorldPosition(new THREE.Vector3());
        const rect = this.canvas.getBoundingClientRect();
        const point = spot.project(this.camera);
        return { x: rect.left + ((point.x + 1) / 2) * rect.width, y: rect.top + ((1 - point.y) / 2) * rect.height };
    }

    /** Uses a thing on the plate: it flies over, the plate changes under it, it goes back. */
    public play(kind: DeskKind, id: string): void {
        const pick = this.picks.find(entry => entry.kind === kind && entry.id === id);
        if (pick === undefined) return;
        if (this.is_busy) { this.events.apply(kind, id); return; }
        this.is_busy = true;
        void (kind === 'pen' ? this.fly_pen(pick) : this.fly_slab(pick)).finally(() => { pick.held = false; this.is_busy = false; });
    }

    private async fly_pen(pick: Pick): Promise<void> {
        pick.held = true;
        const here = (): Pose => ({ position: pick.group.position.clone(), quaternion: pick.group.quaternion.clone() });
        const from = here();
        const over = pen_pose(new THREE.Vector3(-0.14, 0.13, 0.1), WRITE_AXIS);
        const write = pen_pose(new THREE.Vector3(-0.14, PLATE_T + 0.003, 0.106), WRITE_AXIS);
        await this.go(0.3, e => this.set_pose(pick, from, over, e));
        await this.go(0.16, e => this.set_pose(pick, over, write, e));
        this.events.apply('pen', pick.id);
        await this.go(0.6, e => { pick.group.position.copy(write.position); pick.group.position.x += e * 0.28; pick.group.position.z += Math.sin(e * 34) * 0.007; });
        const lifted = here();
        const rest = pen_rest(pick.index, PENS.length, 1);
        pick.sel = 1;
        await this.go(0.4, e => this.set_pose(pick, lifted, rest, e));
    }

    private async fly_slab(pick: Pick): Promise<void> {
        pick.held = true;
        const is_panel = pick.kind === 'panel';
        const from = { position: pick.group.position.clone(), rotation_y: pick.group.rotation.y, scale: pick.group.scale.x };
        const over = { position: new THREE.Vector3(PLATE_AT.x, 0.1, PLATE_AT.z), rotation_y: PLATE_TURN, scale: is_panel ? 1 : 1.15 };
        const land = { position: new THREE.Vector3(PLATE_AT.x, PLATE_T + (is_panel ? 0.006 : 0.004), PLATE_AT.z), rotation_y: PLATE_TURN, scale: over.scale };
        pick.body.position.y = 0;
        const move = (a: typeof from, b: typeof from, e: number): void => { pick.group.position.lerpVectors(a.position, b.position, e); pick.group.rotation.y = a.rotation_y + (b.rotation_y - a.rotation_y) * e; pick.group.scale.setScalar(a.scale + (b.scale - a.scale) * e); };
        await this.go(0.45, e => move(from, over, e));
        await this.go(0.2, e => move(over, land, e));
        this.events.apply(pick.kind, pick.id);
        await this.go(0.5, () => undefined);
        await this.go(0.25, e => move(land, over, e));
        await this.go(0.5, e => move(over, { position: pick.rest.position, rotation_y: pick.rest.rotation_y, scale: 1 }, e));
    }

    private set_pose(pick: Pick, a: Pose, b: Pose, e: number): void {
        pick.group.position.lerpVectors(a.position, b.position, e);
        pick.group.quaternion.copy(a.quaternion).slerp(b.quaternion, e);
    }

    private go(seconds: number, fn: (e: number) => void): Promise<void> {
        return new Promise(resolve => { this.tweens.push({ t: 0, seconds: seconds * this.speed, fn, resolve }); });
    }

    private repaint(): void {
        const box = paint_plate(this.plate.canvas, this.state.text, this.state.look);
        const context = this.plate.canvas.getContext('2d');
        if (box !== null && context !== null && this.is_caret_on) {
            context.fillStyle = pen_of(this.state.look).colour;
            context.fillRect(box.centre_x + box.half_width + 8, box.centre_y - box.size * 0.45, 4, box.size * 0.9);
        }
        const material = this.plate.mesh.material as THREE.MeshStandardMaterial[];
        (material[0] as THREE.MeshStandardMaterial).color.set(panel_of(this.state.look).edge);
        const top = material[2] as THREE.MeshStandardMaterial;
        if (top.map !== null) top.map.needsUpdate = true;
    }

    private resize(): void {
        const width = Math.max(1, this.canvas.clientWidth);
        const height = Math.max(1, this.canvas.clientHeight);
        this.renderer.setPixelRatio(Math.min(2, window.devicePixelRatio));
        this.renderer.setSize(width, height, false);
        this.camera.aspect = width / height;
        const pull = Math.max(1, 1.5 / this.camera.aspect) * (1 + 0.5 * (1 - this.entrance));
        this.camera.position.set(0, 0.9 * pull, 0.86 * pull + 0.08);
        this.camera.lookAt(0, 0, 0.04);
        this.camera.updateProjectionMatrix();
    }

    /** What the pointer is over: a thing, the plate, the desk, or nothing. */
    private under(event: PointerEvent): { pick: Pick | null; is_plate: boolean; is_desk: boolean } {
        const rect = this.canvas.getBoundingClientRect();
        this.raycaster.setFromCamera(new THREE.Vector2(((event.clientX - rect.left) / rect.width) * 2 - 1, -(((event.clientY - rect.top) / rect.height) * 2 - 1)), this.camera);
        const hit = this.raycaster.intersectObjects([this.desk, this.plate.mesh, ...this.picks.map(pick => pick.group)], true)[0];
        let node: THREE.Object3D | null = hit?.object ?? null;
        while (node !== null) {
            const pick = node.userData['pick'] as Pick | undefined;
            if (pick !== undefined) return { pick, is_plate: false, is_desk: false };
            node = node.parent;
        }
        return { pick: null, is_plate: hit?.object === this.plate.mesh, is_desk: hit?.object === this.desk };
    }

    private pointer_move(event: PointerEvent): void {
        const found = this.under(event);
        this.hovered = found.pick;
        this.canvas.style.cursor = found.pick !== null ? 'pointer' : found.is_plate ? 'text' : '';
        this.events.hover(found.pick?.name ?? (found.is_plate ? 'Click the plate and type to write on it' : null));
    }

    private pointer_down(event: PointerEvent): void {
        event.preventDefault(); // keeps the typing field focused
        const found = this.under(event);
        if (found.pick !== null) this.play(found.pick.kind, found.pick.id);
        else if (found.is_plate || found.is_desk) this.events.focus_text();
        else this.events.leave();
    }

    private readonly frame = (): void => {
        if (this.is_disposed) return;
        const now = performance.now();
        const dt = Math.min(0.05, (now - this.last) / 1000);
        this.last = now;
        for (const tween of [...this.tweens]) {
            tween.t += dt;
            const done = tween.t >= tween.seconds;
            tween.fn(ease(done ? 1 : tween.t / tween.seconds));
            if (done) { this.tweens.splice(this.tweens.indexOf(tween), 1); tween.resolve(); }
        }
        for (const pick of this.picks) this.settle(pick, dt);
        const caret = Math.floor(now / 520) % 2 === 0;
        if (caret !== this.is_caret_on) { this.is_caret_on = caret; this.repaint(); }
        this.renderer.render(this.scene, this.camera);
        this.frame_id = requestAnimationFrame(this.frame);
    };

    /** Eases the hover and chosen lift of a thing that is lying still. */
    private settle(pick: Pick, dt: number): void {
        pick.hov += ((pick === this.hovered ? 1 : 0) - pick.hov) * Math.min(1, dt * 14);
        pick.sel += ((pick.is_selected ? 1 : 0) - pick.sel) * Math.min(1, dt * 10);
        if (pick.held) return;
        if (pick.kind === 'pen') {
            const pose = pen_rest(pick.index, PENS.length, pick.sel);
            pick.group.position.copy(pose.position).addScaledVector(new THREE.Vector3(0, 1, 0), pick.hov * 0.012);
            pick.group.quaternion.copy(pose.quaternion);
        } else {
            pick.body.position.y = pick.hov * 0.014 + pick.sel * 0.004;
        }
    }

    public dispose(): void {
        this.is_disposed = true;
        cancelAnimationFrame(this.frame_id);
        this.canvas.removeEventListener('pointermove', this.bound_move);
        this.canvas.removeEventListener('pointerdown', this.bound_down);
        this.observer.disconnect();
        this.tweens.length = 0;
        this.dispose_object(this.scene);
        this.renderer.dispose();
        this.renderer.forceContextLoss();
    }

    private dispose_object(root: THREE.Object3D): void {
        root.traverse(part => {
            if (!(part instanceof THREE.Mesh)) return;
            part.geometry.dispose();
            for (const material of Array.isArray(part.material) ? part.material : [part.material]) {
                (material as THREE.MeshStandardMaterial).map?.dispose();
                material.dispose();
            }
        });
    }
}
