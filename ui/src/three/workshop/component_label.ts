// External
import * as THREE from 'three';

// Ours
import type { MachineStateView } from '@shared-types/generated';
import { component_lines, type ComponentRef } from '../../workshop/component_reading';
import type { StatusReport } from '../../workshop/status_report';
import type { RoomHit } from './room_pick';

interface Sample { machine: MachineStateView; report: StatusReport | null; board: string }
interface Anchor {
    node: THREE.Object3D;
    local: THREE.Vector3;
    ref: ComponentRef;
    label: string;
    due: number;
    pinned: boolean;
}

/** One pointer-transparent readout follows a material point on the moving model. */
export class ComponentLabel {
    private anchor: Anchor | null = null;
    private sample: Sample | null = null;
    private next = 0;
    private text = '';
    private shown = '';
    private readonly ray = new THREE.Raycaster();

    public constructor(private readonly hint: (value: { x: number; y: number; text: string } | null) => void) {}

    /** Only the staged machine publishes into this label. */
    public update(machine: MachineStateView | null, report: StatusReport | null, board: string): void {
        this.sample = machine ? { machine, report, board } : null;
    }

    /** Empty clicks and Escape dismiss a pin before moving the camera. */
    public dismiss(): boolean {
        const pinned = this.anchor?.pinned === true;
        this.anchor = null;
        this.hide();
        return pinned;
    }

    private hide(): void {
        if (this.shown) this.hint(null);
        this.shown = '';
    }

    /** A component click bypasses the hover delay. Controls always keep their own gesture. */
    public target(hit: RoomHit | null, pin: boolean, now = performance.now()): boolean {
        if (this.anchor?.pinned && !pin) return true;
        const node = hit?.node;
        const ref = node?.userData.instrument as ComponentRef | undefined;
        if (!node || !ref || !hit?.point || hit.panel || hit.control) {
            this.dismiss();
            return false;
        }
        if (this.anchor?.node !== node || pin) {
            this.hide();
            this.next = 0;
            this.anchor = { node, ref, local: node.worldToLocal(hit.point.clone()), label: hit.detail_label ?? '', pinned: pin, due: now + (pin ? 0 : 250) };
        }
        return true;
    }

    /** Reproject on movement. Check visibility against the same staged solids used by the picker. */
    public frame(now: number, camera: THREE.Camera, canvas: HTMLCanvasElement, targets: Iterable<THREE.Object3D>): void {
        const a = this.anchor;
        if (!a || now < a.due) return;
        const roots = [...targets];
        if (!roots.some(root => root.getObjectById(a.node.id))) { this.dismiss(); return; }
        const world = a.node.localToWorld(a.local.clone());
        camera.updateMatrixWorld();
        const p = world.clone().project(camera);
        if (![p.x, p.y, p.z].every(v => Math.abs(v) <= 1)) { this.hide(); return; }
        const x = Math.round((1 + p.x) * canvas.clientWidth / 2);
        const y = Math.round((1 - p.y) * canvas.clientHeight / 2);
        if (now < this.next && this.shown === JSON.stringify([x, y, this.text])) return;
        this.ray.setFromCamera(new THREE.Vector2(p.x, p.y), camera);
        this.ray.far = this.ray.ray.origin.distanceTo(world) - .0003;
        if (this.ray.intersectObjects(roots, true).some(hit => {
            for (let n: THREE.Object3D | null = hit.object; n; n = n.parent) {
                if (!n.visible || n.userData.ignore_pick || n.name === 'label' || n.userData.probe_mark) return false;
            }
            return true;
        })) { this.hide(); this.next = now + 200; return; }
        if (now >= this.next || !this.shown) {
            const sample = this.sample;
            const ref = a.ref.kind === 'motor' && !a.ref.board_id ? { ...a.ref, board_id: sample?.board ?? '' } : a.ref;
            const lines = component_lines(ref, sample?.machine ?? null, sample?.report ?? null);
            this.text = a.label + ' · ' + lines.map(line => line.name + ': ' + (line.value ?? 'Unavailable')).join('\n');
            this.next = now + 200;
        }
        const key = JSON.stringify([x, y, this.text]);
        if (key !== this.shown) this.hint({ x, y, text: this.text });
        this.shown = key;
    }
}
