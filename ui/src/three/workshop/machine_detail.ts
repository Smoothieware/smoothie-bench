// External
import * as THREE from 'three';

// Ours
import type { RoomHit } from './room_pick';
import { vertices_of } from './machine_view';
import { ESTOP, ROCKER } from './power_rocker';
import { HOOD } from './laptop_lid';
import { local_point, type MachineNavigation } from './machine_navigation';

interface Click { key: string; serial: number; x: number; y: number; time: number }
interface Selection { label: string; points: THREE.Vector3[]; contact: THREE.Vector3; moving: boolean }

/** Match accepted releases only. The browser's double-click is the sole pointer activation. */
export class MachineDetail {
    private first: Click | null = null;
    private pair: Click | null = null;
    private selected: Selection | null = null;

    /** Keep descriptors in local units so selection never retains a disposed mesh. */
    public constructor(private readonly nav: MachineNavigation, private readonly frame: (stock: boolean) => THREE.Object3D | undefined) {}

    /** Invalidate pending clicks on capture loss, wheel, drag and subject change. */
    public clear(reset = false): void {
        this.first = this.pair = null;
        if (reset) { this.selected = null; this.index = -1; }
    }

    /** Name of the keyboard or touch action. */
    public get label(): string | null { return this.selected?.label ?? null; }

    /** Keyboard selection uses exactly the components tagged for pointer inspection. */
    public cycle(step: number): void {
        const choices: THREE.Object3D[] = [];
        this.frame(false)?.traverseVisible(node => {
            if (node.userData.detail || node.name.startsWith('tool_tip:')) choices.push(node);
        });
        if (!choices.length) return;
        this.index = ((this.index < 0 && step < 0 ? 0 : this.index) + step + choices.length) % choices.length;
        const node = choices[this.index]!;
        this.select(node, node.userData.detail ?? 'Tool tip');
    }
    private index = -1;

    /** Reject controls without delaying their physical actions. */
    public click(hit: RoomHit | null, event: MouseEvent): void {
        if (!hit || hit.control || hit.panel || hit.mesh === ROCKER || hit.mesh === ESTOP || hit.mesh === HOOD || !hit.point) {
            this.clear();
            return;
        }
        const click = { key: JSON.stringify([hit.id, hit.detail_id]), serial: this.nav.serial, x: event.clientX, y: event.clientY, time: event.timeStamp };
        const first = this.first;
        this.pair = first && first.key === click.key && first.serial === click.serial && click.time - first.time <= 350
            && Math.hypot(click.x - first.x, click.y - first.y) <= 5 ? click : null;
        this.first = click;
        this.selected = null;
        if (!hit.detail_id || !hit.node) return;
        this.select(hit.node, hit.detail_label ?? 'Component', hit.point);
    }

    /** Copy the bounds now. Stock inspection uses a contact patch in the moving part frame. */
    public select(node: THREE.Object3D, label: string, point?: THREE.Vector3): void {
        const moving = label === 'Stock' && !!this.frame(true);
        const frame = this.frame(moving);
        if (!frame) return;
        frame.updateWorldMatrix(true, false);
        const points = label === 'Stock' ? [] : vertices_of(node);
        const sample = label === 'Tool tip' ? this.nav.tracking.read(String(frame.userData.item_id)) : null;
        const tip = sample && typeof sample !== 'string' ? sample.position() : undefined;
        const contact = local_point(frame.matrixWorld, tip ?? (label === 'Tool tip' ? undefined : point) ?? node.getWorldPosition(new THREE.Vector3()));
        if (!contact) return;
        this.selected = { label, moving, contact, points: points.map(p => frame.worldToLocal(p)) };
    }

    /** The same fresh hit must also own the native double-click. */
    public double(hit: RoomHit | null, event: MouseEvent, reset: () => void): void {
        const pair = this.pair;
        this.clear();
        if (!pair || !hit || pair.serial !== this.nav.serial || pair.key !== JSON.stringify([hit.id, hit.detail_id])
            || event.timeStamp - pair.time > 350 || Math.hypot(event.clientX - pair.x, event.clientY - pair.y) > 5) return;
        if (hit.detail_id) this.focus();
        else reset();
    }

    /** Shared keyboard, touch and double-click dispatch. */
    public focus(): void {
        const selected = this.selected;
        if (!selected) return;
        const frame = this.frame(selected.moving);
        if (!frame) return;
        const world = (): THREE.Vector3 => this.frame(selected.moving)?.localToWorld(selected.contact.clone()) ?? new THREE.Vector3(NaN, NaN, NaN);
        this.nav.detail(selected.points.map(p => frame.localToWorld(p.clone())), world(), selected.moving ? world : undefined);
    }
}
