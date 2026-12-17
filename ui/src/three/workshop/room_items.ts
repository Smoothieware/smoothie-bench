// External
import * as THREE from 'three';

// Ours
import type { ShopEntry, Item, Workshop } from '@shared-types/generated';
import type { DrawerControl } from './drawer_control';
import type { RoomCamera } from './room_camera';
import type { Hand } from './hand';
import { build_bench } from './bench_build';
import { visible_items } from './workshop_layout';
import { item_screen_box, item_screen_position } from './item_screen';
import { machine_tray } from './machine_view';

import { lamp_head_screen, relight_lamp, rig_of, type LampLighting } from './task_lamp_hand';
import { IdleWork } from './idle_work';
import { LampLightCache } from './lamp_light_cache';
import { dispose_visual } from './item_visual';
import { build_item_group } from './item_group';
import { MachineModels } from './machine_models';
import { OpenFrames } from './open_frames';
import { item_world_centre } from './item_world_centre';
import type { BenchFrame } from './workshop_layout';
import { build_lamp, lamp_model_of, saved_pose } from './task_lamp';
import { Lids } from './laptop_lid';
import { Mechanisms } from './mechanisms';
import { WorkBeds } from './work_beds';

/** Own the room's item meshes, fitted equipment and machine definitions. */
export abstract class RoomItems {
    /** Request a redraw after lighting changes. */
    public abstract readonly canvas: HTMLCanvasElement;
    public abstract readonly eye: RoomCamera;

    /** Screen position (in canvas pixels) of an item, for overlays and tests; null when it is not drawn. */
    public screen_position(item_id: string, is_above = false): { x: number; y: number } | null {
        const group = this.item_meshes.get(item_id);
        if (group === undefined) return null;
        const size = is_above ? this.catalogue.get(this.host_catalogue_id(item_id))?.size_mm : undefined;
        return item_screen_position(group, size, this.lids.is_open(item_id), this.eye.camera, this.canvas);
    }

    /** What an item fills on the canvas, in canvas pixels (its label and marks left out): where its name tag goes, clear of it. */
    public screen_box(item_id: string): { x: number; top: number; bottom: number } | null {
        return item_screen_box({ group: this.item_meshes.get(item_id), camera: this.eye.camera, canvas: this.canvas });
    }

    public lamp_head_position(item_id: string, joint?: 'yaw' | 'shoulder' | 'elbow' | 'tilt'): { x: number; y: number } | null { return lamp_head_screen(this.item_meshes.get(item_id), this.eye.camera, this.canvas, joint); }

    /** Eligibility is checked again on release, after a possible workshop refresh. */
    public drawn(id: string): boolean { return this.item_meshes.has(id); }

    public is_lid_open(item_id: string): boolean { return this.lids.is_open(item_id); }

    public set_lid(item_id: string, is_open: boolean): void { this.lids.set(item_id, is_open); }
    /** Assemble static items before fitting stock and measuring the camera destination. */
    protected assemble({ workshop, host, hand, drawers, texture }: {
        workshop: Workshop; host: string | null; hand: Hand; drawers: DrawerControl; texture: THREE.CanvasTexture;
    }) {
        this.models.detach();
        for (const child of [...this.room.children]) {
            this.room.remove(child);
            if (!hand.holds(child)) dispose_visual(child);
        }
        this.item_meshes.clear();
        this.open_frames.clear();
        this.workshop_items = workshop.items;
        drawers.reveal(this.selected === null ? undefined : workshop.items[this.selected]);
        this.hovered = null;
        this.frames.forEach(frame => this.room.add(build_bench(frame, texture, drawers.pose(frame.slot_id))));
        // Items fitted to a machine are placed relative to it, so machines are added first.
        const host_entry = host === null ? undefined : this.catalogue.get(this.host_catalogue_id(host));
        const loose = host === null ? [] : machine_tray(workshop, host, this.catalogue);
        const shown = visible_items(workshop).filter(item => typeof item.location === 'string' || !('drawer' in item.location)
            || loose.includes(item) || drawers.shows_items(item.location.drawer.slot, item.location.drawer.drawer));
        for (const item of shown.filter(candidate => typeof candidate.location === 'string' || !('on_machine' in candidate.location))) this.add_item(item);
        this.models.dress(this.item_meshes, id => this.catalogue.get(this.host_catalogue_id(id))?.size_mm, this.frames);
        return { host_entry, loose, shown };
    }

    public abstract wake(): void;
    public readonly room = new THREE.Group();
    protected readonly item_meshes = new Map<string, THREE.Group>();
    protected frames: BenchFrame[] = [];
    protected catalogue = new Map<string, ShopEntry>();
    protected readonly open_frames = new OpenFrames();
    protected readonly lids = new Lids();
    protected readonly mechanisms = new Mechanisms();
    protected hovered: string | null = null;
    protected selected: string | null = null;
    public readonly models = new MachineModels(); // Machines drawn from their definitions.
    /** Work deferred to idle time (fine lamp light), owned by the room and stopped with it. */
    protected readonly idle = new IdleWork();
    /** Lamp light already traced, so a room rebuild with nothing moved does not trace again. */
    protected readonly lighting: LampLighting = { cache: new LampLightCache(), idle: this.idle, wake: () => this.frame_request() };
    /** Asks for one more frame (a refined lamp picture); the scene replaces it with its render gate's single-frame request. */
    protected frame_request: () => void = () => this.wake();
    protected readonly beds = new WorkBeds(this.item_meshes, id => this.catalogue.get(this.host_catalogue_id(id)), id => this.workshop_items[id]);

    protected centre_of(item: Item, entry: ShopEntry): { x: number; y: number; z: number } | null {
        return item_world_centre({ meshes: this.item_meshes, frames: this.frames, items: this.workshop_items, entry_of: id => this.catalogue.get(this.host_catalogue_id(id)), catalogue: id => this.catalogue.get(id) }, item, entry);
    }

    protected workshop_items: Record<string, Item | undefined> = {};
    protected host_catalogue_id(item_id: string): string { return this.workshop_items[item_id]?.catalogue_id ?? ''; }

    protected add_item(item: Item): void {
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
    protected relight_lamps(is_resting: boolean, only: ReadonlySet<unknown> | null = null): void {
        for (const group of this.item_meshes.values()) {
            const rig = rig_of(group);
            if (rig !== null && (only === null || only.has(rig))) relight_lamp(group, rig, this.room, this.item_meshes, this.frames, is_resting, this.lighting);
        }
        this.wake();
    }
}
