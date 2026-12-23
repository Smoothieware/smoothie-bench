// External
import * as THREE from 'three';

// Ours
import type { Item } from '@shared-types/generated';
import type { FocusLevel } from '../../workshop/tuning';
import { CURSORS } from './cursors';
import type { MachineGesture } from './room_pointer';
import type { BenchFrame } from './workshop_layout';
import type { LampHand } from './task_lamp_hand';
import { press_bench } from './box_select';
import type { RoomHit, RoomPick } from './room_pick';
import type { HoverZones } from './hover_zones';
import type { TurnGizmo } from './turn_gizmo';
import type { RenderGate } from './render_gate';
import type { Hand } from './hand';
import { first_bench_part, type DrawerControl } from './drawer_control';
import type { RoomCamera } from './room_camera';
import type { MachineDetail } from './machine_detail';
import type { MachineNavigation } from './machine_navigation';
import type { ParcelOpening } from './parcel_opening';
import type { RoomParts } from './room_parts';
import type { RoomTools } from './room_tools';
import type { RoomWorld } from './room_world';
import type { WorkBeds } from './work_beds';
import { room_orbit_target, type RoomOrbitTarget } from './room_orbit_target';
import { hover_words } from './hover_words';
import type { WorkshopSceneEvents } from './scene_events';
import { DIAL_FEED } from './panel_dial';
import { LIGHT, PAUSE } from './operator_panel';
import { PAGE_POINTS, dial_label } from '../../workshop/override_dial';
import type { DialGesture } from './panel_dial_gesture';

/** What the pointer handlers read and change in the room; the scene supplies it, so the handlers never reach into its fields. */
export interface ScenePointerHost {
    readonly canvas: HTMLCanvasElement;
    readonly events: WorkshopSceneEvents;
    readonly eye: RoomCamera;
    readonly instrument: import('./component_label').ComponentLabel;
    readonly tray: import('./pendant_tray').PendantTray;
    readonly beds: WorkBeds;
    readonly drawers: DrawerControl;
    readonly dials: DialGesture;
    readonly gate: RenderGate;
    readonly hand: Hand;
    readonly inspection: MachineDetail;
    readonly item_meshes: Map<string, THREE.Group>;
    readonly lamp_hand: LampHand;
    readonly navigation: MachineNavigation;
    readonly orbit: MachineGesture;
    readonly parts: RoomParts;
    readonly picking: RoomPick;
    readonly rail: RoomTools;
    readonly raycaster: THREE.Raycaster;
    readonly room: THREE.Group;
    readonly turn_gizmo: TurnGizmo;
    readonly world: RoomWorld;
    readonly zones: HoverZones;
    readonly frames: readonly BenchFrame[];
    readonly group_ids: ReadonlySet<string>;
    readonly level: FocusLevel;
    readonly selected: string | null;
    readonly view: { kind: 'machine' | 'parcel'; item_id: string } | null;
    readonly workshop_items: Record<string, Item | undefined>;
    readonly opening: ParcelOpening | null;
    hovered: string | null;
    orbit_subject: string | null;
    finish_unbox(): void;
    refresh_labels(): void;
    relight_lamps(is_resting: boolean, only?: ReadonlySet<unknown> | null): void;
    set_ray(event: MouseEvent): void;
    pick(): RoomHit | null;
    table_under_pointer(): number;
}

/** The room's pointer behaviour: press, drag, release and hover on benches, machines, parcels and tools. */
export class ScenePointer {
    private room_target: RoomOrbitTarget | null = null;
    private cancel_box?: () => void;
    /** The feed dial under the pointer: the keys act on it. */
    private dial_under: string | null = null;
    /** The push button held down, and where it rests. */
    private pushed: (() => void) | null = null;

    public constructor(private readonly h: ScenePointerHost) {}

    /** A panel push button travels 1 mm into its bezel while it is held. */
    private push(hit: RoomHit): void {
        this.release_push();
        const face = hit.face;
        if (face instanceof THREE.Mesh && !face.matrixAutoUpdate && hit.panel?.startsWith('button:')) {
            this.pushed = depress_face(face, this.h.raycaster.ray.direction);
        } else if (hit.mesh === LIGHT || hit.mesh === PAUSE || hit.mesh === 'power') {
            const node = face?.parent;
            if (!node) return;
            const rest = node.position.z;
            this.pushed = () => { node.position.z = rest; };
            node.position.z -= .001;
        }
        if (this.pushed) this.h.gate.wake();
    }

    public release_push(): void {
        if (this.pushed) { this.pushed(); this.pushed = null; this.h.gate.wake(); }
    }

