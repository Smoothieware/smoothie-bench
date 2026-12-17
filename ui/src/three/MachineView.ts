// External
import { BoxGeometry, Color, CylinderGeometry, Group, Mesh, MeshStandardMaterial, SphereGeometry } from 'three';
import type { BufferGeometry, Material } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';

// Ours
import type { MachineDefinition } from '@shared-types/generated';

/** The parts of a machine definition the view draws. */
export type ViewDefinition = Pick<MachineDefinition, 'machine_id' | 'tree'> & Partial<Pick<MachineDefinition, 'workholding' | 'kinematics' | 'probes' | 'peripherals' | 'design'>>;
import { FrameImpact } from './FrameImpact';
import { DeltaArms } from './DeltaArms';
import { KinematicTransforms, transform_matrix } from './kinematics';
import { linear_rgba, shape_geometry } from './shapes';

/** Radius of the tool tip marker, in mm. */
const TOOL_MARKER_RADIUS_MM = 3;

/** Radius of the wire sphere around a probe tip, in mm. */
const PROBE_MARKER_RADIUS_MM = 5;

/** Size of a tool changer slot marker, mm. */
const SLOT_RADIUS_MM = 8;
const SLOT_HEIGHT_MM = 20;

/** Edge of a feeder pick marker, mm. */
const FEEDER_SIZE_MM = 16;

/**
 * The machine as Three.js objects in the machine frame (Z up, mm): one group per link holding its visual
 * primitives, moved by `update(joint_values)` with the same pose rule as the simulator, plus a marker at
 * each tool mount. It owns its geometries and materials and frees them in `dispose()`.
 */
export class MachineView {
    /** Root of the machine objects; the scene converts Z up to Three.js Y up above it. */
    public readonly root: Group = new Group();
    public readonly impact: FrameImpact;
    /** Number of visuals drawn as placeholders (mesh files). */
    public readonly placeholder_count: number;
    /** Number of tool tip markers (one per tool mount). */
    public readonly tool_marker_count: number;
    /**
     * The part frame, the simulator's rule (bench_machine `add_named_frames`): the first workpiece mount, else the
     * first workholding's mount offset on its link, else the machine root. The workpiece view goes here so it moves
     * with the table.
     */
    public readonly part_frame: Group = new Group();
    private readonly definition: ViewDefinition;
    private readonly transforms: KinematicTransforms;
    private readonly link_groups: Map<string, Group> = new Map();
    private readonly geometries: BufferGeometry[] = [];
    private readonly materials: Material[] = [];
    private readonly shared_materials = new Map<string, MeshStandardMaterial>();
    private readonly arms: DeltaArms | null;
    private stock_ghost: Mesh | null = null;

    /** Builds the meshes of every link; `has_markers` adds the tool, probe, fixture and station markers. */
    public constructor(definition: ViewDefinition, has_markers = true) {
        this.definition = definition;
        this.impact = new FrameImpact(this.root, definition.tree);
        this.transforms = new KinematicTransforms(definition.tree);
        this.root.name = `machine:${definition.machine_id}`;
        this.root.matrixAutoUpdate = false;
        this.root.updateMatrix();
        let placeholders = 0;
        for (const link of definition.tree.links) {
            const group = new Group();
            group.name = `link:${link.link_id}`;
            group.matrixAutoUpdate = false;
            // The plain view (the shop room) shares one material per colour and merges the parts that never move on their own.
            const still = new Map<MeshStandardMaterial, BufferGeometry[]>();
            for (const visual of link.visual) {
                const { geometry, is_placeholder } = shape_geometry(visual.shape);
                const color = linear_rgba(visual.color);
                const key = `${visual.color.join()}|${visual.material_name ?? ''}|${is_placeholder}`;
                const shared = has_markers ? undefined : this.shared_materials.get(key);
                const material = shared ?? new MeshStandardMaterial({
                    color: new Color().setRGB(color.r, color.g, color.b),
                    transparent: color.opacity < 1,
                    opacity: color.opacity,
                    metalness: 0.2,
                    roughness: 0.6,
                    wireframe: is_placeholder,
                });
                if (shared === undefined) {
                    this.materials.push(material);
                    this.shared_materials.set(key, material);
                }
                placeholders += is_placeholder ? 1 : 0;
                if (!has_markers && !visual.material_name && !material.transparent && !is_placeholder) {
                    const placed = geometry.index === null ? geometry : geometry.toNonIndexed();
                    placed.applyMatrix4(transform_matrix(visual.offset));
                    if (placed !== geometry) geometry.dispose();
                    still.set(material, [...(still.get(material) ?? []), placed]);
                    continue;
                }
                const mesh = new Mesh(geometry, material);
                mesh.castShadow = !is_placeholder && !material.transparent;
                mesh.receiveShadow = mesh.castShadow;
                mesh.matrixAutoUpdate = false;
                mesh.matrix.copy(transform_matrix(visual.offset));
                mesh.userData.tag = visual.material_name ?? null;
                group.add(mesh);
                this.geometries.push(geometry);
            }
            for (const [material, parts] of still) {
                const geometry = mergeGeometries(parts);
                parts.forEach(part => part.dispose());
                const mesh = new Mesh(geometry, material);
                mesh.castShadow = mesh.receiveShadow = true;
                mesh.matrixAutoUpdate = false;
                group.add(mesh);
                this.geometries.push(geometry);
            }
            this.link_groups.set(link.link_id, group);
            this.root.add(group);
        }
        this.placeholder_count = placeholders;
        this.tool_marker_count = has_markers ? this.add_tool_markers() : 0;
        this.attach_part_frame();
        if (has_markers) {
            this.add_probe_markers();
            this.add_workholding();
            this.add_stations();
        }
        const { kinematics, tree } = definition;
        this.arms = kinematics === undefined ? null : new DeltaArms({ kinematics, tree, design: definition.design });
        if (this.arms !== null) {
            this.root.add(this.arms.group);
        }
        this.update([]);
    }

