// External
import * as THREE from 'three';
// Ours
import type { ShopEntry, Item, Workshop } from '@shared-types/generated';
import type { MachineDefinition } from '@shared-types/generated';
import type { FocusLevel } from '../../workshop/tuning';
import { pose_for } from './camera_levels';
import { install_lights } from './daylight';
import { build_item_group } from './item_group';
import { RoomWorld } from './room_world';
import { CURSORS } from './cursors';
import { MachineModels } from './machine_models';
import { ToolRail } from './tool_rail';
import { ESTOP, ROCKER } from './power_rocker';
import type { DaylightMode } from './daylight';
import { dispose_visual } from './item_visual';
import { watch_long_press } from './long_press';
import { OpenFrames } from './open_frames';
import { bench_frames, visible_items } from './workshop_layout';
import { item_world_centre } from './item_world_centre';
import { ViewShift, panel_tag_at } from '../panel_pick';
import type { BenchFrame } from './workshop_layout';
import type { CableLink } from '../../workshop/links';
import { bench_dressing } from './bench_dressing';
import { plate_slot_under } from './plate_pick';
import { build_lamp, lamp_model_of, saved_pose } from './task_lamp';
import { show_grips } from './task_lamp_grips';
import { LampHand, lamp_head_screen, relight_lamp, rig_of } from './task_lamp_hand';
import { Dwell, dwell_zone } from './drag_dwell';
import type { DwellAction } from './drag_dwell';
import { drag_box, ids_in_box } from './box_select';
import { lay_cables } from './cable_visual';
import { item_hint } from '../../workshop/item_hint';
import { RenderGate } from './render_gate';
import { Hand } from './hand';
import { Glide } from './glide';
import { build_bench, make_pegboard_texture } from './bench_build';
import { item_screen_position } from './item_screen';
import { ListenerSet } from './listener_set';
import { wheel_intent } from './wheel_intent';
import { bench_part_click, DrawerControl, first_bench_part } from './drawer_control';
import { HOOD, HOOD_WORDS, Lids } from './laptop_lid';
import { Mechanisms } from './mechanisms';
import { RoomCamera } from './room_camera';
import { RoomMarks } from './room_marks';
import { parcel_pose, tray_items } from './machine_view';
import { MachineStage } from './machine_stage';
import { StageFocus } from './stage_focus';
import { WorkBeds } from './work_beds';
import { ParcelOpening } from './parcel_opening';
import type { PropState } from './room_props';
import type { UnboxPlan } from '../../workshop/unbox_plan';
import type { WorkshopSceneEvents } from './scene_events';

export type { WorkshopSceneEvents } from './scene_events';

const DRAG_THRESHOLD_PX = 5;

/** Whether a mesh is part of a machine's drawn model (the holder the model is mounted in is named `model`). */
function is_in_model(node: THREE.Object3D | undefined): boolean {
    for (let at = node ?? null; at !== null; at = at.parent) if (at.name === 'model') return true;
    return false;
}

