// External
import * as THREE from 'three';

// Ours
import type { ShopEntry, Item, Location, Workshop } from '@shared-types/generated';
import { WORKSHOP_TUNING } from '../../workshop/tuning';
import type { FocusLevel } from '../../workshop/tuning';
import { blend, pose_for } from './camera_levels';
import { install_lights } from './daylight';
import { build_stack_light, stack_light_state } from './stack_light';
import type { DaylightMode } from './daylight';
import type { CameraPose } from './camera_levels';
import { build_item_visual, dispose_visual } from './item_visual';
import { build_outline } from './outline';
import { watch_long_press } from './long_press';
import { OpenFrames } from './open_frames';
import { DRAWER_TRAY_M, bench_frames, item_centre, on_machine_centre, visible_items, wall_top_y } from './workshop_layout';
import type { BenchFrame } from './workshop_layout';
import type { CableLink } from '../../workshop/links';
import { bench_dressing } from './bench_dressing';
import { Dwell, dwell_zone } from './drag_dwell';
import type { DwellAction } from './drag_dwell';
import { drag_box, ids_in_box } from './box_select';
import { cable_visual } from './cable_visual';
import { RenderGate } from './render_gate';
import { drop_target } from './drop_target';
import { build_hanger, hanger_for } from './hanger_visual';

/** What the scene reports to the page; the scene never calls the server. */
export interface WorkshopSceneEvents {
    /** An item was clicked without dragging. */
    on_item_click: (item_id: string, is_added: boolean) => void;
    /** A box dragged over a bench top selected these items. */
    on_box_select: (item_ids: string[]) => void;
    /** An item was dropped at a place (the server validates it). */
    on_item_drop: (item_id: string, to: Location) => void;
    /** A drag ended on nothing legal: the item springs back. */
    on_cancel: () => void;
    /** A bench part was clicked: focus that bench and level. */
    on_focus_request: (bench_index: number, level: FocusLevel) => void;
    /** An item was right-clicked at a screen position. */
    on_item_context?: (item_id: string, client_x: number, client_y: number) => void;
    /** The pointer entered an item, or left them all. */
    on_item_hover?: (item_id: string | null) => void;
    on_item_double?: (item_id: string) => void;
    /** Whether a dragged item can be fitted to a machine, and the drop that does it. */
    can_mount?: (item_id: string) => boolean; on_item_mount?: (item_id: string, machine_id: string) => void;
}

const DRAG_THRESHOLD_PX = 5;

/** Whether a scene node belongs to an item's group. */
/** The hanger a dragged item would hang on. */
const hung_on = (entry: Parameters<typeof hanger_for>[0] | undefined) => (entry === undefined ? undefined : hanger_for(entry));

function inside_item(node: THREE.Object3D | null): boolean {
    for (let current = node; current !== null; current = current.parent) {
        if (current.name.startsWith('item:')) return true;
    }
    return false;
}

/** A text sprite floating over an item. */
function label_sprite(text: string): THREE.Sprite {
    const canvas = document.createElement('canvas');
    canvas.width = 256; canvas.height = 64;
    const context = canvas.getContext('2d');
    if (context !== null) {
        context.fillStyle = 'rgba(20,22,26,0.75)'; context.fillRect(0, 0, 256, 64);
        context.fillStyle = '#e9ecf1'; context.font = '24px sans-serif'; context.textAlign = 'center'; context.textBaseline = 'middle';
        context.fillText(text.slice(0, 22), 128, 32);
    }
    const sprite = new THREE.Sprite(new THREE.SpriteMaterial({ map: new THREE.CanvasTexture(canvas), depthTest: false }));
    sprite.scale.set(0.24, 0.06, 1);
    return sprite;
}


