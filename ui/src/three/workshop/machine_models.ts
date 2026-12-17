// External
import * as THREE from 'three';

// Ours
import type { MachineDefinition, MachineStateView, PeripheralView } from '@shared-types/generated';
import { bind_tip } from './tool_tracking';
import { KinematicTransforms, blend_joint_value, transform_matrix } from '../kinematics';
import { MachineView } from '../MachineView';
import { mount_equipment } from './wall_equipment';
import { saved_equipment } from './saved_equipment';
import type { BenchFrame } from './workshop_layout';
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

interface Model { sample?: KinematicTransforms; serial: number; view: MachineView; effects: MachineEffects; definition: MachineDefinition; bounds: THREE.Box3; shown: number[]; target: number[] }

export class MachineModels {
    private readonly models = new Map<string, Model>();
    private last_ms = 0;

    public size_tmp(): number { return this.models.size; } // TMP-DIAG
    /** Whether this item's definition is known. */
    public has(item_id: string): boolean { return this.models.has(item_id); }

    /** Builds the model of one machine item. */
    public define(item_id: string, source: MachineDefinition): void {
        const definition = { ...source, tree: saved_equipment(source.tree) };
        this.forget(item_id);
        const view = new MachineView(definition, false);
        // The fixed service panel has a machine-relative pose only in the
        // standalone simulator. In the workshop it lives on the room wall.
        view.link_group('wall_equipment')?.removeFromParent();
        view.root.updateMatrixWorld(true);
        const joints = definition.tree.joints.map(() => 0);
        this.models.set(item_id, { serial: (next_serial += 1), view, definition, effects: new MachineEffects(view, definition, item_id), bounds: new THREE.Box3().setFromObject(view.root), shown: joints, target: [...joints] });
    }

    /** Where this machine holds its work, moving with it; undefined until the definition is known. */
    public part_frame(item_id: string): THREE.Object3D | undefined { return this.models.get(item_id)?.view.part_frame; }

    /** Bind the snapshot tip to the displayed tool link without adding the stock origin. */
    public tip_binding(id: string, machine: MachineStateView): (() => THREE.Vector3) | null {
        const model = this.models.get(id);
        if (!model) return null;
        const { tools, tree } = model.definition;
        const tool = tools.find(t => t.default_tool === machine.tool.active_tool) ?? tools[machine.tool.selected_tool_number ?? 0];
        if (!tool) return null;
        const target = (model.sample ??= new KinematicTransforms(tree)).apply(machine.joint_values);
        const link = model.view.link_group(tool.attached_to);
        const mount = target.get(tool.attached_to);
        const frame = model.view.part_frame;
        const parent = frame.parent === model.view.root ? new THREE.Matrix4() : target.get(frame.parent?.name.slice(5) ?? '');
        if (!link || !mount || !parent) return null;
        const local = bind_tip(new THREE.Vector3(...machine.tool.tip_part_mm), parent.clone().multiply(frame.matrix), mount);
        if (!local) return null;
        return () => link.localToWorld(local.clone());
    }

    /** Deliver impact samples even while all joints are pinned at the frame. */
    public impact(item_id: string, machine: MachineStateView): boolean {
        return this.models.get(item_id)?.view.impact.sample(machine) ?? false;
    }

    /** The simulator's joint values; true when they differ from what was asked before. */
    public set_joints(item_id: string, values: readonly number[]): boolean {
        const model = this.models.get(item_id);
        if (model === undefined || model.target.every((value, index) => value === (values[index] ?? 0))) return false;
        model.target = model.target.map((_, index) => values[index] ?? 0);
        return true;
    }

    /** What is running on the machine (spindle, fans, laser); true when that changed. */
    /** Tells one machine's rotors whether the simulation is paused, so they freeze at their measured angle. */
    public set_paused(item_id: string, is_paused: boolean): void {
        const model = this.models.get(item_id);
        if (model !== undefined) model.effects.is_paused = is_paused;
    }

    public set_peripherals(item_id: string, peripherals: readonly PeripheralView[], is_powered: boolean, sim_time_us: number | null = null): boolean {
        return this.models.get(item_id)?.effects.set_peripherals(peripherals, is_powered, sim_time_us) ?? false;
    }

