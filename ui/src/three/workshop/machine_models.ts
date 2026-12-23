// External
import * as THREE from 'three';

// Ours
import { PlacementDisplay } from './placement_display';
import type { PartsView } from '@shared-types/generated';
import { instrument } from '../../workshop/instrument';
import { text_key } from './model_bake';
import type { MachineDefinition, MachineStateView, PeripheralView } from '@shared-types/generated';
import { bind_tip, rack_spindle } from './tool_tracking';
import { KinematicTransforms, blend_joint_value, transform_matrix } from '../kinematics';
import { MachineView } from '../MachineView';
import type { ApiService } from '../../services/ApiService';
import { mount_equipment } from './wall_equipment';
import { saved_equipment } from './saved_equipment';
import type { BenchFrame } from './workshop_layout';
import { MachineEffects } from './machine_effects';
import { dispose_visual } from './item_visual';
import type { BedPlace } from './work_area';
import { mount_controls, release_controls, strip_controls } from './control_mount';
import { build_rough_machine, dispose_rough, type RoughMachine } from './machine_rough';

/**
 * The machines of the room drawn from their own definitions: the same link tree and pose rule as the Simulation page, so
 * what moves in the room is what the machine really has. Replaces the generic gantry of `item_visual` once the
 * definition has arrived; joint values ease towards what the simulator last reported.
 *
 * Level of detail: a definition first becomes a rough model (`machine_rough`, a few milliseconds), which the room shows
 * at once; the full model is built when the room asks (`upgrade`, in idle time) and swapped into the same place.
 */

const MM = 0.001;
/** Time for a reported pose to be mostly reached, ms. */
const EASE_MS = 90;
const SETTLED = 0.01;
let next_serial = 0;

interface Model { placements?: PlacementDisplay; sample?: KinematicTransforms; serial: number; key: string; view: MachineView; effects: MachineEffects; definition: MachineDefinition; bounds: THREE.Box3; shown: number[]; target: number[]; wall_area?: THREE.Box3[] }
/** A machine shown rough until its full model is built; joint targets heard meanwhile are handed to the full model. */
interface Rough { definition: MachineDefinition; rough: RoughMachine; target: number[] | null }
/** What dressing one item needs from the room. */
interface DressPlace { size: readonly [number, number, number]; frames: readonly BenchFrame[]; occupied: THREE.Box3[] }

export class MachineModels {
    /** The owning room supplies its API and repaint callback before requesting models. */
    public mesh_source?: { api: ApiService; changed: (failures: string[]) => void };
    private readonly models = new Map<string, Model>();
    private readonly roughs = new Map<string, Rough>();
    private last_ms = 0;

    /** Whether this item's definition is known (shown rough or full). */
    public has(item_id: string): boolean { return this.models.has(item_id) || this.roughs.has(item_id); }

    /** Whether this item's full model is built (the close view, controls and workpiece need it). */
    public is_full(item_id: string): boolean { return this.models.has(item_id); }

    /** The items still shown rough, oldest first. */
    public rough_items(): string[] { return [...this.roughs.keys()]; }

    /**
     * Takes one machine item's definition: as a rough model (`is_rough`, the full one follows through `upgrade`), or
     * straight as the full model. A machine already shown in full stays full (a newer definition never shows a rough
     * model in place of a detailed one).
     */
    public define(item_id: string, source: MachineDefinition, is_rough = false): void {
        const definition = { ...source, tree: saved_equipment(source.tree) };
        const was_full = this.models.has(item_id);
        this.forget(item_id);
        if (is_rough && !was_full) this.roughs.set(item_id, { definition, rough: build_rough_machine(definition), target: null });
        else this.build_full(item_id, definition);
    }