export class WorkshopScene {
    private readonly renderer: THREE.WebGLRenderer;
    private readonly scene = new THREE.Scene();
    private readonly camera = new THREE.PerspectiveCamera(40, 1, 0.05, 40);
    private readonly raycaster = new THREE.Raycaster();
    private readonly room = new THREE.Group();
    private readonly item_meshes = new Map<string, THREE.Group>();
    private frames: BenchFrame[] = [];
    private catalogue = new Map<string, ShopEntry>();
    private level: FocusLevel = 'overview';
    private bench_index = 0;
    private pose: CameraPose | null = null;
    private from_pose: CameraPose | null = null;
    private to_pose: CameraPose | null = null;
    private transition_start = 0;
    private is_reduced_motion = false;
    private is_high_contrast = false;
    private readonly open_frames = new OpenFrames();
    private readonly outlines: THREE.Group[] = [];
    private hovered: string | null = null;
    private mount_id: string | null = null;
    private selected: string | null = null;
    private group_ids: ReadonlySet<string> = new Set();
    /** Which drawer of each bench is pulled out; one at a time, the top one by default. */
    private readonly open_drawers = new Map<string, number>();
    private last_sync: { workshop: Workshop; catalogue: readonly ShopEntry[]; cables: readonly CableLink[] } | null = null;
    private held: { item_id: string; group: THREE.Group; start_x: number; start_y: number; is_dragging: boolean; yaw_deg: number; turn_deg: number } | null = null;
    private frame_handle = 0;
    private readonly gate = new RenderGate(window);
    private readonly pegboard_texture: THREE.CanvasTexture;
    private readonly bound_down = (event: PointerEvent): void => this.pointer_down(event);
    private readonly bound_move = (event: PointerEvent): void => this.pointer_move(event);
    private readonly bound_wheel = (event: WheelEvent): void => this.wheel(event);
    /** Whether dropped items land on a 50 mm grid (key G). */
    private is_grid_on = false;
    private readonly dwell = new Dwell(action => this.dwelled(action));
    /** The user's zoom of a bench view, per bench and level. */
    private readonly zooms = new Map<string, number>();
    private readonly bound_up = (event: PointerEvent): void => this.pointer_up(event);
    private readonly bound_hover = (event: PointerEvent): void => this.hover(event);
    private readonly bound_context = (event: MouseEvent): void => this.context(event);
    private readonly bound_double = (event: MouseEvent): void => {
        const item_id = this.item_at(event);
        if (item_id !== null) this.events.on_item_double?.(item_id);
    };
    /** Green marker under a dragged item showing where it would land. */
    private marker: THREE.Mesh | null = null;
    /** Leaving the canvas, for instance onto the hover controls, forgets what was under the pointer. */
    private readonly bound_leave = (): void => {
        if (this.hovered === null) return;
        this.hovered = null;
        this.refresh_labels();
        this.events.on_item_hover?.(null);
    };
    private stop_long_press: () => void = () => undefined;
    /** Creates the scene on a canvas. */
    public constructor(private readonly canvas: HTMLCanvasElement, private readonly events: WorkshopSceneEvents) {
        this.renderer = new THREE.WebGLRenderer({ canvas, antialias: true, preserveDrawingBuffer: true });
        this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
        this.set_daylight = install_lights(this.scene);
        this.scene.add(this.room);
        const floor = new THREE.Mesh(new THREE.PlaneGeometry(40, 20), new THREE.MeshStandardMaterial({ color: 0x2a2c33, roughness: 0.95 }));
        floor.rotation.x = -Math.PI / 2;
        this.scene.add(floor);
        this.pegboard_texture = this.make_pegboard_texture();
        canvas.style.touchAction = 'none'; // else the browser takes finger drags to scroll
        canvas.addEventListener('pointerdown', this.bound_down);
        window.addEventListener('wheel', this.bound_wheel, { passive: false });
        window.addEventListener('pointermove', this.bound_move);
        window.addEventListener('pointerup', this.bound_up);
        canvas.addEventListener('pointermove', this.bound_hover);
        canvas.addEventListener('contextmenu', this.bound_context);
        canvas.addEventListener('dblclick', this.bound_double);
        canvas.addEventListener('pointerleave', this.bound_leave);
        // A resting finger is a right click; the item it was about to drag is let go.
        this.stop_long_press = watch_long_press(canvas, event => { this.held = null; this.show_marker(null); this.context(event); });
        this.resize();
        this.loop();
    }

