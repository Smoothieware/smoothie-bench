// External
import * as THREE from 'three';
// Ours
import { update_fitted_tool_poses } from './fitted_tool_poses';
import type { MachineDefinition, ShopEntry, Workshop } from '@shared-types/generated';
import type { FocusLevel } from '../../workshop/tuning';
import { RoomViewport } from './room_viewport';
import { install_lights, install_reflections, type DaylightMode } from './daylight';
import { RoomItems } from './room_items';
import { RoomWorld } from './room_world';
import { CURSORS } from './cursors';
import { RoomParts } from './room_parts';
import { RoomTools } from './room_tools';
import { listen_in_room, MachineGesture, type RoomPointerBinding } from './room_pointer';
import { bench_frames } from './workshop_layout';
import type { CableLink } from '../../workshop/links';
import { show_grips } from './task_lamp_grips';
import { LampHand } from './task_lamp_hand';
import { Dwell, type DwellAction } from './drag_dwell';
import { lay_cables } from './cable_visual';
import { RoomPick, type RoomHit } from './room_pick';
import { HoverZones } from './hover_zones';
import { ZoneRaster } from './zone_raster';
import { TurnGizmo } from './turn_gizmo';
import { yaw_of } from '../../workshop/item_actions';
import { FrameBudget } from './frame_budget';
import { RenderGate } from './render_gate';
import { Hand } from './hand';
import { Glide } from './glide'; import { UnboxExit } from './unbox_exit';
import { make_pegboard_texture } from './bench_build';
import { hit_chain } from './item_screen';
import { room_navigation } from './room_navigation';
import { DrawerControl } from './drawer_control';
import { RoomCamera } from './room_camera';
import { RoomMarks } from './room_marks';
import { ComponentLabel } from './component_label';
import { MachineDetail } from './machine_detail';
import { MachineNavigation } from './machine_navigation';
import { MachineStage } from './machine_stage';
import { cover_reader } from './auto_camera';
import { work_frame } from './work_frame';
import { ParcelOpening } from './parcel_opening';
import type { PropState } from './room_props';
import { TowerLights } from './stack_light_phase';
import { ScenePointer, type ScenePointerHost } from './scene_pointer';
import { DialGesture } from './panel_dial_gesture';
import { set_dial } from './panel_dial';
import { point_dwell, table_index_at, turn_target_of } from './bench_pointer';
import type { MachinePhase } from '../../workshop/machine_reading';
import type { UnboxPlan } from '../../workshop/unbox_plan';
import type { WorkshopSceneEvents } from './scene_events';
import { show_power_pending, step_rockers } from './rocker_swing';
import { screen_anchor } from './screen_anchor';
import { RoomChips } from './room_chips';
import type { PlacementContact } from '../../sound/command_cues';

export type { WorkshopSceneEvents } from './scene_events';