export class WorkshopScene {
    private readonly renderer: THREE.WebGLRenderer;
    private readonly stage_focus: StageFocus;
    private readonly stage = new MachineStage();
    private orbit_from: { x: number; y: number } | null = null;
    private readonly scene = new THREE.Scene();
    public readonly eye = new RoomCamera(() => this.view?.item_id ?? `${this.frames[this.bench_index]?.slot_id ?? ''}:${this.level}`);
    private readonly raycaster = new THREE.Raycaster();
    public readonly room = new THREE.Group();
    private readonly item_meshes = new Map<string, THREE.Group>();
    private frames: BenchFrame[] = [];
    private readonly shift = new ViewShift(() => this.eye.camera); private panel_tag = (): string | null => panel_tag_at(this.raycaster, [...this.item_meshes.values()]);
    private catalogue = new Map<string, ShopEntry>();
    private level: FocusLevel = 'overview';
    private bench_index = 0;
    private is_high_contrast = false;
    private readonly open_frames = new OpenFrames();
    private readonly lids = new Lids();
    private readonly mechanisms = new Mechanisms();
    private readonly marks: RoomMarks;
    private hovered: string | null = null;
    private mount_id: string | null = null;
    private selected: string | null = null;
    private group_ids: ReadonlySet<string> = new Set();
    /** Which drawer of each bench is pulled out (one at a time, all shut at first) and how far. */
    private readonly drawers = new DrawerControl({
        room: this.room, is_reduced_motion: () => this.eye.is_reduced_motion, frames: () => this.frames, resync: () => this.resync(), on_change: (slot_id, drawer) => this.events.on_drawer_change?.(slot_id, drawer),
        reaim: slot_id => { if (this.level === 'drawers' && this.view === null && this.frames[this.bench_index]?.slot_id === slot_id) this.focus_on(this.bench_index, 'drawers'); },
        wake: () => this.gate.wake(),
    });
    private last_sync: { workshop: Workshop; catalogue: readonly ShopEntry[]; cables: readonly CableLink[] } | null = null;
    private readonly hand: Hand;
    public readonly rail = new ToolRail();
    private readonly glide = new Glide();
    private readonly lamp_hand = new LampHand();
    public readonly models = new MachineModels(); // Machines drawn from their definitions.
    private readonly bound_abort = (event: Event): void => { this.orbit_from = null; this.hand.abort(event); if (event.type !== 'keydown') this.lamp_hand.release(); };
    /** The one thing the camera is close in on: a machine, or a parcel being opened. */
    public view: { kind: 'machine' | 'parcel'; item_id: string } | null = null;
    private opening: ParcelOpening | null = null;
    private readonly beds = new WorkBeds(this.item_meshes, id => this.catalogue.get(this.host_catalogue_id(id)), id => this.workshop_items[id]);
    private frame_handle = 0;
    public readonly world: RoomWorld;
    private readonly gate = new RenderGate(window);
    private readonly pegboard_texture: THREE.CanvasTexture;
    private readonly listeners = new ListenerSet();
    private readonly bound_down = (event: PointerEvent): void => this.pointer_down(event);
    private readonly bound_move = (event: PointerEvent): void => this.pointer_move(event);
    private readonly bound_wheel = (event: WheelEvent): void => this.wheel(event);
    /** Whether dropped items land on a 50 mm grid (key G). */
    private is_grid_on = false;
    private readonly dwell = new Dwell(action => this.dwelled(action));
    private readonly bound_up = (event: PointerEvent): void => this.pointer_up(event);
    private readonly bound_hover = (event: PointerEvent): void => this.hover(event);
    private readonly bound_context = (event: MouseEvent): void => this.context(event);
    private readonly bound_double = (event: MouseEvent): void => { this.set_ray(event); const slot_id = plate_slot_under(this.raycaster, this.room); if (slot_id !== null) { this.events.on_plate_double?.(slot_id); return; } const item_id = this.item_at(event); if (item_id !== null) this.events.on_item_double?.(item_id); };
    /** Leaving the canvas, for instance onto the hover controls, forgets what was under the pointer. */
    private readonly bound_leave = (): void => {
        this.events.on_hint?.(null);
        if (this.hovered === null) return;
        this.hovered = null;
        this.refresh_labels();
        this.events.on_item_hover?.(null);
    };
    private stop_long_press: () => void = () => undefined;
    /** Creates the scene on a canvas. */
    public constructor(public readonly canvas: HTMLCanvasElement, private readonly events: WorkshopSceneEvents) {
        this.renderer = new THREE.WebGLRenderer({ canvas, antialias: true, preserveDrawingBuffer: true });
        this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
        this.stage_focus = new StageFocus(this.renderer);
        const light = install_lights(this.scene);
        this.world = new RoomWorld(this.scene, this.renderer);
        this.set_daylight = mode => { light(mode); this.world.tick(mode); this.gate.wake(); };
        this.scene.add(this.room);
        this.marks = new RoomMarks(this.room, this.item_meshes);
        this.hand = new Hand({
            canvas, events,
            room: this.room,
            meshes: this.item_meshes,
            frames: () => this.frames,
            workshop: () => this.last_sync?.workshop,
            entry_of: id => this.catalogue.get(id),
            is_lid_open: id => this.lids.is_open(id),
            is_grid_on: () => this.is_grid_on,
            stage: () => this.view?.item_id ?? null,
            // A drawer front under the pointer wins over mounting. A wall does not: seen from the front, a machine's open
            // frame always has the wall behind it, so the wall would otherwise make mounting impossible.
            mount_under: (item_id, ray, is_wall_or_drawer, is_on_tray) => {
                const is_fittable = events.can_mount?.(item_id) === true;
                const stage = this.view?.item_id;
                if (stage !== undefined) return !is_on_tray && is_fittable && this.beds.is_over_machine(stage, ray) ? stage : null;
                return is_wall_or_drawer ? null : this.open_frames.mount_under(ray, item_id, is_fittable);
            },
            beds: () => this.beds,
            cables_moved: () => lay_cables(this.room, this.item_meshes, this.last_sync?.cables ?? []),
            is_over_bin: ray => this.world.props.pick(ray) === 'bin',
            glide: this.glide,
            group_ids: () => this.group_ids,
            aim: event => { this.set_ray(event); return this.raycaster; },
            picked_up: group => { this.refresh_labels(); this.world.juice.squash(group, 0.12); },
            set_mount: id => this.set_mount(id),
            dragged: (event, ray) => this.drawer_dwell(event, ray),
            put_down: id => { this.dwell.stop(); this.refresh_labels(); if (id !== null) this.world.landed(id); },
            bin_lid: () => this.world.press('bin'),
        });
        this.pegboard_texture = make_pegboard_texture();
        canvas.style.touchAction = 'none'; // else the browser takes finger drags to scroll
        this.listeners.add(canvas, 'pointerdown', this.bound_down as EventListener);
        this.listeners.add(window, 'wheel', this.bound_wheel as EventListener, { passive: false });
        this.listeners.add(window, 'pointermove', this.bound_move as EventListener);
        this.listeners.add(window, 'pointerup', this.bound_up as EventListener);
        this.listeners.add(canvas, 'pointermove', this.bound_hover as EventListener);
        this.listeners.add(canvas, 'contextmenu', this.bound_context as EventListener);
        this.listeners.add(canvas, 'dblclick', this.bound_double as EventListener);
        this.listeners.add(canvas, 'pointerleave', this.bound_leave);
        // A resting finger is a right click; the item it was about to drag is let go.
        this.stop_long_press = watch_long_press(canvas, event => { this.hand.forget(); this.context(event); });
        this.listeners.add(window, 'keydown', this.bound_abort, { capture: true });
        this.listeners.add(window, 'pointercancel', this.bound_abort);
        this.listeners.add(window, 'blur', this.bound_abort);
        this.resize();
        this.loop();
    }
    /** Respects the reduced-motion setting: camera moves become instant. */
    public set_reduced_motion(value: boolean): void { this.eye.is_reduced_motion = value; this.world.juice.is_reduced_motion = value; }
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
        const was_close = this.view !== null;
        this.leave_close_view();
        this.eye.go(pose_for(level, frame, this.eye.camera.fov, this.eye.camera.aspect, this.frames, this.drawers.wanted(frame.slot_id)));
        if (was_close) this.resync();
    }

    /** Aims the camera again at whatever it is looking at, after the room or the window changed. */
    private aim(): void {
        if (this.view === null) { this.focus_on(this.bench_index, this.level); return; }
        const group = this.item_meshes.get(this.view.item_id);
        const entry = this.catalogue.get(this.host_catalogue_id(this.view.item_id));
        if (group === undefined || entry === undefined) { this.leave_close_view(); this.focus_on(this.bench_index, this.level); return; }
        const { fov, aspect } = this.eye.camera;
        if (this.view.kind === 'machine') {
            this.stage.prepare(this.view.item_id, this.item_meshes, this.workshop_items, id => this.catalogue.get(this.host_catalogue_id(id))?.kind === 'machine');
            this.eye.go(this.stage.pose(fov, aspect));
        } else this.eye.go(parcel_pose(group.position, entry.size_mm, fov, aspect));
    }

    private leave_close_view(): void { this.view = null; this.opening = null; this.canvas.style.cursor = ''; }

    private resync(): void { if (this.last_sync !== null) this.sync(this.last_sync.workshop, this.last_sync.catalogue, this.last_sync.cables); }

    /** Moves the camera in on a machine: the same room, with its loose blanks and workholding laid out in front. */
    public enter_machine(item_id: string): void {
        this.leave_close_view();
        this.stage.reset();
        this.view = { kind: 'machine', item_id }; this.lids.set(item_id, true);
        this.selected = null;
        this.resync();
    }

    /** Takes up the tool for a parcel and moves in on it. */
    public start_unbox(item_id: string, plan: UnboxPlan): void {
        const entry = this.catalogue.get(this.host_catalogue_id(item_id));
        if (entry === undefined) return;
        const [w, d, h] = entry.size_mm.map(v => v / 1000) as [number, number, number];
        this.leave_close_view();
        this.view = { kind: 'parcel', item_id };
        this.opening = new ParcelOpening(item_id, plan, [w, d, h], sound => this.events.on_part_sound?.(sound));
        this.canvas.style.cursor = this.opening.cursor;
        this.resync();
    }

    /** Back from a close view to the bench. */
    public leave_view(): void {
        if (this.view === null) return;
        this.leave_close_view();
        this.resync();
        this.focus_on(this.bench_index, this.level);
    }

    /** Test aid: the first few things under a screen point, each as its chain of node names up to the room. */
    public hit_chain(x: number, y: number): string[] {
        const ray = new THREE.Raycaster();
        ray.setFromCamera(new THREE.Vector2((x / this.canvas.clientWidth) * 2 - 1, 1 - (y / this.canvas.clientHeight) * 2), this.eye.camera);
        return ray.intersectObjects(this.room.children, true).slice(0, 4).map(hit => { const chain: string[] = []; let node: THREE.Object3D | null = hit.object; while (node !== null && chain.length < 6) { chain.push(node.name); node = node.parent; } return chain.join('<'); });
    }

    public is_lid_open(item_id: string): boolean { return this.lids.is_open(item_id); }

    public set_lid(item_id: string, is_open: boolean): void { this.lids.set(item_id, is_open); }
    public plate_looks: ReadonlyMap<string, import('../../workshop/plate_style').PlateLook> = new Map(); // by slot id, used at the next `sync`
    /** Rebuilds the room and items from the server state. */
    public sync(workshop: Workshop, catalogue: readonly ShopEntry[], cables: readonly CableLink[] = []): void {
        this.last_sync = { workshop, catalogue, cables };
        this.catalogue = new Map(catalogue.map(entry => [entry.id, entry]));
        this.frames = bench_frames(workshop.slots);
        const before = this.glide.remember(this.item_meshes);
        this.models.detach();
        for (const child of [...this.room.children]) {
            this.room.remove(child);
            if (!this.hand.holds(child)) dispose_visual(child);
        }
        this.item_meshes.clear();
        this.open_frames.clear();
        this.workshop_items = workshop.items;
        this.drawers.reveal(this.selected === null ? undefined : workshop.items[this.selected]);
        this.hovered = null;
        this.events.on_hint?.(null);
        this.frames.forEach((frame, index) => this.room.add(build_bench(frame, this.pegboard_texture, this.drawers.pose(frame.slot_id)).add(bench_dressing(frame, workshop.slots[index]?.label ?? '', this.plate_looks.get(frame.slot_id)))));
        // Items fitted to a machine are placed relative to it, so machines are added first.
        const host = this.view?.kind === 'machine' ? this.view.item_id : null;
        const host_entry = host === null ? undefined : this.catalogue.get(this.host_catalogue_id(host));
        const loose = host_entry === undefined ? [] : tray_items(visible_items(workshop), this.catalogue, host_entry.size_mm);
        const shown = visible_items(workshop).filter(item => typeof item.location === 'string' || !('drawer' in item.location)
            || loose.includes(item) || this.drawers.shows_items(item.location.drawer.slot, item.location.drawer.drawer));
        for (const item of shown.filter(candidate => typeof candidate.location === 'string' || !('on_machine' in candidate.location))) this.add_item(item);
        this.models.dress(this.item_meshes, id => this.catalogue.get(this.host_catalogue_id(id))?.size_mm);
        for (const item of shown.filter(candidate => typeof candidate.location !== 'string' && 'on_machine' in candidate.location)) this.add_item(item);
        lay_cables(this.room, this.item_meshes, cables);
        if (host !== null) this.beds.lay_tray(this.room, host, loose);
        this.rail.lay(this.room, host === null ? undefined : this.item_meshes.get(host), host_entry?.size_mm, host === null ? [] : this.events.instruments?.(host), this.events.absent_tools?.());
        this.marks.forget(); // Their meshes left with the rest of the room above.
        this.relight_lamps(true);
        this.refresh_labels();
        if (this.view?.kind === 'parcel') {
            const parcel = this.item_meshes.get(this.view.item_id);
            if (parcel === undefined) this.leave_close_view(); else this.opening?.attach(parcel);
        }
        this.world.after_sync(this.frames, this.room, this.item_meshes, workshop);
        // A rebuild during a drag (a drawer opening, a server update) keeps the things in the hand.
        if (!this.hand.reattach()) this.glide.start(this.item_meshes, before, this.eye.is_reduced_motion);
        // Benches move when one is added or removed, so the camera is aimed again.
        if (this.frames.length > 0) this.aim();
    }

    /** A machine's definition arrived: the room is rebuilt with the real machine in place of the generic one. */
    public define_machine(item_id: string, definition: MachineDefinition): void { this.models.define(item_id, definition); this.resync(); this.gate.wake(); }

    /** Stops rendering and releases GPU resources. */
    public dispose(): void {
        cancelAnimationFrame(this.frame_handle); this.gate.dispose(); this.models.dispose();
        this.listeners.clear();
        this.stop_long_press();
        this.world.juice.dispose();
        this.pegboard_texture.dispose();
        this.stage_focus.dispose();
        this.renderer.dispose();
    }

    /** Fits the renderer to the canvas size and re-frames the camera. */
    public resize(): void {
        const width = this.canvas.clientWidth || 800;
        const height = this.canvas.clientHeight || 450;
        this.renderer.setSize(width, height, false);
        this.eye.camera.aspect = width / height;
        this.shift.apply(width, height);
        if (this.frames.length > 0 && this.eye.is_aimed) this.aim();
    }

    /** Keeps the room centred in what a dock on the right leaves free. */
    public set_view_shift(px: number): void { this.shift.set(px); this.gate.wake(); }

    /** Screen position (in canvas pixels) of an item, for overlays and tests; null when it is not drawn. */
    public screen_position(item_id: string, is_above = false): { x: number; y: number } | null {
        const group = this.item_meshes.get(item_id);
        if (group === undefined) return null;
        const size = is_above ? this.catalogue.get(this.host_catalogue_id(item_id))?.size_mm : undefined;
        return item_screen_position(group, size, this.lids.is_open(item_id), this.eye.camera, this.canvas);
    }

    public lamp_head_position(item_id: string, joint?: 'yaw' | 'shoulder' | 'elbow' | 'tilt'): { x: number; y: number } | null { return lamp_head_screen(this.item_meshes.get(item_id), this.eye.camera, this.canvas, joint); }

    private centre_of(item: Item, entry: ShopEntry): { x: number; y: number; z: number } | null {
        return item_world_centre({ meshes: this.item_meshes, frames: this.frames, items: this.workshop_items, entry_of: id => this.catalogue.get(this.host_catalogue_id(id)), catalogue: id => this.catalogue.get(id) }, item, entry);
    }

    private workshop_items: Record<string, Item | undefined> = {};
    private host_catalogue_id(item_id: string): string { return this.workshop_items[item_id]?.catalogue_id ?? ''; }

    private add_item(item: Item): void {
        const entry = this.catalogue.get(item.catalogue_id);
        const centre = entry === undefined ? null : this.centre_of(item, entry);
        if (entry === undefined || centre === null) return;
        const group = build_item_group(item, entry, centre, item.item_id === this.selected || item.item_id === this.hovered);
        if (typeof item.location !== 'string' && 'on_machine' in item.location) this.beds.stand_on_bed(group, item);
        this.lids.pose(item.item_id, item.catalogue_id, group);
        this.mechanisms.pose(item.item_id, group);
        const lamp = lamp_model_of(item.catalogue_id);
        if (lamp !== null) {
            // A desk lamp is drawn as its own articulated model, standing on the bottom of its size box.
            const rig = build_lamp(lamp, saved_pose(item.item_id) ?? undefined); for (const grip of rig.grips) grip.visible = item.item_id === this.selected;
            rig.root.position.y = -entry.size_mm[2] / 2000;
            for (const child of group.children.filter(candidate => candidate.name.startsWith('visual:'))) { group.remove(child); dispose_visual(child); }
            group.add(rig.root);
            group.userData = { item_id: item.item_id, lamp: rig };
        }
        this.room.add(group);
        this.item_meshes.set(item.item_id, group);
        const body = group.children.find(child => child.name !== 'label');
        if (entry.kind === 'machine' && body !== undefined) this.open_frames.add(item.item_id, group, body);
    }

    /** Lights the room from every desk lamp; coarse while a lamp is being moved, fine once it rests. */
    private relight_lamps(is_resting: boolean, only: ReadonlySet<unknown> | null = null): void {
        for (const group of this.item_meshes.values()) {
            const rig = rig_of(group);
            if (rig !== null && (only === null || only.has(rig))) relight_lamp(group, rig, this.room, this.item_meshes, this.frames, is_resting);
        }
        this.gate.wake();
    }

    /** A PNG of what the camera sees now. */
    public photo(): string {
        this.stage_focus.render(this.scene, this.eye.camera);
        return this.canvas.toDataURL('image/png');
    }

    /** Puts the current view back to its standard framing. */
    public reset_view(): void { this.eye.reset_zoom(); }

    private loop = (): void => {
        this.frame_handle = requestAnimationFrame(this.loop);
        const is_gliding = this.eye.step();
        const is_swinging = this.lids.step(this.item_meshes, this.eye.is_reduced_motion) || this.mechanisms.step(this.item_meshes, this.eye.is_reduced_motion);
        const is_bouncing = this.world.juice.step();
        const is_settling = this.glide.step();
        const is_sliding = this.drawers.step();
        const is_working = this.models.advance(performance.now());
        const is_focusing = this.stage_focus.step(this.view?.kind === 'machine', this.eye.is_reduced_motion);
        // The camera moving under a resting pointer moves what is in the hand too.
        if (is_gliding) this.hand.refresh();
        if (this.gate.should_draw(is_gliding || is_swinging || is_bouncing || is_settling || is_sliding || is_working || is_focusing)) this.stage_focus.render(this.scene, this.eye.camera);
    };

    private set_ray(event: MouseEvent): void {
        const rect = this.canvas.getBoundingClientRect();
        const ndc = new THREE.Vector2(((event.clientX - rect.left) / rect.width) * 2 - 1, -(((event.clientY - rect.top) / rect.height) * 2 - 1));
        this.raycaster.setFromCamera(ndc, this.eye.camera);
    }

    /** The item under the pointer and the name of the mesh hit; null mesh when only an open frame's box is crossed. */
    private pick(): { id: string; mesh: string | null; is_model: boolean } | null {
        const groups = [...this.item_meshes.values()];
        const hit = this.raycaster.intersectObjects(groups, true)[0];
        let node: THREE.Object3D | null = hit?.object ?? null;
        while (node !== null) {
            const id = (node.userData as { item_id?: string }).item_id;
            if (id !== undefined) return { id, mesh: hit?.object.name ?? null, is_model: is_in_model(hit?.object) };
            node = node.parent;
        }
        const framed = hit === undefined ? this.open_frames.pick(this.raycaster.ray) : null;
        return framed === null ? null : { id: framed, mesh: null, is_model: false };
    }

    private pick_item(): string | null { return this.pick()?.id ?? null; }
    private pointer_down(event: PointerEvent): void {
        // A right button while carrying puts the thing back.
        if (event.button !== 0) { this.hand.abort(); this.rail.take(null); return; }
        this.set_ray(event);
        if (!this.hand.is_carrying && plate_slot_under(this.raycaster, this.room) !== null) return; // a plate only answers a double click
        if (this.view?.kind === 'machine' && this.rail.click(this.raycaster, () => this.pick(), (tool, id) => this.events.on_tool?.(tool, id, this.view!.item_id))) {
            this.canvas.style.cursor = this.rail.cursor();
            return this.gate.wake();
        }
        if (this.view?.kind === 'parcel') {
            if (this.is_away_from(this.view.item_id)) this.events.on_leave_request?.();
            else if (this.opening?.down(this.raycaster.ray) === true) this.finish_unbox();
            return;
        }
        const prop = this.view === null ? this.world.props.pick(this.raycaster) : null;
        if (prop !== null) { this.world.press(prop); this.events.on_prop?.(prop); return; }
        if (this.view === null && this.lamp_hand.press(this.raycaster, this.item_meshes, this.eye.camera)) { this.canvas.style.cursor = CURSORS.grab; this.events.on_item_click(this.lamp_hand.grabbed_id ?? '', false, 'frame'); return; }
        const hit = this.pick();
        // The machine in view is the stage: it is not picked up or moved.
        if (hit !== null && hit.id !== this.view?.item_id) {
            this.hand.press(hit.id, hit.mesh, event, this.raycaster);
            return;
        }
        if (this.view?.kind === 'machine') { this.orbit_from = { x: event.clientX, y: event.clientY }; this.canvas.style.cursor = CURSORS.grabbing; return; }
        if (this.view !== null) return;
        const part = first_bench_part(this.raycaster, this.room);
        if (part === undefined) return;
        const click = bench_part_click(part);
        const index = this.frames.findIndex(frame => frame.slot_id === click.slot_id);
        if (index < 0) return;
        if (click.drawer !== null) {
            // The front of the drawer that is out pushes it back in; anything else on a drawer pulls it out.
            if (click.is_front && this.drawer_open(click.slot_id) === click.drawer) { this.close_drawer(click.slot_id); return; }
            this.open_drawer(click.slot_id, click.drawer);
        }
        this.events.on_focus_request(index, click.level);
        // On a bench top seen from above, dragging over empty table selects what the box covers.
        if (click.level === 'surface' && this.level === 'surface') drag_box(event, (a, b) => {
            if (Math.hypot(b.x - a.x, b.y - a.y) >= DRAG_THRESHOLD_PX) this.events.on_box_select(ids_in_box(this.item_meshes, this.eye.camera, this.canvas.getBoundingClientRect(), a, b));
        });
    }

    /** Whether the pointer is clearly off a thing; a cut may start just past its edge. */
    private is_away_from(item_id: string): boolean {
        const group = this.item_meshes.get(item_id);
        return group === undefined || !this.raycaster.ray.intersectsBox(new THREE.Box3().setFromObject(group).expandByScalar(0.08));
    }

    /** Opens the parcel in view: the tool did its work, or Enter was pressed. */
    public finish_unbox(): void {
        const id = this.view?.kind === 'parcel' ? this.view.item_id : null;
        if (id === null) return;
        this.leave_view();
        this.events.on_unboxed?.(id);
    }

    /** Turns the grid snap on or off and returns the new state. */
    public toggle_grid(): boolean { return (this.is_grid_on = !this.is_grid_on); }

    /** While holding an item the wheel turns it (Shift: 1 degree); otherwise it zooms between one bench and the row. */
    private wheel(event: WheelEvent): void {
        // Browsers report a Shift+wheel as horizontal scrolling.
        const delta = event.deltaY !== 0 ? event.deltaY : event.deltaX;
        if (this.hand.turn(Math.sign(delta) * (event.shiftKey ? 1 : 15))) { event.preventDefault(); return; }
        if (event.target !== this.canvas) return;
        event.preventDefault();
        const intent = wheel_intent(delta, this.level, this.view !== null, this.eye.zoom());
        if (intent.kind === 'level') this.events.on_focus_request(this.bench_index, intent.level);
        else if (intent.kind === 'zoom') this.eye.zoom_step(delta, intent.min, intent.max);
    }

    /** Shows the name label of the item under the pointer, and only of that one (plus the selected item). */
    private hover(event: PointerEvent): void {
        const rect = this.canvas.getBoundingClientRect();
        this.eye.sway((event.clientX - rect.left) / rect.width - 0.5, (event.clientY - rect.top) / rect.height - 0.5);
        if (this.hand.is_busy || this.lamp_hand.is_busy || this.view?.kind === 'parcel') { this.events.on_hint?.(null); return; }
        this.set_ray(event);
        if (plate_slot_under(this.raycaster, this.room) !== null) { this.canvas.style.cursor = CURSORS.point; return this.events.on_hint?.({ text: 'Double click to edit the name plate', x: event.clientX - rect.left, y: event.clientY - rect.top }); }
        if (this.view === null && this.lamp_hand.over(this.raycaster, this.item_meshes) !== null) {
            const box = this.canvas.getBoundingClientRect();
            this.canvas.style.cursor = CURSORS.grab;
            return this.events.on_hint?.({ text: this.lamp_hand.hint, x: event.clientX - box.left, y: event.clientY - box.top });
        }
        const over = this.view?.kind === 'machine' ? this.rail.over(this.raycaster) : null;
        if (over !== null) {
            const box = this.canvas.getBoundingClientRect();
            this.canvas.style.cursor = over.cursor || CURSORS.point;
            return this.events.on_hint?.(over.words === null ? null : { text: over.words, x: event.clientX - box.left, y: event.clientY - box.top });
        }
        const prop = this.view === null ? this.world.props.pick(this.raycaster) : null;
        this.world.props.hover(prop);
        const hit = prop === null ? this.pick() : null;
        const is_core = hit !== null && this.beds.part_at(hit.id, hit.mesh, this.raycaster.ray, hit.is_model) === 'core';
        const is_stage = hit !== null && hit.id === this.view?.item_id;
        this.beds.glow(is_core && !is_stage ? hit.id : null);
        this.canvas.style.cursor = prop !== null || (hit !== null && this.panel_tag() !== null) || hit?.mesh === ROCKER || hit?.mesh === ESTOP ? CURSORS.point : hit === null || is_stage ? '' : is_core ? CURSORS.look : this.view !== null ? CURSORS.grab : CURSORS.point;
        const words = prop !== null ? this.world.props.hint(prop) : hit === null || is_stage ? null : hit.mesh === HOOD ? HOOD_WORDS : hit.mesh === ESTOP ? 'Emergency stop: halts this machine' : item_hint(this.workshop_items[hit.id], is_core, hit.mesh === ROCKER);
        this.events.on_hint?.(words === null ? null : { text: words, x: event.clientX - rect.left, y: event.clientY - rect.top });
        const id = is_stage ? null : (hit?.id ?? null);
        if (id === this.hovered) return;
        this.hovered = id;
        this.refresh_labels();
        this.events.on_item_hover?.(id);
    }

    /** The drawer of a bench that is pulled out. */
    public drawer_open(slot_id: string): number { return this.drawers.wanted(slot_id); }

    /** Pulls one drawer of a bench out and pushes the others in. */
    public open_drawer(slot_id: string, drawer: number): void { this.drawers.open(slot_id, drawer); }
    /** Pushes the drawer of a bench in. */
    public close_drawer(slot_id: string): void { this.drawers.close(slot_id); }

    public wake(): void { this.gate.wake(); }
    public set_prop_state(state: PropState): void { this.world.set_state(state); this.gate.wake(); }
    /** Shows or hides the plain look of an item (it stays pickable), e.g. a block whose real shape is drawn. */
    public show_plain(item_id: string, is_shown: boolean): void { for (const child of this.item_meshes.get(item_id)?.children ?? []) if (child.name.startsWith('visual:')) child.visible = is_shown; }
    /** The item whose label stays visible (the one the page has selected), or none. */
    public set_selected(item_id: string | null): void {
        this.selected = item_id;
        this.drawers.select(item_id === null ? undefined : this.workshop_items[item_id]);
        this.refresh_labels();
    }

    /** Items selected together; each is outlined. */
    public set_group(item_ids: ReadonlySet<string>): void { this.group_ids = item_ids; this.refresh_outlines(); }

    private refresh_labels(): void {
        for (const [id, group] of this.item_meshes) {
            const label = group.getObjectByName('label');
            if (label !== undefined) label.visible = !this.hand.is_carrying && (id === this.hovered || id === this.selected); show_grips(group, id === this.selected);
        }
        this.refresh_outlines();
    }

    private refresh_outlines(): void {
        const ids = [this.hovered, this.selected, this.mount_id, ...this.group_ids];
        this.marks.outline(ids.filter(id => id !== null && !this.hand.carries(id)), this.is_high_contrast);
    }

    private context(event: MouseEvent): void {
        event.preventDefault();
        const item_id = this.item_at(event);
        if (item_id !== null) this.events.on_item_context?.(item_id, event.clientX, event.clientY);
    }

    private item_at(event: MouseEvent): string | null {
        const rect = this.canvas.getBoundingClientRect();
        this.raycaster.setFromCamera(new THREE.Vector2(((event.clientX - rect.left) / rect.width) * 2 - 1, -(((event.clientY - rect.top) / rect.height) * 2 - 1)), this.eye.camera);
        return this.pick_item();
    }

    private pointer_move(event: PointerEvent): void {
        if (this.orbit_from !== null) {
            this.stage.drag(event.clientX - this.orbit_from.x, event.clientY - this.orbit_from.y);
            this.orbit_from = { x: event.clientX, y: event.clientY };
            this.eye.jump(this.stage.pose(this.eye.camera.fov, this.eye.camera.aspect));
            this.gate.wake();
            return;
        }
        if (this.view?.kind === 'parcel') {
            this.set_ray(event);
            if (this.opening?.move(this.raycaster.ray) === true) this.finish_unbox();
            return;
        }
        if (this.lamp_hand.is_busy) {
            this.set_ray(event);
            const rig = this.lamp_hand.move(this.raycaster.ray, event.shiftKey);
            if (rig !== null && this.lamp_hand.is_trace_due(performance.now())) this.relight_lamps(false, new Set([rig]));
            this.gate.wake();
            return;
        }
        this.hand.move(event);
    }

    /** Resting near an edge or on a drawer front, with a thing in the hand, moves the view there. */
    private drawer_dwell(event: PointerEvent, ray: THREE.Raycaster): void {
        const rect = this.canvas.getBoundingClientRect();
        const part = first_bench_part(ray, this.room); // Only the first bench part counts: a drawer behind the top is not being pointed at.
        const front = part === undefined ? null : bench_part_click(part).drawer;
        const slot_id = this.frames[this.bench_index]?.slot_id ?? '';
        this.dwell.update(dwell_zone((event.clientX - rect.left) / rect.width, (event.clientY - rect.top) / rect.height, this.level, front, this.drawer_open(slot_id)));
    }

    private set_mount(machine_id: string | null): void { if (machine_id !== this.mount_id) { this.mount_id = machine_id; this.refresh_outlines(); } }

    private dwelled(action: DwellAction): void {
        if (!this.hand.is_busy) return;
        if (action.kind === 'level') this.events.on_focus_request(this.bench_index, action.level);
        else if (action.kind === 'drawer') this.open_drawer(this.frames[this.bench_index]?.slot_id ?? '', action.drawer);
        else if (this.frames[this.bench_index + action.step] !== undefined) this.events.on_focus_request(this.bench_index + action.step, this.level);
    }

    private pointer_up(event: PointerEvent): void {
        if (event.button !== 0) return;
        if (this.orbit_from !== null) { this.orbit_from = null; this.canvas.style.cursor = ''; return; }
        this.opening?.up();
        const moved = this.lamp_hand.release();
        if (moved !== null) { this.relight_lamps(true, new Set([moved])); this.canvas.style.cursor = ''; return; }
        const clicked = this.hand.up(event);
        if (clicked === null) return;
        this.set_ray(event);
        const part = this.beds.part_at(clicked.item_id, clicked.mesh, this.raycaster.ray);
        // A screen is entered, never worked: a display carried on a swinging arm must not swing when clicked.
        const is_screen = part === 'core' && this.workshop_items[clicked.item_id]?.kind === 'computer';
        if (this.lids.click(clicked.item_id, clicked.mesh) || (!is_screen && this.mechanisms.click(clicked.item_id, this.item_meshes.get(clicked.item_id), this.raycaster))) return this.gate.wake();
        if (clicked.mesh === ROCKER || clicked.mesh === ESTOP) { (clicked.mesh === ESTOP ? this.events.on_estop : this.events.on_power)?.(clicked.item_id); return; }
        const panel = this.panel_tag(); if (panel !== null && this.events.on_panel_tag?.(clicked.item_id, panel) === true) return;
        this.events.on_item_click(clicked.item_id, event.shiftKey, part);
    }
}