    /** Moves every link to the pose of `joint_values` (definition joint order). */
    public update(joint_values: readonly number[]): void {
        const poses = this.transforms.apply(joint_values);
        this.arms?.update(joint_values);
        for (const [link_id, group] of this.link_groups) {
            const pose = poses.get(link_id);
            group.visible = pose !== undefined;
            if (pose !== undefined && !group.matrix.equals(pose)) {
                group.matrix.copy(pose);
                group.matrixWorldNeedsUpdate = true;
            }
        }
    }

    /** Adds a small sphere at every tool mount, as a child of its link so it follows interpolation. */
    private add_tool_markers(): number {
        let count = 0;
        for (const link of this.definition.tree.links) {
            const group = this.link_groups.get(link.link_id);
            for (const attachment of link.attachments) {
                if (group === undefined || !('tool_mount' in attachment)) {
                    continue;
                }
                const geometry = new SphereGeometry(TOOL_MARKER_RADIUS_MM, 16, 8);
                const material = new MeshStandardMaterial({ color: new Color(1, 0.45, 0.1), emissive: new Color(0.4, 0.15, 0) });
                const marker = new Mesh(geometry, material);
                marker.name = `tool_tip:${attachment.tool_mount.mount_id}`;
                marker.matrixAutoUpdate = false;
                marker.matrix.copy(transform_matrix(attachment.tool_mount.offset));
                group.add(marker);
                this.geometries.push(geometry);
                this.materials.push(material);
                count += 1;
            }
        }
        return count;
    }

    /** Marks each probe carried by a tool mount with a green wire sphere around that mount's tip. */
    private add_probe_markers(): void {
        for (const probe of this.definition.probes ?? []) {
            const marker = this.root.getObjectByName(`tool_tip:${probe.attached_to}`);
            if (marker?.parent == null) {
                continue;
            }
            const geometry = new SphereGeometry(PROBE_MARKER_RADIUS_MM, 8, 6);
            // Drawn over everything: the tip is usually hidden by the head or the table.
            const material = new MeshStandardMaterial({ color: new Color(0.1, 0.9, 0.3), emissive: new Color(0, 0.35, 0.1), wireframe: true, depthTest: false });
            const wire = new Mesh(geometry, material);
            wire.name = `probe_tip:${probe.probe_id}`;
            wire.renderOrder = 10;
            wire.matrixAutoUpdate = false;
            wire.matrix.copy(marker.matrix);
            marker.parent.add(wire);
            this.geometries.push(geometry);
            this.materials.push(material);
        }
    }

    /** Hangs `part_frame` under the link that carries the part, at its mount offset. */
    private attach_part_frame(): void {
        this.part_frame.name = 'part_frame';
        this.part_frame.matrixAutoUpdate = false;
        for (const link of this.definition.tree.links) {
            const group = this.link_groups.get(link.link_id);
            const mount = link.attachments.find(attachment => 'workpiece_mount' in attachment);
            if (group !== undefined && mount !== undefined && 'workpiece_mount' in mount) {
                this.part_frame.matrix.copy(transform_matrix(mount.workpiece_mount.offset));
                group.add(this.part_frame);
                return;
            }
        }
        const holder = this.definition.workholding?.[0];
        const group = holder === undefined ? undefined : this.link_groups.get(holder.attached_to);
        if (holder !== undefined && group !== undefined) {
            this.part_frame.matrix.copy(transform_matrix(holder.mount_offset));
            group.add(this.part_frame);
            return;
        }
        this.root.add(this.part_frame);
    }

