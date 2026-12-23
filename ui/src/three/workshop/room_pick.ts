// External
import * as THREE from 'three';

// Ours
import type { Item } from '@shared-types/generated';
import { is_core_part } from './part_role';
import { panel_tag } from '../panel_pick';
import { describe_room_action } from '../../workshop/item_actions';
import type { RoomActionDescription } from '../../workshop/item_actions';
import { HOOD, HOOD_WORDS } from './laptop_lid';
import type { Lids } from './laptop_lid';
import type { Mechanism } from './models/kit';
import { working_part, type Mechanisms } from './mechanisms';
import type { WorkBeds } from './work_beds';
import type { OpenFrames } from './open_frames';
import type { WorkshopSceneEvents } from './scene_events';
import { ROCKER, ESTOP } from './power_rocker';
import { DIAL_FEED, DIAL_SPINDLE } from './panel_dial';

export interface RoomHit {
    face?: THREE.Object3D;
    detail_id?: string;
    detail_label?: string;
    node?: THREE.Object3D;
    id: string;
    mesh: string | null;
    is_core: boolean;
    panel: string | null;
    control?: { name: string; words: string; kind: Mechanism['kind'] };
    point?: THREE.Vector3;
    surface?: THREE.Vector3;
    /** World normal of the live stock face under the pointer. */
    surface_normal?: THREE.Vector3;
}

interface PickHost {
    groups: ReadonlyMap<string, THREE.Group>;
    stage_targets: () => readonly THREE.Group[] | undefined;
    ray: THREE.Raycaster;
    camera: THREE.Camera;
    machine: (id: string) => boolean;
    frames: OpenFrames;
    events: WorkshopSceneEvents;
    item: (id: string) => Item | undefined;
    lids: Lids;
    beds: WorkBeds;
    mechanisms: Mechanisms;
    wake: () => void;
}

/** Hover, ordinary clicks and clicks in a close view use the same hit and activation rules. */
export class RoomPick {
    public constructor(private readonly host: PickHost) {}

    /** Keyboard zoom uses the same visible surface as a pointer at the shifted optical axis. */
    public centre_hit(): THREE.Vector3 | undefined {
        const { camera, ray } = this.host;
        const saved = ray.ray.clone();
        try {
            ray.camera = camera;
            ray.set(camera.getWorldPosition(new THREE.Vector3()), camera.getWorldDirection(new THREE.Vector3()));
            return this.hit()?.point;
        } finally { ray.ray.copy(saved); }
    }

    /** Use the nearest item, falling back to an open machine frame. */
    public hit(): RoomHit | null {
        const only = this.host.stage_targets();
        const { groups, ray, frames } = this.host;
        const hit = ray.intersectObjects(only === undefined ? [...groups.values()] : [...only], true).find(entry => {
            // Three raycasts hidden descendants too, including a replaced stock blank.
            for (let at: THREE.Object3D | null = entry.object; at; at = at.parent) {
                // The floating name tag is not something to click.
                if (!at.visible || at.name === 'label' || at.userData.probe_mark || at.userData.ignore_pick) return false;
            }
            // A section cuts the drawing, not the geometry: a face on the cut-away side is not there.
            const material = (entry.object as THREE.Mesh).material as THREE.Material | undefined;
            return !material?.clippingPlanes?.some(plane => plane.distanceToPoint(entry.point) < 0);
        });
        let node: THREE.Object3D | null = hit?.object ?? null;
        while (node !== null && hit) {
            const id: unknown = node.userData.item_id;
            if (typeof id === 'string') {
                const item = this.host.item(id);
                const mounted = this.mounted_on(id);
                let detail: THREE.Object3D | null = hit.object;
                while (detail && detail !== node && !detail.userData.detail) detail = detail.parent;
                let label: string | undefined = mounted && item?.kind === 'stock' ? 'Stock'
                    : mounted && item?.kind === 'workholding' ? 'Fixture' : mounted && item?.kind === 'tool' ? 'Cutter'
                    : hit.object.userData.room_tile || hit.object.name === 'real_workpiece' ? 'Stock' : detail?.userData.detail;
                // On combined spindle visuals the mount is the semantic endpoint, independent of triangle order.
                if (label === 'Spindle housing' && detail) {
                    const tip = detail.children.find(child => child.name.startsWith('tool_tip:')
                        && child.getWorldPosition(new THREE.Vector3()).distanceTo(hit.point) <= 0.01);
                    if (tip) { detail = tip; label = 'Tool tip'; }
                }
                let dial: THREE.Object3D | null = hit.object;
                while (dial && dial !== node && !dial.userData.dial) dial = dial.parent;
                const part = working_part(hit.object, node);
                const control = part ? describe_control(part) : undefined;
                return {
                    detail_id: label ? label + '/' + (mounted || label === 'Stock' ? id : detail?.uuid) : undefined,
                    detail_label: label, node: label ? detail ?? node : undefined,
                    face: hit.object, id, control, point: hit.point, mesh: dial?.userData.dial ?? hit.object.name,
                    is_core: is_core_part(hit.object), panel: panel_tag(hit.object.userData.tag),
                    surface: hit.object.userData.room_tile ? hit.point : undefined,
                    surface_normal: hit.object.userData.room_tile && hit.face ? hit.face.normal.clone().transformDirection(hit.object.matrixWorld) : undefined,
                };
            }
            node = node.parent;
        }
        const id = hit === undefined && only === undefined ? frames.pick(ray.ray) : null;
        return id === null ? null : { id, mesh: null, is_core: false, panel: null };
    }