    /** Keys for the dial under the pointer: arrows step by 1, Page keys by 5, Home restores 100%, Escape cancels. True when used. */
    public key(event: KeyboardEvent): boolean {
        if (event.type !== 'keydown') return false;
        const id = this.dial_under;
        if (id === null) return false;
        const step = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1, PageUp: PAGE_POINTS, PageDown: -PAGE_POINTS }[event.key];
        if (step !== undefined) return this.h.dials.step(id, step);
        if (event.key === 'Home') return this.h.dials.reset(id);
        if (event.key === 'Enter') { this.h.dials.enter(id); return true; }
        if (event.key === 'Escape') { this.dial_under = null; this.h.dials.cancel(); return true; }
        return false;
    }

    /** Ends a bench selection in progress. */
    public dispose(): void { this.cancel_box?.(); this.release_push(); }

    public pointer_down(event: PointerEvent): void {
        this.h.parts.clear_cursor();
        // A right button while carrying puts the thing back.
        if (event.button !== 0) { this.h.orbit.cancel(); this.h.hand.abort(event); this.h.rail.take(null); return; }
        this.h.set_ray(event);
        if (this.h.view?.kind === 'machine' && this.h.rail.press(event, this.h.view.item_id)) { this.h.inspection.clear(); return; }
        if (this.h.view?.kind === 'parcel') {
            if (this.is_away_from(this.h.view.item_id)) this.h.events.on_leave_request?.();
            else if (!this.h.opening || this.h.opening.down(this.h.raycaster.ray)) this.h.finish_unbox();
            else { this.h.canvas.style.cursor = this.h.opening.cursor; this.h.gate.wake(); }
            return;
        }
        const prop = this.h.view === null ? this.h.world.props.pick(this.h.raycaster) : null;
        if (prop !== null) { this.h.world.press(prop); this.h.events.on_prop?.(prop); return; }
        if (this.h.view === null && this.h.lamp_hand.press(this.h.raycaster, this.h.item_meshes, this.h.eye.camera)) { this.h.canvas.style.cursor = CURSORS.grab; this.h.events.on_item_click(this.h.lamp_hand.grabbed_id ?? '', false, 'frame'); return; }
        if (this.h.view === null) {
            const pressed = this.h.turn_gizmo.press(this.h.raycaster.ray);
            const target = this.h.turn_gizmo.target_id;
            if (pressed === 'move' && target !== null) this.h.hand.press(target, null, event, this.h.raycaster);
            if (pressed !== null) { this.h.canvas.style.cursor = CURSORS.grabbing; return; }
        }
        const hit = this.h.pick();
        if (this.h.view?.kind === 'machine' && hit?.point && this.h.tray.press(this.h.item_meshes.get(hit.id), hit.mesh, hit.point, event)) {
            this.h.events.on_pendant_lift?.();
            return;
        }
        if (hit?.mesh === DIAL_FEED) { this.h.dials.press(hit.id, event); return; }
        if (hit) this.push(hit);
        if (!this.h.view && this.begin_room_orbit(event, hit)) return;
        // The machine in view is the stage: it is not picked up or moved.
        if (hit !== null && hit.id !== this.h.view?.item_id && !(this.h.view && this.h.workshop_items[hit.id]?.kind === 'pendant')) {
            this.h.hand.press(hit.id, hit.mesh, event, this.h.raycaster, this.h.picking.is_control(hit));
            return;
        }
        if (this.h.view?.kind === 'machine') { this.h.orbit.begin(event, hit); this.h.canvas.style.cursor = CURSORS.grabbing; return; }
        if (this.h.view !== null) return;
        this.cancel_box?.();
        this.cancel_box = press_bench(event, {
            ray: this.h.raycaster, room: this.h.room, frames: this.h.frames, drawers: this.h.drawers, events: this.h.events,
            level: this.h.level, canvas: this.h.canvas, meshes: this.h.item_meshes, camera: this.h.eye.camera,
        });
    }

    /** Shows the name label of the item under the pointer, and only of that one (plus the selected item). */
    public hover(event: PointerEvent): void {
        this.dial_under = null;
        this.h.parts.clear_cursor();
        const rect = this.h.canvas.getBoundingClientRect();
        if (!this.h.view) this.h.eye.sway((event.clientX - rect.left) / rect.width - 0.5, (event.clientY - rect.top) / rect.height - 0.5);
        if (this.h.view?.kind === 'parcel') { this.h.events.on_hint?.(null); this.h.zones.show(null); this.h.set_ray(event); this.h.opening?.hover(this.h.raycaster.ray); this.h.canvas.style.cursor = this.h.opening?.cursor ?? CURSORS.point; this.h.gate.wake(); return; }
        if (this.h.hand.is_busy || this.h.lamp_hand.is_busy) { this.h.events.on_hint?.(null); this.h.zones.show(null); return; }
        this.h.set_ray(event);
        if (this.h.view === null && this.h.lamp_hand.over(this.h.raycaster, this.h.item_meshes) !== null) {
            const box = this.h.canvas.getBoundingClientRect();
            this.h.canvas.style.cursor = CURSORS.grab;
            return this.h.events.on_hint?.({ text: this.h.lamp_hand.hint, x: event.clientX - box.left, y: event.clientY - box.top });
        }
        if (this.h.view === null) {
            const part = this.h.turn_gizmo.hover(this.h.raycaster.ray);
            if (part !== null) {
                this.h.canvas.style.cursor = CURSORS.grab;
                this.h.zones.show(null);
                return this.h.events.on_hint?.({ text: part === 'arrow' ? 'Drag to move it' : 'Drag to turn it (Shift: steps of 45 degrees)', x: event.clientX - rect.left, y: event.clientY - rect.top });
            }
        }
        if (this.h.view?.kind === 'machine' && this.h.rail.hover(event)) return;
        const prop = this.h.view === null ? this.h.world.props.pick(this.h.raycaster) : null;
        this.h.world.props.hover(prop);
        const hit = prop === null ? this.h.pick() : null;
        this.dial_under = hit?.mesh === DIAL_FEED ? hit.id : null;
        if (this.dial_under !== null) this.h.dials.warm(this.dial_under);
        const is_core = hit !== null && this.h.beds.part_at(hit.id, hit.mesh, hit.point, hit.is_core) === 'core';
        const is_stage = hit !== null && hit.id === this.h.view?.item_id;
        this.h.beds.glow(is_core && !is_stage ? hit.id : null);
        this.h.zones.show(this.h.view === null ? this.h.picking.zone_target(hit) : null);
        this.h.zones.set_pointer(hit === null || is_stage ? null : is_core || this.h.picking.mounted_on(hit.id) !== null ? 'core' : 'frame', [event.clientX - rect.left, event.clientY - rect.top]);
        this.h.canvas.style.cursor = prop !== null || (hit && this.h.picking.is_control(hit)) ? CURSORS.point : !hit || is_stage ? '' : is_core ? CURSORS.look : CURSORS.grab;
        const sample = hit?.surface ? this.h.parts.inspect(hit.surface) : null;
        const table = !this.h.view && !prop && !hit && this.h.table_under_pointer() >= 0;
        if (table) this.h.canvas.style.cursor = CURSORS.point;
        const words = hit?.mesh === DIAL_FEED ? 'Feed · ' + dial_label(this.h.dials.state(hit.id).confirmed) + ' · drag or use arrows' : hover_words({
            is_table: table, sample, is_stage, hit, prop_hint: prop === null ? null : this.h.world.props.hint(prop),
            is_free_camera: this.h.navigation.mode === 'free', hint: h => this.h.picking.hint(h, is_core, is_stage),
        });
        if (this.h.instrument.target(is_stage ? hit : null, false)) return;
        this.h.events.on_hint?.(words === null ? null : { text: words, x: event.clientX - rect.left, y: event.clientY - rect.top });
        const id = is_stage ? null : (hit?.id ?? null);
        if (id === this.h.hovered) return;
        this.h.hovered = id;
        this.h.refresh_labels();
        this.h.events.on_item_hover?.(id);
    }

    public pointer_move(event: PointerEvent): void {
        if (this.h.dials.is_busy) { this.h.dials.move(event); return; }
        if (this.h.view?.kind === 'machine') { this.h.set_ray(event); if (this.h.tray.move(this.h.raycaster.ray, event) || this.h.rail.drag(event)) return; }
        if (this.h.orbit.move(event, (dx, dy) => {
            this.h.inspection.clear();
            if (this.h.view === null && this.room_target) {
                this.h.zones.show(null);
                this.h.events.on_hint?.(null);
                this.h.canvas.style.cursor = CURSORS.grabbing;
                this.h.orbit_subject = this.room_target.kind === 'item' ? this.room_target.id : null;
                this.h.eye.orbit_around(this.room_target.pivot, { x: dx, y: dy });
                this.h.gate.wake();
            } else this.h.navigation.drag(dx, dy);
        })) return;
        if (this.h.view?.kind === 'parcel') {
            this.h.set_ray(event);
            if (this.h.opening?.move(this.h.raycaster.ray) === true) this.h.finish_unbox();
            this.h.canvas.style.cursor = this.h.opening?.cursor ?? CURSORS.point;
            this.h.gate.wake();
            return;
        }
        if (this.h.lamp_hand.is_busy) {
            this.h.set_ray(event);
            const rig = this.h.lamp_hand.move(this.h.raycaster.ray, event.shiftKey);
            if (rig !== null && this.h.lamp_hand.is_trace_due(performance.now())) this.h.relight_lamps(false, new Set([rig]));
            this.h.gate.wake();
            return;
        }
        if (this.h.turn_gizmo.is_busy) { this.h.set_ray(event); this.h.turn_gizmo.move(this.h.raycaster.ray, event.shiftKey); return; }
        this.h.hand.move(event);
    }

    public pointer_up(event: PointerEvent): void {
        if (event.button !== 0) return;
        this.release_push();
        if (this.h.tray.finish(id => this.h.events.on_item_click(id, false, 'core'))) return;
        if (this.h.rail.release()) return;
        if (this.h.dials.is_busy) { this.h.dials.up(event); return; }
        if (this.h.orbit.finish(event, pressed => {
            this.h.set_ray(event);
            const hit = this.h.pick();
            if (hit?.detail_id !== pressed?.detail_id || hit?.id !== pressed?.id || hit?.panel !== pressed?.panel || hit?.mesh !== pressed?.mesh) { this.h.inspection.clear(); return; }
            if (!this.h.view) {
                if (hit) this.h.picking.activate(hit, { shift: event.shiftKey, stage: false });
                else if (this.room_target?.kind === 'table') {
                    const index = this.h.table_under_pointer();
                    if (this.h.frames[index]?.slot_id === this.room_target.id) this.h.events.on_table_select?.(index);
                }
                return;
            }
            if (!hit && this.h.instrument.dismiss()) return;
            this.h.instrument.target(hit, true);
            this.h.inspection.click(hit, event);
            if (hit && hit.id === this.h.view?.item_id) this.h.picking.activate(hit, { shift: event.shiftKey, stage: true });
            else if (hit && this.h.workshop_items[hit.id]?.kind === 'pendant') this.h.events.on_item_click(hit.id, false, 'core');
            else if (!hit && this.h.view && this.is_away_from(this.h.view.item_id)) this.h.events.on_leave_request?.();
        })) { this.h.canvas.style.cursor = ''; return; }
        this.h.opening?.up();
        const was_turning = this.h.turn_gizmo.is_busy;
        const turned = this.h.turn_gizmo.release();
        if (was_turning) { this.h.canvas.style.cursor = ''; if (turned !== null) this.h.events.on_item_turn?.(turned.item_id, turned.heading_deg); return; }
        const moved = this.h.lamp_hand.release();
        if (moved !== null) { this.h.relight_lamps(true, new Set([moved])); this.h.canvas.style.cursor = ''; return; }
        const clicked = this.h.hand.up(event);
        if (clicked === null) { this.h.inspection.clear(); return; }
        this.h.set_ray(event);
        const hit = this.h.pick();
        if (this.h.navigation.active && hit?.id === clicked.item_id && hit.detail_id) this.h.inspection.click(hit, event);
        if (hit?.id === clicked.item_id && hit.mesh === clicked.mesh) this.h.picking.activate(hit, { shift: event.shiftKey, stage: false });
    }

    /** Keep group carries, loose tools, drawers and marquee selection on the hand path. */
    private begin_room_orbit(event: PointerEvent, hit: RoomHit | null): boolean {
        const target = room_orbit_target({
            event, hit, table: this.h.frames[this.h.table_under_pointer()], selected: this.h.selected, is_over_bench: Boolean(first_bench_part(this.h.raycaster, this.h.room)),
            group_size: this.h.group_ids.size, zone_id: hit ? this.h.picking.zone_target(hit)?.id ?? null : null, subject: id => this.h.item_meshes.get(id),
        });
        this.room_target = target;
        if (target === null) return false;
        this.h.orbit.begin(event, target.kind === 'table' ? null : hit);
        return true;
    }

    /** Whether the pointer is clearly off a thing; a cut may start just past its edge. */
    private is_away_from(item_id: string): boolean {
        const group = this.h.item_meshes.get(item_id);
        return group === undefined || !this.h.raycaster.ray.intersectsBox(new THREE.Box3().setFromObject(group).expandByScalar(0.08));
    }
}

/** Authored machine caps use millimetres and their local Z normal. Keep the original transform exact. */
export function depress_face(mesh: THREE.Mesh, direction: THREE.Vector3): () => void {
    const rest = mesh.matrix.clone();
    const geometry = mesh.geometry;
    if (!geometry.boundingBox) geometry.computeBoundingBox();
    const depth = geometry.boundingBox?.getSize(new THREE.Vector3()).z ?? 0;
    const sign = new THREE.Vector3(0, 0, 1).transformDirection(mesh.matrixWorld).dot(direction) < 0 ? -1 : 1;
    mesh.matrix.multiply(new THREE.Matrix4().makeTranslation(0, 0, sign * Math.min(1, depth / 2)));
    mesh.matrixWorldNeedsUpdate = true;
    return () => { mesh.matrix.copy(rest); mesh.matrixWorldNeedsUpdate = true; };
}