    /** Puts each known model in place of the generic look of its item (after every rebuild of the room). */
    public dress(items: ReadonlyMap<string, THREE.Group>, size_of: (item_id: string) => readonly [number, number, number] | undefined,
        frames: readonly BenchFrame[] = []): void {
        const occupied: THREE.Box3[] = [];
        for (const [id, item] of items) {
            if (!item.userData.on_wall) continue;
            const size = size_of(id);
            if (!size) continue;
            occupied.push(new THREE.Box3().setFromCenterAndSize(item.position, new THREE.Vector3(size[0]*MM, size[2]*MM, 4)));
        }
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
            mark_core_links(model);
            holder.add(model.view.root);
            group.add(holder);
            mount_controls(group, `definition:${item_id}:${model.serial}`);
            group.userData.bed = bed_place(model, holder);
            const equipment = model.view.link_group('wall_equipment');
            if (equipment && frames.length && group.parent) {
                const body = model.bounds.getSize(new THREE.Vector3());
                mount_equipment({ equipment, group, frames, size: [body.x, body.y, body.z], occupied, room: group.parent });
            }
        }
    }

    /** True when the only thing moving is a free-running fan or spindle (a slow picture rate is enough). */
    public is_only_spinning = false;

    /** Eases every model towards its target; true while any still moves. */
    public advance(now_ms: number): boolean {
        const elapsed_ms = Math.min(100, now_ms - this.last_ms);
        const share = 1 - Math.exp(-elapsed_ms / EASE_MS);
        this.last_ms = now_ms;
        let is_moving = false;
        this.is_only_spinning = false;
        let is_spinning = false;
        for (const model of this.models.values()) {
            is_moving = model.view.impact.advance(now_ms) || is_moving;
            is_moving = model.effects.advance(elapsed_ms / 1000, model.shown) || is_moving;
            is_spinning = model.effects.is_spinning || is_spinning;
            if (model.shown.every((value, index) => value === model.target[index])) continue;
            model.shown = model.shown.map((value, index) => {
                const target = model.target[index] ?? 0;
                if (Math.abs(target - value) < SETTLED) return target;
                return blend_joint_value(model.definition.tree.joints[index]?.kind ?? 'fixed', value, target, share);
            });
            model.view.update(model.shown);
            is_moving = true;
        }
        this.is_only_spinning = is_spinning && !is_moving;
        return is_moving || is_spinning;
    }

    public forget(item_id: string): void {
        this.models.get(item_id)?.view.link_group('wall_equipment')?.removeFromParent();
        this.models.get(item_id)?.view.dispose();
        this.models.delete(item_id);
    }

    /** Keeps a model's meshes out of the room's disposal before the room is rebuilt. */
    public detach(): void {
        for (const model of this.models.values()) {
            model.view.link_group('wall_equipment')?.removeFromParent();
            model.view.root.removeFromParent();
        }
    }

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

/** Flag each link's group as a working part (the link that carries the work, or the tool) or not: what a click uses (spec 7.32.1). */
function mark_core_links(model: Model): void {
    const { links, root } = model.definition.tree;
    for (const link of links) {
        const group = model.view.link_group(link.link_id);
        if (group === undefined) continue;
        const is_working = link.link_id !== root && link.attachments.some(attachment => 'workpiece_mount' in attachment || 'tool_mount' in attachment);
        group.userData['core'] = is_working;
        const name = link.link_id.toLowerCase();
        const kind = link.attachments.some(a => 'tool_mount' in a) ? 'Spindle housing'
            : /motor/.test(name) ? 'Motor' : /carriage|gantry|slide/.test(name) || (group.userData.moving && !is_working) ? 'Carriage' : null;
        if (kind) group.userData.detail = kind;
        group.traverse(child => {
            if (!(child instanceof THREE.Mesh)) return;
            if (child.name.startsWith('fixture:')) child.userData.detail = 'Fixture';
            const tag = String(child.userData.tag ?? '').toLowerCase();
            if (/cutter|endmill|collet/.test(tag)) child.userData.detail = 'Cutter';
            else if (/motor/.test(tag)) child.userData.detail = 'Motor';
            else if (/fixture|vise/.test(tag)) child.userData.detail = 'Fixture';
        });
        // Keep one marker per mount even when rebuilding the room around a reused model.
        for (const attachment of link.attachments) {
            if (!('tool_mount' in attachment) || group.getObjectByName('tool_tip:' + attachment.tool_mount.mount_id)) continue;
            const point = new THREE.Object3D();
            point.name = `tool_tip:${attachment.tool_mount.mount_id}`;
            point.matrixAutoUpdate = false;
            point.matrix.copy(transform_matrix(attachment.tool_mount.offset));
            group.add(point);
        }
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
    // MachineView updates each link's matrix in machine coordinates. Keep hit
    // testing on the moving table, even when it travels after the room loads.
    const initial = new THREE.Vector3().setFromMatrixPosition(group.matrix);
    return {
        half: { x_mm: size.x / 2, y_mm: size.y / 2 },
        get top_m() { return holder.position.y + (box.max.z + group.matrix.elements[14] - initial.z) * MM; },
        get centre() {
            return {
                x_mm: centre.x + holder.position.x / MM + group.matrix.elements[12] - initial.x,
                y_mm: centre.y - holder.position.z / MM + group.matrix.elements[13] - initial.y,
            };
        },
    };
}