    /** Respects the reduced-motion setting: camera moves become instant. */
    public set_reduced_motion(value: boolean): void { this.is_reduced_motion = value; }

    /** Chooses between the thin and the high-contrast outline. */
    /** Lights the room for a mode (the clock, always day or always night). */
    public set_daylight: (mode: DaylightMode) => void;
    public set_high_contrast(value: boolean): void { this.is_high_contrast = value; this.refresh_labels(); }

    /** The level and bench the camera frames. */
    public get focus(): { level: FocusLevel; bench_index: number } { return { level: this.level, bench_index: this.bench_index }; }

    /** Moves the camera to a bench and level (smoothly, or at once with reduced motion). */
    public focus_on(bench_index: number, level: FocusLevel): void {
        const frame = this.frames[Math.max(0, Math.min(bench_index, this.frames.length - 1))];
        if (frame === undefined) return;
        this.bench_index = this.frames.indexOf(frame);
        this.level = level;
        const aspect = this.camera.aspect;
        this.from_pose = this.pose;
        this.to_pose = pose_for(level, frame, this.camera.fov, aspect, this.frames);
        this.transition_start = performance.now();
        if (this.is_reduced_motion || this.from_pose === null) { this.pose = this.to_pose; this.from_pose = null; this.apply_pose(); }
    }

    /** Rebuilds the room and items from the server state. */
    public sync(workshop: Workshop, catalogue: readonly ShopEntry[], cables: readonly CableLink[] = []): void {
        this.last_sync = { workshop, catalogue, cables };
        this.catalogue = new Map(catalogue.map(entry => [entry.id, entry]));
        this.frames = bench_frames(workshop.slots);
        for (const child of [...this.room.children]) {
            this.room.remove(child);
            if (child !== this.held?.group || !this.held.is_dragging) dispose_visual(child);
        }
        this.item_meshes.clear();
        this.open_frames.clear();
        this.workshop_items = workshop.items;
        this.hovered = null;
        this.frames.forEach((frame, index) => {
            const bench = this.build_bench(frame);
            bench.add(bench_dressing(frame, workshop.slots[index]?.label ?? ''));
            this.room.add(bench);
        });
        // Items fitted to a machine are placed relative to it, so machines are added first.
        const shown = visible_items(workshop).filter(item => typeof item.location === 'string' || !('drawer' in item.location)
            || item.location.drawer.drawer === this.drawer_open(item.location.drawer.slot));
        for (const item of shown.filter(candidate => typeof candidate.location === 'string' || !('on_machine' in candidate.location))) this.add_item(item);
        for (const item of shown.filter(candidate => typeof candidate.location !== 'string' && 'on_machine' in candidate.location)) this.add_item(item);
        for (const cable of cables) this.add_cable(cable);
        // A rebuild during a drag (a drawer opening, a server update) keeps the item in the hand.
        const held = this.held;
        if (held?.is_dragging === true) {
            const fresh = this.item_meshes.get(held.item_id);
            if (fresh !== undefined) { this.room.remove(fresh); dispose_visual(fresh); }
            this.room.add(held.group);
            this.item_meshes.set(held.item_id, held.group);
        }
        this.outlines.length = 0; // Their meshes left with the rest of the room above.
        this.refresh_labels();
        // Benches move when one is added or removed, so the camera is aimed again.
        if (this.frames.length > 0) this.focus_on(this.bench_index, this.level);
    }

    private add_cable(cable: CableLink): void {
        const from = this.item_meshes.get(cable.pendant_id);
        const to = this.item_meshes.get(cable.machine_id);
        if (from === undefined || to === undefined) return;
        const tube = cable_visual(from, to);
        tube.name = `cable:${cable.pendant_id}`;
        this.room.add(tube);
    }

    /** Stops rendering and releases GPU resources. */
    public dispose(): void {
        cancelAnimationFrame(this.frame_handle); this.gate.dispose();
        this.canvas.removeEventListener('pointerdown', this.bound_down);
        window.removeEventListener('wheel', this.bound_wheel);
        window.removeEventListener('pointermove', this.bound_move);
        window.removeEventListener('pointerup', this.bound_up);
        this.canvas.removeEventListener('pointermove', this.bound_hover);
        this.canvas.removeEventListener('contextmenu', this.bound_context);
        this.canvas.removeEventListener('dblclick', this.bound_double);
        this.canvas.removeEventListener('pointerleave', this.bound_leave);
        this.stop_long_press();
        this.pegboard_texture.dispose();
        this.renderer.dispose();
    }