    /**
     * Builds the full model of an item shown rough and puts it where the rough one stands in `items` (when the item is
     * in the room), without rebuilding the room. Returns false when there was nothing to upgrade.
     */
    public upgrade(item_id: string, items: ReadonlyMap<string, THREE.Group>, size_of: (item_id: string) => readonly [number, number, number] | undefined,
        frames: readonly BenchFrame[] = []): boolean {
        const entry = this.roughs.get(item_id);
        if (entry === undefined) return false;
        this.roughs.delete(item_id);
        const model = this.build_full(item_id, entry.definition);
        if (entry.target !== null) model.target = entry.target;
        const group = items.get(item_id);
        const holder = group?.children.find(child => child.name === 'model');
        const size = size_of(item_id);
        dispose_rough(entry.rough);
        if (group === undefined || holder === undefined || size === undefined) return true;
        group.remove(holder);
        const occupied = [...wall_occupied(items, size_of), ...[...this.models.values()].flatMap(other => other === model ? [] : other.wall_area ?? [])];
        this.dress_full(item_id, model, group, { size, frames, occupied });
        return true;
    }

    /** Builds and records the full model of one item. */
    private build_full(item_id: string, definition: MachineDefinition): Model {
        const view = new MachineView(definition, false);
        // The fixed service panel has a machine-relative pose only in the
        // standalone simulator. In the workshop it lives on the room wall.
        view.link_group('wall_equipment')?.removeFromParent();
        view.root.updateMatrixWorld(true);
        const joints = definition.tree.joints.map(() => 0);
        const model: Model = { serial: (next_serial += 1), key: text_key(JSON.stringify(definition)), view, definition, effects: new MachineEffects(view, definition, item_id), bounds: new THREE.Box3().setFromObject(view.root), shown: joints, target: [...joints] };
        if (definition.processes?.some(selection => selection.process === 'pick_and_place')) {
            model.placements = new PlacementDisplay(view.root, definition.axes);
        }
        this.models.set(item_id, model);
        const source = this.mesh_source;
        if (source && view.placeholder_count) {
            void view.load_meshes(source.api).then(failures => {
                if (this.models.get(item_id) !== model) return;
                // The workshop holder converts millimetres to metres. Measure
                // in machine space even if it was attached during the fetch.
                view.root.updateMatrix();
                view.root.matrixWorld.copy(view.root.matrix);
                model.bounds.makeEmpty();
                for (const child of view.root.children) model.bounds.expandByObject(child);
                view.root.updateWorldMatrix(true, true);
                source.changed(failures);
            }).catch((error: unknown) => {
                if (this.models.get(item_id) === model) source.changed([String(error)]);
            });
        }
        return model;
    }

    /** Where this machine holds its work, moving with it; undefined until the definition is known. */
    public part_frame(item_id: string): THREE.Object3D | undefined { return this.models.get(item_id)?.view.part_frame; }

    /** Display nozzle releases from the simulator, including clears on restart. */
    public show_placements(item_id: string, parts: PartsView): boolean {
        return this.models.get(item_id)?.placements?.update(parts) ?? false;
    }

    /** The two sheet processes store their markings separately from the solid stock. */
    public has_process(item_id: string, process: 'plotting' | 'laser'): boolean {
        return this.models.get(item_id)?.definition.processes.some(selection => selection.process === process) ?? false;
    }

    /** The tool carriage and housing move independently of the work-light receiver. */
    public tool_housing_bounds(item_id: string): THREE.Box3[] {
        const model = this.models.get(item_id);
        if (!model) return [];
        return [...new Set(model.definition.tools.map(tool => tool.attached_to))].flatMap(id => {
            const link = model.view.link_group(id);
            return link ? [new THREE.Box3().setFromObject(link)] : [];
        }).filter(box => !box.isEmpty());
    }

