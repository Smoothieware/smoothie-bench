// External
import * as THREE from 'three';

// Ours
import type { MachineDefinition, PeripheralView } from '@shared-types/generated';
import { blend_joint_value } from '../kinematics';
import { MachineView } from '../MachineView';
import { MachineEffects } from './machine_effects';
import { dispose_visual } from './item_visual';
import type { BedPlace } from './work_area';
import { mount_controls, release_controls, strip_controls } from './control_mount';

/**
 * The machines of the room drawn from their own definitions: the same link tree and pose rule as the Simulation page, so
 * what moves in the room is what the machine really has. Replaces the generic gantry of `item_visual` once the
 * definition has arrived; joint values ease towards what the simulator last reported.
 */

const MM = 0.001;
/** Time for a reported pose to be mostly reached, ms. */
const EASE_MS = 90;
const SETTLED = 0.01;
let next_serial = 0;

interface Model { serial: number; view: MachineView; effects: MachineEffects; definition: MachineDefinition; bounds: THREE.Box3; shown: number[]; target: number[] }

export class MachineModels {
    private readonly models = new Map<string, Model>();
    private last_ms = 0;

    /** Whether this item's definition is known. */
    public has(item_id: string): boolean { return this.models.has(item_id); }

    /** Builds the model of one machine item. */
    public define(item_id: string, definition: MachineDefinition): void {
        this.forget(item_id);
        const view = new MachineView(definition, false);
        view.root.updateMatrixWorld(true);
        const joints = definition.tree.joints.map(() => 0);
        this.models.set(item_id, { serial: (next_serial += 1), view, definition, effects: new MachineEffects(view, definition), bounds: new THREE.Box3().setFromObject(view.root), shown: joints, target: [...joints] });
    }

    /** Where this machine holds its work, moving with it; undefined until the definition is known. */
    public part_frame(item_id: string): THREE.Object3D | undefined { return this.models.get(item_id)?.view.part_frame; }

    /** The simulator's joint values; true when they differ from what was asked before. */
    public set_joints(item_id: string, values: readonly number[]): boolean {
        const model = this.models.get(item_id);
        if (model === undefined || model.target.every((value, index) => value === (values[index] ?? 0))) return false;
        model.target = model.target.map((_, index) => values[index] ?? 0);
        return true;
    }

    /** What is running on the machine (spindle, fans, laser); true when that changed. */
    public set_peripherals(item_id: string, peripherals: readonly PeripheralView[], is_powered: boolean): boolean {
        return this.models.get(item_id)?.effects.set_peripherals(peripherals, is_powered) ?? false;
    }

    /** Puts each known model in place of the generic look of its item (after every rebuild of the room). */
    public dress(items: ReadonlyMap<string, THREE.Group>, size_of: (item_id: string) => readonly [number, number, number] | undefined): void {
        for (const [item_id, model] of this.models) {
            const group = items.get(item_id);
            const size = size_of(item_id);
            const generic = group?.getObjectByName('visual:machine');
            if (group === undefined || size === undefined || generic === undefined) continue;
            release_controls(group);
            group.remove(generic);
            dispose_visual(generic as THREE.Group);
            const holder = new THREE.Group();
            holder.name = 'model';
            // The machine frame is Z up in millimetres; the room is Y up in metres. Feet on the bench, centred.
            const centre = model.bounds.getCenter(new THREE.Vector3());
            holder.scale.setScalar(MM);
            holder.rotation.x = -Math.PI / 2;
            holder.position.set(-centre.x * MM, -(size[2] / 2) * MM - model.bounds.min.z * MM, centre.y * MM);
            strip_controls(model.view.root);
            mark_moving_links(model);
            holder.add(model.view.root);
            group.add(holder);
            mount_controls(group, `definition:${item_id}:${model.serial}`);
            group.userData.bed = bed_place(model, holder);
        }
    }

    /** Eases every model towards its target; true while any still moves. */
    public advance(now_ms: number): boolean {
        const elapsed_ms = Math.min(100, now_ms - this.last_ms);
        const share = 1 - Math.exp(-elapsed_ms / EASE_MS);
        this.last_ms = now_ms;
        let is_moving = false;
        for (const model of this.models.values()) {
            is_moving = model.effects.advance(elapsed_ms / 1000, model.shown) || is_moving;
            if (model.shown.every((value, index) => value === model.target[index])) continue;
            model.shown = model.shown.map((value, index) => {
                const target = model.target[index] ?? 0;
                if (Math.abs(target - value) < SETTLED) return target;
                return blend_joint_value(model.definition.tree.joints[index]?.kind ?? 'fixed', value, target, share);
            });
            model.view.update(model.shown);
            is_moving = true;
        }
        return is_moving;
    }

    public forget(item_id: string): void {
        this.models.get(item_id)?.view.dispose();
        this.models.delete(item_id);
    }

    /** Keeps a model's meshes out of the room's disposal before the room is rebuilt. */
    public detach(): void { for (const model of this.models.values()) model.view.root.removeFromParent(); }

    public dispose(): void { for (const item_id of [...this.models.keys()]) this.forget(item_id); }
}

/** Tags the link groups that move (their own joint is not fixed, or an ancestor's is not) so the controls know what is frame. */
function mark_moving_links(model: Model): void {
    const { links, joints } = model.definition.tree;
    const by_link = new Map(links.map(link => [link.link_id as string, link]));
    const joint_of = new Map(joints.map(joint => [joint.joint_id as string, joint]));
    const moves = (link_id: string, depth = 0): boolean => {
        const link = by_link.get(link_id);
        const joint = link?.parent_joint == null ? undefined : joint_of.get(link.parent_joint as string);
        if (joint === undefined || depth > 64) return false;
        return joint.kind !== 'fixed' || moves(joint.parent_link as string, depth + 1);
    };
    for (const link of links) {
        const group = model.view.link_group(link.link_id);
        if (group !== undefined) group.userData['moving'] = moves(link.link_id as string);
    }
}

/** The bed as drawn: the top and extent of the link that carries the workpiece, in the item's own frame. */
function bed_place(model: Model, holder: THREE.Group): BedPlace | undefined {
    const link = model.definition.tree.links.find(one => one.attachments.some(attachment => 'workpiece_mount' in attachment));
    const group = link === undefined ? undefined : model.view.link_group(link.link_id);
    if (group === undefined) return undefined;
    const box = new THREE.Box3();
    // Work held on the frame itself: the holder's footprint is the bed, not the whole frame.
    const holder_shape = link?.link_id === model.definition.tree.root ? model.definition.workholding?.[0] : undefined;
    if (holder_shape !== undefined && 'box' in holder_shape.footprint) {
        const [x, y, z] = holder_shape.footprint.box.size;
        box.setFromCenterAndSize(new THREE.Vector3(...holder_shape.mount_offset.translation), new THREE.Vector3(x, y, z));
    }
    else for (const child of group.children) {
        if (!(child instanceof THREE.Mesh)) continue;
        child.geometry.computeBoundingBox();
        box.union(child.geometry.boundingBox!.clone().applyMatrix4(child.matrix).applyMatrix4(group.matrix));
    }
    if (box.isEmpty()) return undefined;
    const size = box.getSize(new THREE.Vector3());
    const centre = box.getCenter(new THREE.Vector3());
    return {
        half: { x_mm: size.x / 2, y_mm: size.y / 2 },
        top_m: holder.position.y + box.max.z * MM,
        centre: { x_mm: centre.x + holder.position.x / MM, y_mm: centre.y - holder.position.z / MM },
    };
}