    /** Fits the renderer to the canvas size and re-frames the camera. */
    public resize(): void {
        const width = this.canvas.clientWidth || 800;
        const height = this.canvas.clientHeight || 450;
        this.renderer.setSize(width, height, false);
        this.camera.aspect = width / height;
        this.camera.updateProjectionMatrix();
        if (this.frames.length > 0 && this.to_pose !== null) this.focus_on(this.bench_index, this.level);
    }

    /** Screen position (in canvas pixels) of an item, for overlays and tests; null when it is not drawn. */
    public screen_position(item_id: string): { x: number; y: number } | null {
        const group = this.item_meshes.get(item_id);
        if (group === undefined) return null;
        const point = group.position.clone().project(this.camera);
        return { x: ((point.x + 1) / 2) * this.canvas.clientWidth, y: ((1 - point.y) / 2) * this.canvas.clientHeight };
    }

    private make_pegboard_texture(): THREE.CanvasTexture {
        const canvas = document.createElement('canvas');
        canvas.width = 32; canvas.height = 32;
        const context = canvas.getContext('2d');
        if (context !== null) {
            context.fillStyle = '#8a7a60'; context.fillRect(0, 0, 32, 32);
            context.fillStyle = '#2b251c'; context.beginPath(); context.arc(16, 16, 4, 0, Math.PI * 2); context.fill();
        }
        const texture = new THREE.CanvasTexture(canvas);
        texture.wrapS = THREE.RepeatWrapping; texture.wrapT = THREE.RepeatWrapping;
        return texture;
    }

    private build_bench(frame: BenchFrame): THREE.Group {
        const group = new THREE.Group();
        group.name = `bench:${frame.slot_id}`;
        const wood = new THREE.MeshStandardMaterial({ color: 0xb08a5a, roughness: 0.7 });
        const top = new THREE.Mesh(new THREE.BoxGeometry(frame.width, WORKSHOP_TUNING.top_thickness_m, frame.depth), wood);
        top.position.set(frame.left_x + frame.width / 2, frame.height - WORKSHOP_TUNING.top_thickness_m / 2, 0);
        top.name = 'top';
        group.add(top);
        if (frame.leg_m > 0) {
            // A machine table: four square aluminium legs and a frame under the wooden top.
            const metal = new THREE.MeshStandardMaterial({ color: 0xb9c0c8, metalness: 0.6, roughness: 0.4 });
            const leg_height = frame.height - WORKSHOP_TUNING.top_thickness_m;
            const inset = frame.leg_m / 2 + 0.02;
            for (const sx of [-1, 1]) for (const sz of [-1, 1]) {
                const leg = new THREE.Mesh(new THREE.BoxGeometry(frame.leg_m, leg_height, frame.leg_m), metal);
                leg.position.set(frame.left_x + frame.width / 2 + sx * (frame.width / 2 - inset), leg_height / 2, sz * (frame.depth / 2 - inset));
                group.add(leg);
            }
            for (const sz of [-1, 1]) {
                const rail = new THREE.Mesh(new THREE.BoxGeometry(frame.width - 2 * inset, frame.leg_m, frame.leg_m), metal);
                rail.position.set(frame.left_x + frame.width / 2, leg_height - frame.leg_m / 2, sz * (frame.depth / 2 - inset));
                group.add(rail);
            }
        }
        const wall_height = frame.wall_rows * WORKSHOP_TUNING.wall_pitch_m;
        const wall_texture = this.pegboard_texture.clone();
        wall_texture.needsUpdate = true;
        wall_texture.repeat.set(frame.wall_columns, frame.wall_rows);
        const wall = new THREE.Mesh(new THREE.PlaneGeometry(frame.wall_columns * WORKSHOP_TUNING.wall_pitch_m, wall_height), new THREE.MeshStandardMaterial({ map: wall_texture }));
        wall.position.set(frame.left_x + (frame.wall_columns * WORKSHOP_TUNING.wall_pitch_m) / 2, wall_top_y(frame) - wall_height / 2, -frame.depth / 2 + 0.01);
        wall.name = 'wall';
        group.add(wall);
        const unit = WORKSHOP_TUNING.drawer_unit_height_m;
        for (let index = 0; index < frame.drawer_count; index += 1) {
            const height = unit / frame.drawer_count;
            const front = new THREE.Mesh(new THREE.BoxGeometry(frame.width - 0.04, height - 0.012, 0.02), new THREE.MeshStandardMaterial({ color: 0x5b6470, roughness: 0.6 }));
            front.position.set(frame.left_x + frame.width / 2, frame.height - WORKSHOP_TUNING.top_thickness_m - (index + 0.5) * height, frame.depth / 2);
            front.name = `drawer:${index}`;
            group.add(front);
            // The open tray: a shallow pan pulled out of the front so items inside the drawer can be seen and dropped on it.
            const tray = new THREE.Mesh(new THREE.BoxGeometry(frame.width - 0.06, 0.012, DRAWER_TRAY_M), new THREE.MeshStandardMaterial({ color: 0x3f4752, roughness: 0.7 }));
            tray.position.set(front.position.x, front.position.y - height / 2 + 0.01, frame.depth / 2 + 0.02 + DRAWER_TRAY_M / 2);
            tray.name = `drawer:${index}`;
            if (index === this.drawer_open(frame.slot_id)) group.add(tray);
        }
        return group;
    }

