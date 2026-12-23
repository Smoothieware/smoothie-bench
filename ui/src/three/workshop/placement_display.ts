// External
import * as THREE from 'three';

// Ours
import type { MachineDefinition, PartsView } from '@shared-types/generated';
import { pick_position } from '../../workshop/feeders';
import { STAGE_LAYER } from './stage_focus';

/** Feeder references and synthetic packages in the machine's millimetre frame. */
export class PlacementDisplay {
    private readonly parts = new THREE.Group();
    private readonly body = new THREE.BoxGeometry(5, 3, 3);
    private readonly pins = new THREE.BoxGeometry(6, 2.8, 0.6);
    private readonly epoxy = new THREE.MeshStandardMaterial({ color: 0x191927 });
    private readonly tin = new THREE.MeshStandardMaterial({ color: 0xcacdd3 });
    private signature = '';

    /** Anchor the shop lanes before the next power cycle registers them with the simulator. */
    public constructor(root: THREE.Group, axes: MachineDefinition['axes']) {
        for (let lane = 0; lane < 8; lane++) {
            const anchor = new THREE.Object3D();
            anchor.name = `pickup:${lane}`;
            anchor.position.set(...pick_position(lane, axes));
            root.add(anchor);
        }
        root.add(this.parts);
    }

    /** The reported release is the nozzle contact point on top of each package. */
    public update(state: PartsView): boolean {
        const signature = JSON.stringify(state.placed);
        if (this.signature === signature) return false;
        this.signature = signature;
        this.parts.clear();
        for (const part of state.placed) {
            const body = new THREE.Mesh(this.body, this.epoxy);
            body.position.set(...part.position_mm);
            body.position.z -= 1.5;
            const pins = new THREE.Mesh(this.pins, this.tin);
            pins.position.z = -1.2;
            body.add(pins);
            body.layers.enable(STAGE_LAYER);
            pins.layers.enable(STAGE_LAYER);
            this.parts.add(body);
        }
        return true;
    }

    /** Each display owns its shared meshes for the lifetime of the machine. */
    public dispose(): void {
        this.parts.removeFromParent();
        this.body.dispose();
        this.pins.dispose();
        this.epoxy.dispose();
        this.tin.dispose();
    }
}