    /** Bind the snapshot tip to the displayed tool link without adding the stock origin. */
    public tip_binding(id: string, machine: MachineStateView): (() => THREE.Vector3) | null {
        const model = this.models.get(id);
        if (!model) return null;
        const { tools, tree } = model.definition;
        const spindle_id = rack_spindle(machine.tool);
        const spindle = spindle_id && model.definition.peripherals.find(p => p.type === 'spindle' && p.peripheral_id === spindle_id);
        const tool = spindle_id
            ? spindle && spindle.type === 'spindle' && tools.find(t => t.mount_id === spindle.tool_mount)
            : tools.find(t => t.default_tool === machine.tool.active_tool) ?? (tools.length === 1 ? tools[0] : tools[machine.tool.selected_tool_number ?? 0]);
        if (!tool) return null;
        const target = (model.sample ??= new KinematicTransforms(tree)).apply(machine.joint_values);
        const link = model.view.link_group(tool.attached_to);
        const mount = target.get(tool.attached_to);
        const frame = model.view.part_frame;
        const parent = frame.parent === model.view.root ? new THREE.Matrix4() : target.get(frame.parent?.name.slice(5) ?? '');
        if (!link || !mount || !parent) return null;
        const local = bind_tip(new THREE.Vector3(...machine.tool.tip_part_mm), parent.clone().multiply(model.effects.stationary_mount), mount);
        if (!local) return null;
        return () => link.localToWorld(local.clone());
    }

    /** Deliver impact samples even while all joints are pinned at the frame. */
    public impact(item_id: string, machine: MachineStateView): boolean {
        return this.models.get(item_id)?.view.impact.sample(machine) ?? false;
    }