    /** World centre of an item: on a bench, wall or drawer from the layout, on a machine from the machine's own group. */
    private centre_of(item: Item, entry: ShopEntry): { x: number; y: number; z: number } | null {
        if (typeof item.location !== 'string' && 'on_machine' in item.location) {
            const host = this.item_meshes.get(item.location.on_machine.machine);
            const host_entry = this.catalogue.get(this.host_catalogue_id(item.location.on_machine.machine));
            if (host === undefined || host_entry === undefined) return null;
            return on_machine_centre({ x: host.position.x, y: host.position.y, z: host.position.z }, host_entry.size_mm, item.location.on_machine.mount, entry.size_mm);
        }
        return item_centre(this.frames, item.location, entry.size_mm);
    }

    private workshop_items: Record<string, Item | undefined> = {};
    private host_catalogue_id(item_id: string): string { return this.workshop_items[item_id]?.catalogue_id ?? ''; }

    private add_item(item: Item): void {
        const entry = this.catalogue.get(item.catalogue_id);
        if (entry === undefined) return;
        const h = entry.size_mm[2] / 1000;
        const centre = this.centre_of(item, entry);
        if (centre === null) return;
        const group = new THREE.Group();
        group.name = `item:${item.item_id}`;
        group.add(build_item_visual(entry));
        const tag = label_sprite(item.name + (item.state.powered ? ' (on)' : ''));
        tag.name = 'label';
        tag.position.set(0, h / 2 + 0.06, 0);
        tag.visible = item.item_id === this.selected || item.item_id === this.hovered;
        group.add(tag);
        if (entry.kind === 'machine') group.add(build_stack_light(stack_light_state(item), h, entry.size_mm[0] / 1000));
        if (typeof item.location !== 'string' && 'wall' in item.location) group.add(build_hanger(item.location.wall.hanger, h, entry.size_mm[1] / 1000));
        group.position.set(centre.x, centre.y, centre.z);
        if ('surface' in (typeof item.location === 'string' ? {} : item.location)) {
            const surface = (item.location as { surface: { yaw_deg: number } }).surface;
            group.rotation.y = -(surface.yaw_deg * Math.PI) / 180;
        }
        group.userData = { item_id: item.item_id };
        this.room.add(group);
        this.item_meshes.set(item.item_id, group);
        const body = group.children.find(child => child.name !== 'label');
        if (entry.kind === 'machine' && body !== undefined) this.open_frames.add(item.item_id, group, body);
    }

