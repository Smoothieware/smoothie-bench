// External
import * as THREE from 'three';

// Ours
import { bench_sound } from '../../sound';
import type { PlacementContact } from '../../sound/command_cues';
import type { Workshop } from '@shared-types/generated';
import type { DaylightMode } from './daylight';
import { Juice } from './juice';
import { breathe } from './room_life';
import { RoomProps } from './room_props';
import type { PropName, PropState } from './room_props';
import { RoomShell, room_span } from './room_shell';
import type { BenchFrame } from './workshop_layout';

/** Marks every solid mesh under `root` as casting and receiving shadows (labels and lines are left alone). */
export function cast_shadows(root: THREE.Object3D): void {
    root.traverse(node => {
        if (node instanceof THREE.Mesh) { node.castShadow = true; node.receiveShadow = true; }
    });
}

/** The room around the benches and everything alive in it: scenery, hand-operated props and motion. */
export class RoomWorld {
    public readonly shell = new RoomShell();
    public readonly props = new RoomProps();
    public readonly juice: Juice;
    /** Items seen at the last sync with their powered state; null before the first one, so nothing rains in on load. */
    private seen: Map<string, boolean> | null = null;
    private readonly sun: THREE.DirectionalLight;
    private readonly heard = new Set<string>();

    public constructor(scene: THREE.Scene, renderer: THREE.WebGLRenderer) {
        renderer.shadowMap.enabled = true;
        renderer.shadowMap.type = THREE.PCFSoftShadowMap;
        renderer.toneMapping = THREE.ACESFilmicToneMapping;
        renderer.toneMappingExposure = 1.15;
        this.juice = new Juice(scene);
        this.sun = new THREE.DirectionalLight(0xfff2dc, 0.7);
        this.sun.castShadow = true;
        this.sun.shadow.mapSize.set(2048, 2048);
        this.sun.shadow.bias = -0.0006;
        this.sun.shadow.normalBias = 0.01;
        scene.add(this.shell.group, this.props.group, this.sun, this.sun.target);
    }

    public tick(mode: DaylightMode): void {
        this.shell.tick(mode);
        if (!this.juice.is_reduced_motion) breathe(this.props.cat, performance.now() / 1000);
    }

    /** After the benches and items were rebuilt: size the room, and let what is new fall into place. */
    public after_sync(frames: readonly BenchFrame[], room: THREE.Group, items: ReadonlyMap<string, THREE.Group>, workshop: Workshop): void {
        cast_shadows(room);
        if (frames.length > 0) {
            const left = Math.min(...frames.map(frame => frame.left_x));
            const right = Math.max(...frames.map(frame => frame.left_x + frame.width));
            const span = room_span(left, right, Math.max(...frames.map(frame => frame.depth)));
            this.shell.fit(span);
            this.props.fit(span);
            this.aim_sun(span.left, span.right);
        }
        const next = new Map<string, boolean>();
        let order = 0;
        for (const item of Object.values(workshop.items)) {
            if (item === undefined || item.location === 'trash') continue;
            next.set(item.item_id, item.state.powered);
            const group = items.get(item.item_id);
            if (this.seen === null || group === undefined) continue;
            const was = this.seen.get(item.item_id);
            if (was === undefined) this.juice.drop_in(group, order++ * 90);
            else if (!was && item.state.powered) {
                this.juice.squash(group, 0.08);
                this.juice.dust(group.position.clone().add(new THREE.Vector3(0, 0.12, 0)), 0x8ee6a8, 0.3);
            }
        }
        this.seen = next;
    }

    /** Contact belongs to the accepted command after its destination is displayed. */
    public landed(contact: PlacementContact, group: THREE.Group): boolean {
        const key = JSON.stringify([contact.workshop, contact.command, contact.item]);
        if (this.heard.has(key)) return false;
        this.heard.add(key);
        if (this.heard.size > 256) {
            const oldest = this.heard.values().next().value;
            if (oldest !== undefined) this.heard.delete(oldest);
        }
        const mass = contact.mass_g;
        const tuning = mass !== null && Number.isFinite(mass) && mass > 0
            ? { gain: THREE.MathUtils.clamp(1 + Math.log10(mass / 500) * 0.13, 0.65, 1.2), pitch: 1 - 0.2 * THREE.MathUtils.clamp(Math.log10(mass / 500) / 2, 0, 1) }
            : undefined;
        bench_sound.play(contact.cue, tuning);
        if (!this.juice.is_reduced_motion) {
            if (contact.cue === 'metal_contact' || contact.cue === 'wood_contact' || contact.cue === 'parcel_contact') this.juice.land(group, contact.cue);
            const bounds = new THREE.Box3().setFromObject(group);
            this.juice.dust(group.getWorldPosition(new THREE.Vector3()).setY(bounds.min.y));
        }
        return true;
    }

    public set_state(state: PropState): void { this.props.set_state(state); }

    /** A hand on a prop: it moves before anything else happens. */
    public press(name: PropName): void {
        if (name === 'cat') {
            const to = this.props.next_spot();
            if (to !== null) this.juice.hop(this.props.cat, to);
            return;
        }
        if (name === 'mug') {
            this.props.sip();
            this.juice.squash(this.props.mug, 0.2);
            this.juice.dust(this.props.mug.position.clone().add(new THREE.Vector3(0, 0.1, 0)), 0xffffff, 0.04);
            return;
        }
        const part = this.props.part_of(name);
        if (part === null) return;
        if (name === 'switch' || name === 'radio') this.juice.press(part, 'z', 0.014);
        else this.juice.press(part, 'y', name === 'stop' ? 0.035 : 0.02);
    }

    private aim_sun(left: number, right: number): void {
        const middle = (left + right) / 2;
        const half = (right - left) / 2 + 0.3;
        this.sun.position.set(middle + 1.2, 3.4, 2.2);
        this.sun.target.position.set(middle, 0.7, -0.2);
        const view = this.sun.shadow.camera;
        view.left = -half; view.right = half; view.top = 2.4; view.bottom = -2.4;
        view.near = 0.5; view.far = 8;
        view.updateProjectionMatrix();
    }
}