export class WorkshopScene extends RoomItems {
    private readonly renderer: THREE.WebGLRenderer;
    public readonly inspection: MachineDetail;
    public readonly navigation: MachineNavigation;
    public readonly stage = new MachineStage();
    private orbit_subject: string | null = null;
    private readonly orbit = new MachineGesture();
    private readonly scene = new THREE.Scene();
    private readonly release_reflections: () => void;
    public on_listener_moved?: () => void;
    public readonly eye = new RoomCamera(() => this.view?.item_id ?? `${this.frames[this.bench_index]?.slot_id ?? ''}:${this.level}`);
    private readonly raycaster = new THREE.Raycaster();
    public readonly parts = new RoomParts(this.item_meshes);
    public readonly chips = new RoomChips({ parent: id => this.models.part_frame(id), bed: id => this.beds.bed_quad(id), obstacles: id => this.bed_obstacles(id), workshop: () => this.workshop_id,
        wake: () => this.gate.wake(), reduced: () => this.eye.is_reduced_motion, rail_changed: () => { if (!this.rail.held) this.is_resync_due = true; } });
    private readonly viewport: RoomViewport;
    private level: FocusLevel = 'overview';
    private bench_index = 0;
    private is_high_contrast = false;
    private readonly marks: RoomMarks;
    /** The ring, handle and arrows round the chosen machine. */ private readonly turn_gizmo: TurnGizmo;
    private mount_id: string | null = null;
    private group_ids: ReadonlySet<string> = new Set();
    /** Which drawer of each bench is pulled out (one at a time, all shut at first) and how far. */
    private readonly drawers = new DrawerControl({
        room: this.room, is_reduced_motion: () => this.eye.is_reduced_motion, frames: () => this.frames, resync: () => this.resync(), on_change: (slot_id, drawer) => this.events.on_drawer_change?.(slot_id, drawer),
        reaim: slot_id => { if (this.level === 'drawers' && this.view === null && this.frames[this.bench_index]?.slot_id === slot_id) this.focus_on(this.bench_index, 'drawers'); },
        wake: () => this.gate.wake(),
    });
    private last_sync: { workshop: Workshop; catalogue: readonly ShopEntry[]; cables: readonly CableLink[] } | null = null;
    private readonly hand: Hand;
    public readonly rail: RoomTools;
    private proposal_number = 0;
    private readonly glide = new Glide();
    /** Contents floating out of an opened parcel to their places, then the empty box folding and floating away. */ public readonly exit = new UnboxExit({ scene: () => this.scene, height: id => (this.catalogue.get(this.host_catalogue_id(id))?.size_mm[2] ?? 0) / 1000, is_held: id => this.hand.carries(id), settle: group => this.world.juice.cancel_drop(group), is_reduced_motion: () => this.eye.is_reduced_motion, focus: id => { const at = this.workshop_items[id]?.location; const index = at && typeof at !== 'string' && 'surface' in at ? this.frames.findIndex(frame => frame.slot_id === at.surface.slot) : -1; if (index >= 0 && index !== this.bench_index) this.events.on_focus_request(index, this.level); } });
    private readonly lamp_hand = new LampHand(() => this.workshop_id);
    /** The one thing the camera is close in on: a machine, or a parcel being opened. */
    public view: { kind: 'machine' | 'parcel'; item_id: string } | null = null;
    private opening: ParcelOpening | null = null;
    private frame_handle = 0;
    public readonly world: RoomWorld;
    private readonly gate = new RenderGate(window);
    private readonly pegboard_texture: THREE.CanvasTexture;
    private readonly pointer: RoomPointerBinding;
    private readonly input: ScenePointer;
    private readonly dial_readings = new Map<string, number | null>();
    /** The feed dials of every machine panel in the room. */
    public readonly dials = new DialGesture({
        now: () => performance.now(),
        fresh_percent: id => this.dial_readings.get(id) ?? null,
        request_read: id => this.events.dial?.request_read(id),
        commit: (id, percent, floor) => this.events.dial?.commit(id, percent, floor),
        announce: text => this.events.dial?.announce(text),
        show: (id, view) => {
            const dial = this.item_meshes.get(id)?.getObjectByName('panel_dial');
            if (dial !== undefined) { set_dial(dial, { ...view, is_enabled: view.confirmed !== null }); this.gate.wake(); }
        },
        label: (text, x, y) => {
            const box = this.canvas.getBoundingClientRect();
            this.events.on_hint?.(text === null ? null : { text, x: x - box.left, y: y - box.top });
        },
        capture: pointer_id => { try { this.canvas.setPointerCapture(pointer_id); } catch { /* A synthetic pointer cannot be captured. */ } },
        release: pointer_id => { try { this.canvas.releasePointerCapture(pointer_id); } catch { /* Already released. */ } },
    });
    /** Whether dropped items land on a 50 mm grid (key G). */
    private is_grid_on = false;
    private readonly dwell = new Dwell(action => this.dwelled(action));
    /** Leaving the canvas, for instance onto the hover controls, forgets what was under the pointer. */
    private readonly bound_leave = (): void => {
        this.parts.clear_cursor();
        this.events.on_hint?.(null);
        this.zones.show(null);
        this.turn_gizmo.unhover();
        if (this.hovered === null) return;
        this.hovered = null;
        this.refresh_labels();
        this.events.on_item_hover?.(null);
    };
    /** Creates the scene on a canvas. */
    public constructor(public readonly canvas: HTMLCanvasElement, private readonly events: WorkshopSceneEvents) {
        super();
        this.rail = new RoomTools({ chips: this.chips, subject: () => this.view?.item_id ?? null, camera_action: name => {
            if (name === 'home') this.reset_view();
            else if (name === 'follow') this.navigation.toggle_follow();
            else if (name === 'auto') events.on_auto_camera?.(this.navigation.toggle_auto());
            else this.inspection.focus();
        }, canvas, events, parts: this.parts, ray: this.raycaster, pick: () => this.pick(), wake: () => this.gate.wake(), camera: () => this.eye.camera, focus_collision: world => this.navigation.detail([], world(), world) });
        this.renderer = new THREE.WebGLRenderer({ canvas, antialias: true, powerPreference: 'high-performance' }); this.renderer.localClippingEnabled = true; // No preserved buffer: `photo()` draws and reads in one task.
        this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2)); // The full ratio; `FrameBudget` lowers it in motion.
        this.navigation = new MachineNavigation({ eye: this.eye, stage: this.stage, storage: events.views, centre_hit: () => this.picking.centre_hit(), insets: cover_reader(canvas), frame: id => work_frame({ id, parts: this.parts, items: this.workshop_items, groups: this.item_meshes, tracking: this.navigation.tracking }), note: events.navigation_note, wake: () => { events.on_hint?.(null); this.gate.wake(); }, now: () => performance.now() });
        this.inspection = new MachineDetail(this.navigation, stock => {
            const id = this.view?.item_id;
            return id ? stock ? this.models.part_frame(id) : this.item_meshes.get(id) : undefined;
        });
        this.viewport = new RoomViewport({
            navigation: this.navigation, ready: id => this.models.is_full(id),
            canvas, renderer: this.renderer, scene: this.scene, eye: this.eye, wake: () => this.gate.wake(),
            layout: () => ({ ...this.focus, frames: this.frames, drawer: slot => this.drawers.wanted(slot), view: this.view }),
            stage: this.stage, groups: this.item_meshes, size: id => this.catalogue.get(this.host_catalogue_id(id))?.size_mm,
        });
        this.release_reflections = install_reflections(this.scene, this.renderer);
        const light = install_lights(this.scene);
        this.world = new RoomWorld(this.scene, this.renderer);
        this.budget = new FrameBudget(this.renderer, this.gate.request_frame); this.frame_request = this.gate.request_frame; this.model_swapped = () => { if (this.view !== null) { this.is_resync_due = true; this.gate.wake(); return; } lay_cables(this.room, this.item_meshes, this.last_sync?.cables ?? []); this.sync_parts(); this.relight_lamps(true); this.budget.invalidate_shadows(); this.budget.warm(this.scene, this.eye.camera); }; this.bakes_stale = () => { this.is_resync_due = true; this.gate.wake(); }; this.bakes_busy = () => this.has_gesture;
        this.set_daylight = mode => { light(mode); this.world.tick(mode); this.gate.wake(); };
        this.scene.add(this.room);
        this.marks = new RoomMarks(this.room, this.item_meshes);
        this.turn_gizmo = new TurnGizmo({
            scene: this.scene, canvas, camera: () => this.eye.camera, group_of: id => this.item_meshes.get(id),
            footprint_mm: id => { const size = this.catalogue.get(this.host_catalogue_id(id))?.size_mm; return size === undefined ? undefined : [size[0], size[1]]; },
            heading_of: id => yaw_of(this.workshop_items[id]),
            followers_of: id => [...this.item_meshes].filter(([key]) => this.picking.mounted_on(key) === id).map(([, held]) => held),
            moved: () => lay_cables(this.room, this.item_meshes, this.last_sync?.cables ?? []),
            wake: () => this.gate.wake(), is_reduced_motion: () => this.eye.is_reduced_motion,
        });
        this.hand = new Hand({
            canvas, events,
            room: this.room,
            meshes: this.item_meshes,
            frames: () => this.frames,
            workshop: () => this.last_sync?.workshop,
            entry_of: id => this.catalogue.get(id),
            is_lid_open: id => this.lids.is_open(id),
            is_grid_on: () => this.is_grid_on,
            next_proposal: () => ++this.proposal_number, reduced_motion: () => this.eye.is_reduced_motion, drawer_ready: (slot, index) => this.drawers.wanted(slot) === index && this.drawers.shows_items(slot, index),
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
            group_ids: () => this.view ? new Set<string>() : this.group_ids,
            aim: event => { this.eye.camera.updateMatrixWorld(); this.set_ray(event); this.gate.wake(); return this.raycaster; },
            picked_up: group => { this.refresh_labels(); if (!this.eye.is_reduced_motion) this.world.juice.squash(group, 0.12); },
            set_mount: id => this.set_mount(id),
            dragged: (event, ray) => this.drawer_dwell(event, ray),
            put_down: () => { this.dwell.stop(); this.refresh_labels(); },
            bin_lid: () => this.world.press('bin'),
        });
        this.pegboard_texture = make_pegboard_texture();
        this.picking = new RoomPick({
            stage_targets: () => this.view?.kind === 'machine' ? this.stage.targets : undefined,
            camera: this.eye.camera, machine: id => this.catalogue.get(this.host_catalogue_id(id))?.kind === 'machine',
            groups: this.item_meshes, ray: this.raycaster, frames: this.open_frames, events, item: id => this.workshop_items[id],
            lids: this.lids, beds: this.beds, mechanisms: this.mechanisms, wake: () => this.gate.wake(),
        });
        this.raster = new ZoneRaster(this.renderer, this.scene);
        this.zones = new HoverZones(canvas, () => this.eye.camera, (id, cols, rows) => this.zone_raster(id, cols, rows));
        const navigation = room_navigation({
            scene: this, hand: this.hand, events, picking: this.picking, aim: event => { this.set_ray(event); return this.raycaster; },
        });
        const input = this.input = new ScenePointer(this.input_host());
        this.pointer = listen_in_room(canvas, {
            ...navigation,
            settled: () => this.navigation.flush(),
            hand_key: event => input.key(event) || this.hand.key(event),
            pan: (x, y) => { this.inspection.clear(); if (this.navigation.active) this.navigation.pan(x, y); else this.eye.pan(x, y, canvas.clientHeight); this.gate.wake(); },
            down: e => input.pointer_down(e), move: e => input.pointer_move(e), up: e => input.pointer_up(e),
            hover: e => input.hover(e),
            leave: this.bound_leave,
            long_press: e => { if (this.view || this.hand.is_carrying || this.turn_gizmo.is_busy) return false; this.orbit.cancel(); this.hand.forget(); navigation.context(e); return true; },
            cancel: e => {
                this.inspection.clear();
                this.navigation.flush();
                this.hand.abort(e ?? undefined); this.turn_gizmo.cancel();
                this.hand.forget(); this.orbit.cancel(); this.lamp_hand.release(); this.opening?.up(); this.dials.cancel(); input.release_push(); this.tray.cancel(); this.rail.release();
                this.canvas.style.cursor = '';
            },
        });
        this.resize();
        this.loop();
    }
    /** The view of this scene the pointer handlers work through. */
    private input_host(): ScenePointerHost {
        const scene = (): this => this;
        return {
            canvas: this.canvas, events: this.events, eye: this.eye, beds: this.beds, drawers: this.drawers, dials: this.dials, gate: this.gate, hand: this.hand,
            instrument: this.instrument, tray: this.tray, inspection: this.inspection, item_meshes: this.item_meshes, lamp_hand: this.lamp_hand, navigation: this.navigation, orbit: this.orbit,
            parts: this.parts, picking: this.picking, rail: this.rail, raycaster: this.raycaster, room: this.room, turn_gizmo: this.turn_gizmo,
            world: this.world, zones: this.zones,
            get frames() { return scene().frames; }, get group_ids() { return scene().group_ids; }, get level() { return scene().level; },
            get selected() { return scene().selected; }, get view() { return scene().view; }, get workshop_items() { return scene().workshop_items; },
            get opening() { return scene().opening; },
            get hovered() { return scene().hovered; }, set hovered(id) { scene().hovered = id; },
            get orbit_subject() { return scene().orbit_subject; }, set orbit_subject(id) { scene().orbit_subject = id; },
            finish_unbox: () => this.finish_unbox(), refresh_labels: () => this.refresh_labels(), relight_lamps: (rest, only) => this.relight_lamps(rest, only),
            set_ray: event => this.set_ray(event), pick: () => this.pick(), table_under_pointer: () => this.table_under_pointer(),
        };
    }
    /** Whether a pointer gesture (press, drag, carry or pan) is in progress. */ public get has_gesture(): boolean { return this.pointer.phase !== 'idle'; }
    /** How many pointer gestures the room has started. */ public get gesture_serial(): number { return this.pointer.serial; }
    /** Cancels the gesture in progress and puts everything it held back. True only when there was one. */
    public cancel_gesture(): boolean { return this.pointer.cancel(); }
    /** Full cleanup for a lost window, a removed subject or a forced transition. */
    public placement_sample() { return { hand: this.hand.sample(), phase: this.pointer.phase, owner: this.pointer.owner, helpers: this.room.children.filter(o => o.name === 'drop_shadow').length }; }
    public release_input(): void { this.pointer.release_all(); }
    /** Respects the reduced-motion setting: camera moves become instant. */
    public set_reduced_motion(value: boolean): void { this.zones.set_calm(value); this.eye.is_reduced_motion = value; this.world.juice.is_reduced_motion = value; this.gate.wake(); }
    /** Lights the room for a mode (the clock, always day or always night). */
    public set_daylight: (mode: DaylightMode) => void;
    public set_high_contrast(value: boolean): void { this.zones.set_contrast(value); this.is_high_contrast = value; this.refresh_labels(); }
    /** The level and bench the camera frames. */
    public get focus(): { level: FocusLevel; bench_index: number } { return { level: this.level, bench_index: this.bench_index }; }
    /** Moves the camera to a bench and level (smoothly, or at once with reduced motion). */
    public focus_on(bench_index: number, level: FocusLevel): void {
        const frame = this.frames[Math.max(0, Math.min(bench_index, this.frames.length - 1))];
        if (frame === undefined) return;
        this.orbit_subject = null;
        this.bench_index = this.frames.indexOf(frame);
        this.level = level;
        if (this.view) this.leave_view();
        else this.viewport.aim();
    }

    /** One boundary for leaving, switching subjects, or losing the subject on a refresh. */
    private leave_close_view(): void {
        this.instrument.dismiss(); this.inspection.clear(true); this.parts.leave();
        this.navigation.leave();
        this.pointer.cancel();
        this.orbit.cancel();
        this.hand.release_for_view_change();
        this.opening?.up(); this.opening?.dispose();
        this.opening = null; this.view = null;
        this.stage.restore();
        this.parts.sync(null, () => false);
        this.rail.take(null);
        this.beds.glow(null);
        this.dwell.stop();
        this.bound_leave();
        this.canvas.style.cursor = '';
        this.gate.wake();
    }

    private resync(): void { if (this.last_sync !== null) this.sync(this.last_sync.workshop, this.last_sync.catalogue, this.last_sync.cables); } /** The workshop state the room was last built from (the page skips a second build of the same answer). */ public get synced_workshop(): Workshop | null { return this.last_sync?.workshop ?? null; }

    /** Moves the camera in on a machine: the same room, with its loose blanks and workholding laid out in front. */
    public enter_machine(item_id: string): void {
        const workshop = this.last_sync?.workshop;
        const item = workshop?.items[item_id];
        if (!workshop || !item || typeof item.kind === 'string' || typeof item.location === 'string' || !('surface' in item.location) || !this.item_meshes.has(item_id)) return;
        const bench = item.location.surface.slot;
        const previous = this.navigation.active ? this.frames[this.bench_index]?.slot_id : undefined;
        this.leave_close_view(); this.upgrade_machine(item_id); // The close view needs the full model, not the rough one.
        this.bench_index = Math.max(0, this.frames.findIndex(frame => frame.slot_id === bench));
        this.navigation.enter({ workshop: workshop.workshop_id, item: item_id, definition: item.kind.machine.machine_id ?? item.catalogue_id, bench }, previous);
        this.view = { kind: 'machine', item_id };
        this.eye.begin_close_up();
        this.lids.set(item_id, true);
        this.selected = null;
        this.resync();
    }

    /** Takes up the tool for a parcel and moves in on it. */
    public start_unbox(item_id: string, plan: UnboxPlan | null): void {
        const entry = this.catalogue.get(this.host_catalogue_id(item_id));
        if (entry === undefined) return;
        const [w, d, h] = entry.size_mm.map(v => v / 1000) as [number, number, number];
        this.leave_close_view();
        this.view = { kind: 'parcel', item_id };
        this.eye.begin_close_up();
        this.opening?.dispose(); this.opening = plan === null ? null : new ParcelOpening(item_id, plan, [w, d, h], { sound: sound => this.events.on_part_sound?.(sound), is_reduced_motion: () => this.eye.is_reduced_motion });
        this.canvas.style.cursor = this.opening?.cursor ?? CURSORS.point;
        this.resync();
    }

    /** Back from a close view to the bench. */
    public leave_view(): void {
        if (!this.view) return;
        this.leave_close_view(); this.resync();
    }

    public hit_chain(x: number, y: number): string[] { return hit_chain(this, x, y); }

    /** Rebuilds the room and items from the server state. */
    public sync(workshop: Workshop, catalogue: readonly ShopEntry[], cables: readonly CableLink[] = []): void {
        this.last_sync = { workshop, catalogue, cables };
        this.is_resync_due = false; // This rebuild dresses every known model already.
        this.budget.invalidate_shadows();
        if (this.hand.stale) { this.hand.release_for_view_change(); this.pointer.release_all(); }
        this.catalogue = new Map(catalogue.map(entry => [entry.id, entry]));
        this.frames = bench_frames(workshop.slots);
        this.bench_index = Math.max(0, Math.min(this.bench_index, this.frames.length - 1));
        this.beds.glow(null);
        const before = this.glide.remember(this.item_meshes);
        this.parts.reconcile_mounts(id => {
            const location = workshop.items[id]?.location;
            return location && typeof location !== 'string' && 'on_machine' in location ? location.on_machine.machine : null;
        });
        this.stage.restore();
        this.chips.keep(id => Boolean(workshop.items[id]) && workshop.items[id]?.location !== 'trash');
        const host = this.view?.kind === 'machine' ? this.view.item_id : null;
        const { host_entry, loose, shown } = this.assemble({ workshop, host, hand: this.hand, drawers: this.drawers, texture: this.pegboard_texture });
        this.events.on_hint?.(null);
        for (const item of shown) if (typeof item.kind !== 'string') this.navigation.preload(workshop.workshop_id, item.item_id);
        const location = host ? workshop.items[host]?.location : undefined;
        const stored = host && (!location || typeof location === 'string' || !('surface' in location));
        if (this.view && (stored || !this.frames.length || !this.item_meshes.has(this.view.item_id) || (host && host_entry?.kind !== 'machine'))) {
            this.leave_close_view();
            this.events.on_view_lost?.();
            this.resync(); // Remove tray-only items, including things from shut drawers.
            return;
        }
        for (const item of shown.filter(candidate => typeof candidate.location !== 'string' && 'on_machine' in candidate.location)) this.add_item(item);
        this.tray.clear();
        if (host !== null) this.beds.lay_tray(this.room, host, loose, this.tray, workshop.workshop_id);
        lay_cables(this.room, this.item_meshes, cables);
        this.rail.lay(this.room, host === null ? undefined : this.item_meshes.get(host), host_entry?.size_mm, host === null ? [] : [...(this.events.instruments?.(host) ?? []), ...(this.chips.has(host) ? ['brush' as const] : [])], this.events.absent_tools?.(), host_entry?.tags.includes('lathe'));
        this.marks.forget(); // Their meshes left with the rest of the room above.
        this.relight_lamps(true);
        this.refresh_labels();
        if (this.view?.kind === 'parcel') this.opening?.attach(this.item_meshes.get(this.view.item_id)!);
        this.world.after_sync(this.frames, this.room, this.item_meshes, workshop);
        const carrying = this.hand.reattach();
        // Measure the destination, never the positions Glide temporarily puts back.
        this.sync_parts();
        if (host) this.stage.prepare(host, this.item_meshes, this.workshop_items, id => this.catalogue.get(this.host_catalogue_id(id))?.kind === 'machine');
        if (host) this.stage.scenery(this.scene);
        // A data refresh should not send a player inspecting an object back to the front.
        if (this.view || !this.orbit_subject || !this.item_meshes.has(this.orbit_subject)) {
            this.orbit_subject = null;
            this.viewport.aim();
        }
        this.glide.start(this.item_meshes, before, carrying || this.eye.is_reduced_motion); this.exit.after_sync(workshop, this.item_meshes);
        this.budget.warm(this.scene, this.eye.camera);
    }

    /** A machine's definition arrived: the room is rebuilt with the real machine in place of the generic one. */
    public define_machine(item_id: string, definition: MachineDefinition): void { if (this.view?.item_id === item_id) { this.pointer.release_all(); this.instrument.dismiss(); this.inspection.clear(true); } this.navigation.tracking.drop(item_id, 'Machine definition changed'); this.stage.restore(); this.models.define(item_id, definition, this.view?.item_id !== item_id); this.is_resync_due = true; this.gate.wake(); }
    private is_resync_due = false; // Definitions arrived: the room is rebuilt once at the next frame, however many came.

    /** Stops rendering and releases GPU resources. */
    public dispose(): void {
        this.hand.release_for_view_change(); this.pointer.dispose();
        this.turn_gizmo.dispose();
        this.navigation.leave();
        cancelAnimationFrame(this.frame_handle); this.gate.dispose(); this.idle.dispose(); this.stage.restore(); this.chips.dispose(); this.work_lights.dispose(); this.parts.dispose(); this.models.dispose(); this.release_bakes();
        this.zones.dispose();
        this.raster.dispose();
        this.tray.clear(); this.input.dispose(); this.rail.dispose();
        this.world.juice.dispose(); this.exit.finish();
        this.pegboard_texture.dispose();
        this.viewport.dispose();
        this.release_reflections();
        this.renderer.dispose();
    }

    /** Refit to the visible part of the room. */
    public resize(): void { this.budget.set_full_ratio(Math.min(window.devicePixelRatio, 2)); this.viewport.resize(); }
    public set_view_shift(px: number): void { this.viewport.cover(px); }

    private turn_target(): string | null {
        return turn_target_of({
            selected: this.selected, items: this.workshop_items, is_viewing: this.view !== null, group_size: this.group_ids.size,
            carries: id => this.hand.carries(id), is_machine: id => this.catalogue.get(id)?.kind === 'machine',
        });
    }

    /** What the camera sees now: a PNG, or another image type, scaled down to `width` pixels when given. */ public photo(type?: string, width?: number): string { return this.viewport.photo(type, width); }

    /** Puts the current view back to its standard framing. */
    public reset_view(): void {
        this.orbit.cancel(); this.instrument.dismiss(); this.inspection.clear(true);
        if (this.navigation.active) this.navigation.home();
        else { this.orbit_subject = null; this.eye.reset_zoom(); this.viewport.aim(); }
        this.gate.wake();
    }

    private readonly towers = new TowerLights(id => this.item_meshes.get(id)?.getObjectByName('stack_light'), () => this.eye.is_reduced_motion);

    public readonly instrument = new ComponentLabel(value => this.events.on_hint?.(value));
    /** A fresh reading of the feed factor (or none) for a machine's dial; an idle dial follows it. */
    public set_dial_reading(item_id: string, percent: number | null): void {
        if (this.dial_readings.get(item_id) === percent) return;
        this.dial_readings.set(item_id, percent);
        this.dials.observe_reading(item_id);
    }
    /** The rocker's bezel glows amber while its switch waits for the board, and returns to rest afterwards. */
    public set_power_pending(item_id: string, is_pending: boolean): void {
        show_power_pending(this.item_meshes.get(item_id), is_pending);
        this.gate.wake();
    }
    /** The page republishes every machine's phase four times a second; only a change wakes the renderer, or the idle saver never rests. */
    public set_phase(item_id: string, phase: MachinePhase | null): void { if (this.towers.set(item_id, phase)) this.gate.wake(); }
    private last_frame_ms = performance.now();
    /** Parallel shader compilation, static shadows, dynamic resolution and their development counters. */
    private readonly budget: FrameBudget;
    private loop = (): void => {
        this.frame_handle = requestAnimationFrame(this.loop);
        if (this.is_resync_due) { this.is_resync_due = false; this.resync(); }

        const now_ms = performance.now();
        const lid_moved = this.lids.step(this.item_meshes, this.eye.is_reduced_motion, now_ms);
        const frame_interval_ms = now_ms - this.last_frame_ms;
        const rocker_moved = step_rockers(this.item_meshes.values(), Math.min(now_ms - this.last_frame_ms, 50), this.eye.is_reduced_motion);
        this.last_frame_ms = now_ms;
        const is_swinging = this.mechanisms.step(this.item_meshes, this.eye.is_reduced_motion) || lid_moved || rocker_moved;
        const is_bouncing = [this.world.juice.step(), !document.hidden && this.chips.step(now_ms)].some(Boolean);
        const is_settling = this.exit.step(performance.now(), this.item_meshes, this.glide.step()); // the flight out of a parcel wins over the glide
        const is_sliding = this.drawers.step();
        const is_working = this.models.advance(now_ms, this.view?.item_id ?? null);
        const is_pulsing = this.towers.step(performance.now());
        this.dials.tick();
        const is_opening = this.opening?.step(now_ms) === true;
        const is_cutting = this.parts.advance(performance.now()) || is_opening;
        if (this.opening?.ready === true) this.finish_unbox();
        if (is_cutting || (is_working && !this.models.is_only_spinning)) {
            this.sync_parts();
            if (this.selected || this.hovered) this.refresh_outlines();
        }
        const is_gliding = this.navigation.active ? this.navigation.step() : this.eye.step();
        if (!document.hidden && this.light_machines(now_ms, this.view?.item_id ?? this.selected, (is_working && !this.models.is_only_spinning) || is_cutting || this.has_gesture)) this.gate.request_frame();
        if (this.navigation.active) this.events.rail_state?.(this.navigation.follow_problem, this.navigation.following, this.inspection.label, this.navigation.auto);
        const is_focusing = this.viewport.step();
        this.instrument.frame(now_ms, this.eye.camera, this.canvas, this.stage.targets);
        this.on_listener_moved?.();
        this.turn_gizmo.target(this.turn_target());
        const is_gizmo_moving = this.turn_gizmo.step(performance.now());
        // The camera moving under a resting pointer moves what is in the hand too.
        if (this.hand.lifting || is_gliding || is_sliding || is_swinging) this.hand.refresh();
        const motion = { is_gliding, is_swinging, is_bouncing, is_settling, is_sliding, is_working: is_working && !this.models.is_only_spinning, is_cutting, is_focusing, is_gizmo_moving };
        const is_moving = Object.values(motion).some(Boolean);
        if (this.budget.is_warming) return;
        this.budget.plan(motion, this.hand.is_carrying, frame_interval_ms, now_ms);
        if (this.gate.should_draw(is_moving, !is_moving && (is_pulsing || this.view !== null && is_working && this.models.is_only_spinning))) {
            this.budget.before_draw(motion);
            this.world.juice.draw(() => this.viewport.draw());
        }
    };

    private set_ray(event: MouseEvent): void {
        const rect = this.canvas.getBoundingClientRect();
        const ndc = new THREE.Vector2(((event.clientX - rect.left) / rect.width) * 2 - 1, -(((event.clientY - rect.top) / rect.height) * 2 - 1));
        this.raycaster.setFromCamera(ndc, this.eye.camera);
    }

    private readonly picking: RoomPick; private readonly zones: HoverZones;
    private readonly raster: ZoneRaster;
    private pick(): RoomHit | null { return this.picking.hit(); }

    /** What a click on each texel of a view `cols` by `rows` texels would hit on the machine, drawn by the graphics card. */
    private zone_raster(id: string, cols: number, rows: number): Uint8Array {
        const group = this.item_meshes.get(id);
        if (group === undefined) return new Uint8Array(cols * rows);
        const lying_on = [...this.item_meshes].filter(([key]) => this.picking.mounted_on(key) === id).map(([, held]) => held);
        return this.raster.draw(this.eye.camera, group, lying_on, this.beds.bed_quad(id), cols, rows);
    }

    /** Use the same bench ray for the hover hint, press and release. */
    private table_under_pointer(): number { return table_index_at(this.raycaster, this.room, this.frames); }

    /** Opens the parcel in view: the tool did its work, or Enter was pressed. */
    public finish_unbox(): void {
        const id = this.view?.kind === 'parcel' ? this.view.item_id : null;
        if (id === null) return;
        this.exit.take(id, this.item_meshes, this.catalogue.get(this.host_catalogue_id(id))?.size_mm); this.leave_view(); const box = this.item_meshes.get(id); if (box) box.visible = false; // never sealed again while the unpack lands
        void Promise.resolve(this.events.on_unboxed?.(id)).then(sealed => { if (sealed === true) this.exit.refused(this.item_meshes, id); this.gate.wake(); });
    }

    /** Turns the grid snap on or off and returns the new state. */
    public toggle_grid(): boolean { this.is_grid_on = !this.is_grid_on; this.hand.refresh(); return this.is_grid_on; }

    /** The drawer of a bench that is pulled out. */
    public drawer_open(slot_id: string): number { return this.drawers.wanted(slot_id); }

    /** Apply saved presentation without operating any drawers. */
    public restore_drawers(drawers: readonly (readonly [string, number])[]): void { this.drawers.restore(drawers); }

    /** Pulls one drawer of a bench out and pushes the others in. */
    public open_drawer(slot_id: string, drawer: number): void { this.drawers.open(slot_id, drawer); }
    /** Pushes the drawer of a bench in. */
    public close_drawer(slot_id: string): void { this.drawers.close(slot_id); }

    public wake(): void { this.gate.wake(); }
    /** Play an accepted placement at its displayed destination. */
    public accepted(contact: PlacementContact): void {
        const group = this.item_meshes.get(contact.item);
        if (!group || document.hidden || this.synced_workshop?.workshop_id !== contact.workshop || this.synced_workshop.revision < contact.revision || JSON.stringify(this.workshop_items[contact.item]?.location) !== JSON.stringify(contact.destination)) return;
        if (this.world.landed(contact, group)) this.gate.wake();
    }
    public get gate_counters(): Readonly<{ drawn: number; skipped_idle: number; skipped_hidden: number; draw_calls: number; triangles: number; programs: number; shadow_renders: number; reasons: Readonly<Record<string, number>> }> { return { ...this.gate.counters, shadow_renders: this.budget.shadow_renders, draw_calls: this.renderer.info.render.calls, triangles: this.renderer.info.render.triangles, programs: this.renderer.info.programs?.length ?? 0, reasons: { ...this.budget.reasons } }; }
    public set_prop_state(state: PropState): void { this.world.set_state(state); this.gate.wake(); }
    /** Sync both halves of a real surface / plain blank swap. */
    public backdrop(mode: number): void { this.viewport.backdrop(mode); this.gate.wake(); }

    /** Project the physical display through the current camera, including the dock shift. */
    public display_anchor(id: string): { x: number; y: number } | null { return screen_anchor(this.item_meshes.get(id), this.eye.camera, this.canvas); }

    /** Sync both representations of the stock. */
    public sync_parts(): void {
        this.beds.follow(id => this.hand.carries(id));
        this.parts.sync(this.view?.item_id ?? null, id => this.hand.carries(id));
        update_fitted_tool_poses({ meshes: this.item_meshes, items: this.workshop_items, catalogue: this.catalogue, carried: id => this.hand.carries(id) });
    }
    /** The item whose label stays visible (the one the page has selected), or none. */
    public set_selected(item_id: string | null): void {
        this.selected = item_id;
        this.gate.wake();
        this.drawers.select(item_id === null ? undefined : this.workshop_items[item_id]);
        this.refresh_labels();
    }

    /** Items selected together; each is outlined. */
    public set_group(item_ids: ReadonlySet<string>): void { this.group_ids = item_ids; this.refresh_outlines(); }

    private refresh_labels(): void {
        this.sync_parts();
        for (const [id, group] of this.item_meshes) {
            const label = group.getObjectByName('label');
            if (label !== undefined) label.visible = !this.hand.is_carrying && (id === this.hovered || id === this.selected); show_grips(group, id === this.selected);
        }
        this.refresh_outlines();
    }

    private refresh_outlines(): void {
        const ids = [this.selected, this.mount_id, ...this.group_ids];
        const hover = this.hovered && !this.hand.carries(this.hovered) && typeof this.workshop_items[this.hovered]?.kind === 'string' ? this.hovered : null;
        this.marks.outline(ids.filter(id => id !== null && !this.hand.carries(id)), this.is_high_contrast, hover);
    }

    /** Resting near an edge or on a drawer front, with a thing in the hand, moves the view there. */
    private drawer_dwell(event: PointerEvent, ray: THREE.Raycaster): void {
        const slot_id = this.frames[this.bench_index]?.slot_id ?? '';
        point_dwell({ dwell: this.dwell, event, canvas: this.canvas, ray, room: this.room, frames: this.frames, bench_index: this.bench_index, level: this.level, open_drawer: this.drawer_open(slot_id) });
    }

    private set_mount(machine_id: string | null): void { if (machine_id !== this.mount_id) { this.mount_id = machine_id; this.refresh_outlines(); } }

    private dwelled(action: DwellAction): void {
        if (this.view || !this.hand.is_busy) return;
        if (action.kind === 'level') this.events.on_focus_request(this.bench_index, action.level);
        else if (action.kind === 'drawer') this.open_drawer(this.frames[this.bench_index]?.slot_id ?? '', action.drawer);
        else if (this.frames[this.bench_index + action.step] !== undefined) this.events.on_focus_request(this.bench_index + action.step, this.level);
    }
}