    private zoom_key(): string { return `${this.frames[this.bench_index]?.slot_id ?? ''}:${this.level}`; }
    /** A PNG of what the camera sees now. */
    public photo(): string {
        this.renderer.render(this.scene, this.camera);
        return this.canvas.toDataURL('image/png');
    }

    /** Puts the current view back to its standard framing. */
    public reset_view(): void {
        this.zooms.delete(this.zoom_key());
        this.apply_pose();
    }

    private apply_pose(): void {
        if (this.pose === null) return;
        const { eye, target } = this.pose;
        const zoom = this.zooms.get(this.zoom_key()) ?? 1;
        this.camera.position.set(target.x + (eye.x - target.x) * zoom, target.y + (eye.y - target.y) * zoom, target.z + (eye.z - target.z) * zoom);
        this.camera.lookAt(this.pose.target.x, this.pose.target.y, this.pose.target.z);
    }

    private loop = (): void => {
        this.frame_handle = requestAnimationFrame(this.loop);
        if (this.from_pose !== null && this.to_pose !== null) {
            const t = Math.min(1, (performance.now() - this.transition_start) / WORKSHOP_TUNING.camera_ms);
            this.pose = blend(this.from_pose, this.to_pose, t);
            if (t >= 1) { this.pose = this.to_pose; this.from_pose = null; }
        }
        this.apply_pose();
        if (this.gate.should_draw(this.from_pose !== null)) this.renderer.render(this.scene, this.camera);
    };

    private set_ray(event: PointerEvent): void {
        const rect = this.canvas.getBoundingClientRect();
        const ndc = new THREE.Vector2(((event.clientX - rect.left) / rect.width) * 2 - 1, -(((event.clientY - rect.top) / rect.height) * 2 - 1));
        this.raycaster.setFromCamera(ndc, this.camera);
    }

    private pick_item(): string | null {
        const groups = [...this.item_meshes.values()];
        const hit = this.raycaster.intersectObjects(groups, true)[0];
        let node: THREE.Object3D | null = hit?.object ?? null;
        while (node !== null) {
            const id = (node.userData as { item_id?: string }).item_id;
            if (id !== undefined) return id;
            node = node.parent;
        }
        return hit === undefined ? this.open_frames.pick(this.raycaster.ray) : null;
    }

    private pointer_down(event: PointerEvent): void {
        if (event.button !== 0) return;
        this.set_ray(event);
        const item_id = this.pick_item();
        if (item_id !== null) {
            const group = this.item_meshes.get(item_id);
            if (group !== undefined) this.held = { item_id, group, start_x: event.clientX, start_y: event.clientY, is_dragging: false, yaw_deg: (-group.rotation.y * 180) / Math.PI, turn_deg: 0 };
            return;
        }
        const part = this.raycaster.intersectObjects(this.room.children, true).find(hit => ['top', 'wall'].includes(hit.object.name) || hit.object.name.startsWith('drawer:'));
        if (part === undefined) return;
        const bench = part.object.parent?.name.replace('bench:', '') ?? '';
        const index = this.frames.findIndex(frame => frame.slot_id === bench);
        if (index < 0) return;
        const level: FocusLevel = part.object.name === 'top' ? 'surface' : part.object.name === 'wall' ? 'wall' : 'drawers';
        if (part.object.name.startsWith('drawer:')) this.open_drawer(bench, Number(part.object.name.slice('drawer:'.length)));
        this.events.on_focus_request(index, level);
        // On a bench top seen from above, dragging over empty table selects what the box covers.
        if (level === 'surface' && this.level === 'surface') drag_box(event, (a, b) => {
            if (Math.hypot(b.x - a.x, b.y - a.y) >= DRAG_THRESHOLD_PX) this.events.on_box_select(ids_in_box(this.item_meshes, this.camera, this.canvas.getBoundingClientRect(), a, b));
        });
    }

    /** Turns the grid snap on or off and returns the new state. */
    public toggle_grid(): boolean { return (this.is_grid_on = !this.is_grid_on); }