    /** The simulator's joint values; true when they differ from what was asked before. */
    public set_joints(item_id: string, values: readonly number[]): boolean {
        const rough = this.roughs.get(item_id);
        if (rough !== undefined) { rough.target = [...values]; return false; }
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

    /** Puts each known model, full or rough, in place of the generic look of its item (after every rebuild of the room). */
    public dress(items: ReadonlyMap<string, THREE.Group>, size_of: (item_id: string) => readonly [number, number, number] | undefined,
        frames: readonly BenchFrame[] = []): void {
        const occupied = wall_occupied(items, size_of);
        for (const item_id of [...this.models.keys(), ...this.roughs.keys()]) {
            const group = items.get(item_id);
            const size = size_of(item_id);
            const generic = group?.getObjectByName('visual:machine');
            if (group === undefined || size === undefined || generic === undefined) continue;
            release_controls(group);
            group.remove(generic);
            dispose_visual(generic as THREE.Group);
            const model = this.models.get(item_id);
            if (model !== undefined) { this.dress_full(item_id, model, group, { size, frames, occupied }); continue; }
            const rough = this.roughs.get(item_id);
            if (rough === undefined) continue;
            const holder = place_holder(rough.rough.bounds, size);
            holder.add(rough.rough.root);
            group.add(holder);
            const link_group = (link_id: string): THREE.Group | undefined => rough.rough.root.children.find(child => child.name === `link:${link_id}`) as THREE.Group | undefined;
            mark_moving_links(rough.definition, link_group);
            mark_core_links(rough.definition, link_group);
            group.userData.bed = bed_place(rough.definition, link_group, holder);
        }
    }

    /** Puts one full model on its item group: holder, controls, bed and wall equipment. */
    private dress_full(item_id: string, model: Model, group: THREE.Group, place: DressPlace): void {
        const holder = place_holder(model.bounds, place.size);
        strip_controls(model.view.root);
        const link_group = (link_id: string): THREE.Group | undefined => model.view.link_group(link_id);
        mark_moving_links(model.definition, link_group);
        mark_core_links(model.definition, link_group);
        holder.add(model.view.root);
        group.add(holder);
        // Placed with the axes at rest, so the stored placement is the same whatever pose the machine is in now.
        const at_rest = (job: () => void): void => { model.view.update([]); job(); model.view.update(model.shown); };
        at_rest(() => mount_controls(group, `definition:${model.key}:${place.size.join('x')}`, at_rest));
        group.userData.bed = bed_place(model.definition, link_group, holder);
        const equipment = model.view.link_group('wall_equipment');
        if (equipment && place.frames.length && group.parent) {
            const body = model.bounds.getSize(new THREE.Vector3());
            const before = place.occupied.length;
            mount_equipment({ equipment, group, frames: place.frames, size: [body.x, body.y, body.z], occupied: place.occupied, room: group.parent });
            // Kept so a later upgrade of another machine leaves this panel's place alone, as a full rebuild would.
            model.wall_area = place.occupied.slice(before);
        }
    }

    /** True when the only thing moving is a free-running fan or spindle (a slow picture rate is enough). */
    public is_only_spinning = false;

    /** Eases every model towards its target; true while any still moves. */
    public advance(now_ms: number, close_item: string | null): boolean {
        const elapsed_ms = Math.min(100, now_ms - this.last_ms);
        const share = 1 - Math.exp(-elapsed_ms / EASE_MS);
        this.last_ms = now_ms;
        let is_moving = false;
        this.is_only_spinning = false;
        let is_spinning = false;
        for (const [item, model] of this.models) {
            is_moving = model.view.impact.advance(now_ms) || is_moving;
            is_moving = model.effects.advance(elapsed_ms / 1000, model.shown, now_ms, item === close_item) || is_moving;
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
        this.models.get(item_id)?.placements?.dispose();
        const rough = this.roughs.get(item_id);
        if (rough !== undefined) dispose_rough(rough.rough);
        this.roughs.delete(item_id);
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
        for (const { rough } of this.roughs.values()) rough.root.removeFromParent();
    }

    public dispose(): void { for (const item_id of [...this.models.keys(), ...this.roughs.keys()]) this.forget(item_id); }
}

/** Tags the link groups that move (their own joint is not fixed, or an ancestor's is not) so the controls know what is frame. */
function mark_moving_links(definition: MachineDefinition, link_group: (link_id: string) => THREE.Group | undefined): void {
    const { links, joints } = definition.tree;
    const by_link = new Map(links.map(link => [link.link_id as string, link]));
    const joint_of = new Map(joints.map(joint => [joint.joint_id as string, joint]));
    const moves = (link_id: string, depth = 0): boolean => {
        const link = by_link.get(link_id);
        const joint = link?.parent_joint == null ? undefined : joint_of.get(link.parent_joint as string);
        if (joint === undefined || depth > 64) return false;
        return joint.kind !== 'fixed' || moves(joint.parent_link as string, depth + 1);
    };
    for (const link of links) {
        const group = link_group(link.link_id);
        if (group !== undefined) group.userData['moving'] = moves(link.link_id as string);
    }
}

/** Flag each link's group as a working part (the link that carries the work, or the tool) or not: what a click uses (spec 7.32.1). */
function mark_core_links(definition: MachineDefinition, link_group: (link_id: string) => THREE.Group | undefined): void {
    const { links, root } = definition.tree;
    for (const link of links) {
        const group = link_group(link.link_id);
        if (group === undefined) continue;
        const is_working = link.link_id !== root && link.attachments.some(attachment => 'workpiece_mount' in attachment || 'tool_mount' in attachment);
        group.userData['core'] = is_working;
        const name = link.link_id.toLowerCase();
        const kind = link.attachments.some(a => 'tool_mount' in a) ? 'Spindle housing'
            : /motor/.test(name) ? 'Motor' : /carriage|gantry|slide/.test(name) || (group.userData.moving && !is_working) ? 'Carriage' : null;
        const ref = instrument(definition, link, link.link_id);
        group.userData.instrument = ref;
        if (ref?.kind === 'axis') group.userData.detail = ref.axis_id + ' axis';
        else if (ref?.kind === 'heater') group.userData.detail = ref.peripheral_id;
        else if (kind) group.userData.detail = kind;
        group.traverse(child => {
            if (!(child instanceof THREE.Mesh)) return;
            if (child.name.startsWith('fixture:')) child.userData.detail = 'Fixture';
            const raw = String(child.userData.tag ?? child.name);
            const tag = raw.toLowerCase();
            const part = instrument(definition, link, raw);
            if (part && (part.kind !== ref?.kind || part.kind === 'motor')) {
                child.userData.instrument = part;
                child.userData.detail = raw;
            }
            if (/cutter|endmill|collet/.test(tag)) { child.userData.detail = 'Cutter'; child.userData.instrument = part; }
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
function bed_place(definition: MachineDefinition, link_group: (link_id: string) => THREE.Group | undefined, holder: THREE.Group): BedPlace | undefined {
    const link = definition.tree.links.find(one => one.attachments.some(attachment => 'workpiece_mount' in attachment));
    const group = link === undefined ? undefined : link_group(link.link_id);
    if (group === undefined) return undefined;
    const box = new THREE.Box3();
    // Work held on the frame itself: the holder's footprint is the bed, not the whole frame.
    const holder_shape = link?.link_id === definition.tree.root ? definition.workholding?.[0] : undefined;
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
    // Work rests on the table face, where the workpiece mount is; a rack standing on the table is not the bed.
    const mount = link?.attachments.find(attachment => 'workpiece_mount' in attachment);
    const face_z = mount !== undefined && 'workpiece_mount' in mount && holder_shape === undefined
        ? (mount.workpiece_mount.offset.translation?.[2] ?? null) : null;
    const top_z = face_z === null ? box.max.z : face_z + group.matrix.elements[14];
    const size = box.getSize(new THREE.Vector3());
    const centre = box.getCenter(new THREE.Vector3());
    // MachineView updates each link's matrix in machine coordinates. Keep hit
    // testing on the moving table, even when it travels after the room loads.
    const initial = new THREE.Vector3().setFromMatrixPosition(group.matrix);
    const inverse = new THREE.Quaternion().setFromRotationMatrix(group.matrix).invert();
    return {
        half: { x_mm: size.x / 2, y_mm: size.y / 2 },
        get rotation(): [number, number, number, number] {
            const delta = new THREE.Quaternion().setFromRotationMatrix(group.matrix).multiply(inverse);
            // Change basis from Z-up machine axes to Y-up room axes.
            return [delta.x, delta.z, -delta.y, delta.w];
        },
        get top_m() { return holder.position.y + (top_z + group.matrix.elements[14] - initial.z) * MM; },
        get centre() {
            return {
                x_mm: centre.x + holder.position.x / MM + group.matrix.elements[12] - initial.x,
                y_mm: centre.y - holder.position.z / MM + group.matrix.elements[13] - initial.y,
            };
        },
    };
}

/** The holder of a machine model: the machine frame is Z up in millimetres, the room Y up in metres; feet on the bench, centred. */
function place_holder(bounds: THREE.Box3, size: readonly [number, number, number]): THREE.Group {
    const holder = new THREE.Group();
    holder.name = 'model';
    const centre = bounds.getCenter(new THREE.Vector3());
    holder.scale.setScalar(MM);
    holder.rotation.x = -Math.PI / 2;
    holder.position.set(-centre.x * MM, -(size[2] / 2) * MM - bounds.min.z * MM, centre.y * MM);
    return holder;
}

/** The wall boxes taken by items hung on the wall, which wall equipment must keep clear of. */
function wall_occupied(items: ReadonlyMap<string, THREE.Group>, size_of: (item_id: string) => readonly [number, number, number] | undefined): THREE.Box3[] {
    const occupied: THREE.Box3[] = [];
    for (const [id, item] of items) {
        if (!item.userData.on_wall) continue;
        const size = size_of(id);
        if (!size) continue;
        occupied.push(new THREE.Box3().setFromCenterAndSize(item.position, new THREE.Vector3(size[0]*MM, size[2]*MM, 4)));
    }
    return occupied;
}