    /** The machine a thing lies on, or null. */
    public mounted_on(item_id: string): string | null {
        const location = this.host.item(item_id)?.location;
        return location !== undefined && typeof location !== 'string' && 'on_machine' in location ? location.on_machine.machine : null;
    }

    /** The machine under the pointer, whether the pointer is on it or on a thing lying on it. */
    public zone_target(hit: RoomHit | null): { id: string; group: THREE.Object3D } | null {
        if (hit === null) return null;
        const id = this.mounted_on(hit.id) ?? hit.id;
        const group = this.host.groups.get(id);
        return group !== undefined && this.host.machine(id) ? { id, group } : null;
    }

    /** What a click on this hit would do (the single description hover, cursor and activation share). */
    public describe(hit: RoomHit, core: boolean, stage: boolean, blocked_reason: string | null = null): RoomActionDescription {
        const part = hit.mesh === HOOD ? { kind: 'lid' as const, words: HOOD_WORDS }
            : hit.mesh === ESTOP ? { kind: 'estop' as const, words: 'Emergency stop' }
            : hit.mesh === DIAL_FEED ? { kind: 'dial' as const, words: 'Feed override · drag up or down, Shift for fine steps' }
            : hit.mesh === DIAL_SPINDLE ? { kind: 'dial' as const, words: 'Spindle override · this board has no independent spindle override' }
            : hit.panel?.startsWith('screen:') ? { kind: 'screen' as const, words: 'Open the control screen' }
            : hit.panel === 'button:light' || hit.panel === 'button:work_light' ? { kind: 'button' as const, words: 'Work light' }
            : hit.panel ? { kind: 'button' as const, words: hit.panel.slice('button:'.length).replaceAll('_', ' ') }
            : hit.mesh === ROCKER ? { kind: 'rocker' as const, words: '' }
            : hit.control && !this.is_loose_cutter(hit) ? { kind: 'button' as const, words: hit.control.words } : null;
        return describe_room_action({ item: this.host.item(hit.id), is_core: core, part, is_stage: stage && part === null, blocked_reason });
    }

    /** A loose cutter's entire body can be its spinning part: a click turns it, travel lifts it, and it is named like any thing. */
    private is_loose_cutter(hit: RoomHit): boolean {
        return hit.control?.kind === 'spin' && !hit.panel && this.host.item(hit.id)?.kind === 'tool' && hit.mesh !== ROCKER && hit.mesh !== ESTOP;
    }

    /** Buttons and lid parts own the press even if the pointer later drifts. */
    public is_control(hit: RoomHit): boolean {
        if (this.is_loose_cutter(hit)) return false;
        return ['power', 'estop', 'lid', 'screen', 'button', 'dial'].includes(this.describe(hit, false, false).kind);
    }

    /** Explain controls even when the machine under them is already in close view. */
    public hint(hit: RoomHit, core: boolean, stage: boolean): string | null {
        if (stage && hit.detail_label && !hit.panel && !hit.control && hit.mesh !== ROCKER && hit.mesh !== ESTOP) {
            return hit.detail_label + ' · double-click to inspect';
        }
        return this.describe(hit, core, stage).phrase;
    }

    /** Give an actual switch or screen priority over an animated mechanism behind it. */
    public activate(hit: RoomHit, options: { shift: boolean; stage: boolean }): void {
        const { events, lids, mechanisms, beds } = this.host;
        const { id, mesh, is_core, panel } = hit;
        if (mesh === DIAL_FEED || mesh === DIAL_SPINDLE) return; // The dial acts on press and drag, never on a click.
        if (mesh === ROCKER || mesh === ESTOP) {
            (mesh === ESTOP ? events.on_estop : events.on_power)?.(id);
            return;
        }
        if (panel && events.on_panel_tag?.(id, panel)) return;
        const part = beds.part_at(id, mesh, hit.point, is_core);
        const screen = part === 'core' && this.host.item(id)?.kind === 'computer';
        if (lids.click(id, mesh) || (!screen && hit.control && mechanisms.activate(id, hit.control.name, options.shift))) {
            this.host.wake();
            return;
        }
        if (!options.stage) events.on_item_click(id, options.shift, part);
    }
}

/** Keep the action tied to the visible part picked at pointer down. */
function describe_control(part: THREE.Object3D): { name: string; words: string; kind: Mechanism['kind'] } {
    const { kind } = part.userData.mech as Mechanism;
    const verb = { spin: 'Turn', detent: 'Adjust', press: 'Press', hinge: 'Swing', slide: 'Slide' }[kind];
    const hint = kind === 'spin' || kind === 'detent' ? ' · Shift-click to reverse' : '';
    return { kind, name: part.name, words: `${verb} ${part.name.replaceAll('_', ' ')}${hint}` };
}