    /** While holding an item the wheel turns it (Shift: 1 degree); otherwise it zooms between one bench and the row. */
    private wheel(event: WheelEvent): void {
        const held = this.held;
        // Browsers report a Shift+wheel as horizontal scrolling.
        const delta = event.deltaY !== 0 ? event.deltaY : event.deltaX;
        if (held !== null) {
            event.preventDefault();
            held.turn_deg += Math.sign(delta) * (event.shiftKey ? 1 : 15);
            held.group.rotation.y = -((held.yaw_deg + held.turn_deg) * Math.PI) / 180;
            return;
        }
        if (event.target !== this.canvas) return;
        event.preventDefault();
        if (this.level === 'overview' && delta > 0 && (this.zooms.get(this.zoom_key()) ?? 1) >= 1) this.events.on_focus_request(this.bench_index, 'row');
        else if (this.level === 'row' && delta < 0) this.events.on_focus_request(this.bench_index, 'overview');
        else if (this.level !== 'row') {
            // Zoom in and, up to the standard framing, back out (the overview keeps its wheel-out for the row).
            const zoom = Math.max(0.4, Math.min(1, (this.zooms.get(this.zoom_key()) ?? 1) * (delta > 0 ? 1.12 : 1 / 1.12)));
            this.zooms.set(this.zoom_key(), zoom);
            this.apply_pose();
        }
    }

    /** Shows the name label of the item under the pointer, and only of that one (plus the selected item). */
    private hover(event: PointerEvent): void {
        if (this.held !== null) return;
        this.set_ray(event);
        const id = this.pick_item();
        if (id === this.hovered) return;
        this.hovered = id;
        this.canvas.style.cursor = id === null ? '' : 'pointer';
        this.refresh_labels();
        this.events.on_item_hover?.(id);
    }

    /** The drawer of a bench that is pulled out. */
    public drawer_open(slot_id: string): number { return this.open_drawers.get(slot_id) ?? 0; }

    /** Pulls one drawer of a bench out and pushes the others in. */
    public open_drawer(slot_id: string, drawer: number): void {
        if (this.drawer_open(slot_id) === drawer) return;
        this.open_drawers.set(slot_id, drawer);
        const last = this.last_sync;
        if (last !== null) this.sync(last.workshop, last.catalogue, last.cables);
    }

    /** The item whose label stays visible (the one the page has selected), or none. */
    public set_selected(item_id: string | null): void {
        this.selected = item_id;
        const location = item_id === null ? undefined : this.workshop_items[item_id]?.location;
        if (location !== undefined && typeof location !== 'string' && 'drawer' in location) this.open_drawer(location.drawer.slot, location.drawer.drawer);
        this.refresh_labels();
    }

    /** Items selected together; each is outlined. */
    public set_group(item_ids: ReadonlySet<string>): void { this.group_ids = item_ids; this.refresh_outlines(); }

    private refresh_labels(): void {
        for (const [id, group] of this.item_meshes) {
            const label = group.getObjectByName('label');
            if (label !== undefined) label.visible = id === this.hovered || id === this.selected;
        }
        this.refresh_outlines();
    }

    private refresh_outlines(): void {
        for (const outline of this.outlines.splice(0)) { this.room.remove(outline); dispose_visual(outline); }
        for (const id of new Set([this.hovered, this.selected, this.mount_id, ...this.group_ids])) {
            const group = id === null ? undefined : this.item_meshes.get(id);
            const body = group?.children.find(child => child.name !== 'label');
            if (body === undefined) continue;
            group?.updateWorldMatrix(true, true);
            const outline = build_outline(body, this.is_high_contrast);
            this.outlines.push(outline);
            this.room.add(outline);
        }
    }

    private context(event: MouseEvent): void {
        event.preventDefault();
        const item_id = this.item_at(event);
        if (item_id !== null) this.events.on_item_context?.(item_id, event.clientX, event.clientY);
    }

    private item_at(event: MouseEvent): string | null {
        const rect = this.canvas.getBoundingClientRect();
        this.raycaster.setFromCamera(new THREE.Vector2(((event.clientX - rect.left) / rect.width) * 2 - 1, -(((event.clientY - rect.top) / rect.height) * 2 - 1)), this.camera);
        return this.pick_item();
    }