    /** Draws every fixture's footprint as a translucent solid on the link that carries it. */
    private add_workholding(): void {
        for (const holder of this.definition.workholding ?? []) {
            const group = this.link_groups.get(holder.attached_to);
            if (group === undefined) continue;
            const { geometry, is_placeholder } = shape_geometry(holder.footprint);
            const mesh = this.ghost(geometry, new Color(0.45, 0.65, 1), is_placeholder);
            mesh.name = `fixture:${holder.workholding_id}`;
            mesh.matrix.copy(transform_matrix(holder.mount_offset));
            group.add(mesh);
        }
    }

    /** Marks every tool changer slot and feeder pick position, given in the machine frame, see-through. */
    private add_stations(): void {
        for (const device of this.definition.peripherals ?? []) {
            if (device.type === 'tool_changer') {
                for (const slot of device.slots) {
                    const geometry = new CylinderGeometry(SLOT_RADIUS_MM, SLOT_RADIUS_MM, SLOT_HEIGHT_MM, 16).rotateX(Math.PI / 2);
                    this.add_station(`slot:${device.peripheral_id}:${slot.slot_id}`, geometry, slot.position_mm, slot.occupied);
                }
            } else if (device.type === 'feeder') {
                const geometry = new BoxGeometry(FEEDER_SIZE_MM, FEEDER_SIZE_MM, FEEDER_SIZE_MM / 4);
                this.add_station(`feeder:${device.peripheral_id}`, geometry, device.pick_position_mm, device.part_count > 0);
            }
        }
    }

    /** One station marker: orange when it holds something, grey when empty. */
    private add_station(name: string, geometry: BufferGeometry, position: readonly number[], is_loaded: boolean): void {
        const mesh = this.ghost(geometry, is_loaded ? new Color(1, 0.6, 0.2) : new Color(0.5, 0.5, 0.55), false);
        mesh.name = name;
        mesh.matrix.setPosition(position[0] ?? 0, position[1] ?? 0, position[2] ?? 0);
        this.root.add(mesh);
    }

    /** Shows (or, with null, removes) the stock about to be created as a translucent box in the part frame. */
    public set_ghost_stock(box: { origin_mm: [number, number, number]; size_mm: [number, number, number] } | null): void {
        const previous = this.stock_ghost;
        if (previous !== null) {
            previous.removeFromParent();
            // Free the replaced ghost's GPU objects and drop them from the lists so repeated edits do not accumulate.
            const material = previous.material as Material;
            previous.geometry.dispose();
            material.dispose();
            const geometry_index = this.geometries.indexOf(previous.geometry);
            if (geometry_index >= 0) this.geometries.splice(geometry_index, 1);
            const material_index = this.materials.indexOf(material);
            if (material_index >= 0) this.materials.splice(material_index, 1);
        }
        this.stock_ghost = null;
        if (box === null) return;
        const [x, y, z] = box.size_mm;
        const mesh = this.ghost(new BoxGeometry(x, y, z), new Color(0.9, 0.75, 0.35), false);
        mesh.name = 'ghost_stock';
        mesh.matrix.setPosition(box.origin_mm[0] + x / 2, box.origin_mm[1] + y / 2, box.origin_mm[2] + z / 2);
        this.stock_ghost = mesh;
        this.part_frame.add(mesh);
    }

    /** A see-through mesh placed by its matrix; its geometry and material are freed with the view. */
    private ghost(geometry: BufferGeometry, color: Color, wireframe: boolean): Mesh {
        const material = new MeshStandardMaterial({ color, transparent: true, opacity: 0.3, depthWrite: false, wireframe });
        const mesh = new Mesh(geometry, material);
        mesh.matrixAutoUpdate = false;
        this.geometries.push(geometry);
        this.materials.push(material);
        return mesh;
    }

    /** The group of a link (tests and picking). */
    public link_group(link_id: string): Group | undefined {
        return this.link_groups.get(link_id);
    }

    /** Frees every geometry and material and detaches the root. */
    public dispose(): void {
        this.impact.dispose();
        this.arms?.dispose();
        for (const geometry of this.geometries) {
            geometry.dispose();
        }
        for (const material of this.materials) {
            material.dispose();
        }
        this.geometries.length = 0;
        this.materials.length = 0;
        this.root.removeFromParent();
        this.root.clear();
    }
}