    /** Shows or moves the landing marker (a flat translucent square), or removes it with null. */
    private show_marker(point: THREE.Vector3 | null): void {
        if (point === null) {
            if (this.marker !== null) { this.room.remove(this.marker); dispose_visual(this.marker); this.marker = null; }
            return;
        }
        if (this.marker === null) {
            this.marker = new THREE.Mesh(new THREE.PlaneGeometry(0.1, 0.1), new THREE.MeshBasicMaterial({ color: 0x3ddc97, transparent: true, opacity: 0.55, depthTest: false }));
            this.marker.rotation.x = -Math.PI / 2;
            this.marker.name = 'drop_marker';
            this.marker.renderOrder = 5;
            this.room.add(this.marker);
        }
        this.marker.position.set(point.x, point.y + 0.003, point.z);
    }

    private pointer_move(event: PointerEvent): void {
        const held = this.held;
        if (held === null) return;
        if (!held.is_dragging && Math.hypot(event.clientX - held.start_x, event.clientY - held.start_y) < DRAG_THRESHOLD_PX) return;
        held.is_dragging = true;
        this.set_ray(event);
        const parts = this.raycaster.intersectObjects(this.room.children, true).filter(hit => !inside_item(hit.object));
        const hit = parts[0];
        if (hit !== undefined) held.group.position.set(hit.point.x, hit.point.y + WORKSHOP_TUNING.pick_lift_m + 0.05, hit.point.z + 0.05);
        const target_part = parts.find(candidate => candidate.object.name === 'top' || candidate.object.name === 'wall' || candidate.object.name.startsWith('drawer:'));
        this.show_marker(target_part === undefined ? null : target_part.point);
        // A drawer front under the pointer wins over mounting. A wall does not: seen from the front, a machine's open frame
        // always has the wall behind it, so the wall would otherwise make mounting impossible (hang items from another angle).
        const is_wall_or_drawer = target_part?.object.name.startsWith('drawer:') === true;
        this.set_mount(is_wall_or_drawer ? null : this.open_frames.mount_under(this.raycaster.ray, held.item_id, this.events.can_mount?.(held.item_id) === true));
        const rect = this.canvas.getBoundingClientRect();
        const front = target_part?.object.name.startsWith('drawer:') === true ? Number(target_part.object.name.slice('drawer:'.length)) : null;
        const slot_id = this.frames[this.bench_index]?.slot_id ?? '';
        this.dwell.update(dwell_zone((event.clientX - rect.left) / rect.width, (event.clientY - rect.top) / rect.height, this.level, front, this.drawer_open(slot_id)));
    }

    private set_mount(machine_id: string | null): void {
        if (machine_id === this.mount_id) return;
        this.mount_id = machine_id;
        this.refresh_outlines();
    }

    private dwelled(action: DwellAction): void {
        if (this.held === null) return;
        if (action.kind === 'level') this.events.on_focus_request(this.bench_index, action.level);
        else if (action.kind === 'drawer') this.open_drawer(this.frames[this.bench_index]?.slot_id ?? '', action.drawer);
        else if (this.frames[this.bench_index + action.step] !== undefined) this.events.on_focus_request(this.bench_index + action.step, this.level);
    }

    private pointer_up(event: PointerEvent): void {
        const held = this.held;
        this.held = null;
        this.dwell.stop();
        this.show_marker(null);
        if (held === null) return;
        if (!held.is_dragging) { this.events.on_item_click(held.item_id, event.shiftKey); return; }
        this.set_ray(event);
        const mount = this.mount_id;
        this.set_mount(null);
        if (mount !== null) { this.events.on_item_mount?.(held.item_id, mount); return; }
        const target = drop_target(this.raycaster.intersectObjects(this.room.children, true).filter(hit => !inside_item(hit.object)), this.frames, this.is_grid_on, (((held.yaw_deg + held.turn_deg) % 360) + 360) % 360, hung_on(this.catalogue.get(this.workshop_items[held.item_id]?.catalogue_id ?? '')));
        if (target !== null) this.events.on_item_drop(held.item_id, target);
        else this.events.on_cancel();
    }
}
